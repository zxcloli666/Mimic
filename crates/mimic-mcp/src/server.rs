use crate::cdp::CdpManager;
use crate::error::McpError;
use crate::protocol::{
    ERR_INVALID_PARAMS, ERR_INVALID_REQUEST, ERR_METHOD_NOT_FOUND, ERR_PARSE, JsonRpcRequest,
    JsonRpcResponse, ToolCallResult, initialize_result,
};
use crate::signals::{install_signal_handlers, wait_for_shutdown_signal};
use crate::tools::{all_tool_definitions, dispatch_tool};
use mimic_core::AppDirs;
use mimic_launcher::{LaunchManager, VaultBridgeEndpoint};
use mimic_store::ProfileStore;
use mimic_vault::{VaultBridgeServer, VaultManager, sync_vault_bridge_to_extensions};
use serde_json::{Value, json};
use std::io::{BufRead, Write};
use std::path::PathBuf;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::{Mutex, mpsc};

pub struct McpContext {
    pub store: ProfileStore,
    pub launch_manager: LaunchManager,
    pub vault: VaultManager,
    pub vault_bridge: Mutex<Option<VaultBridgeServer>>,
    pub data_root: PathBuf,
    pub cdp: CdpManager,
}

impl McpContext {
    pub fn open(data_root: PathBuf) -> Result<Self, McpError> {
        let db_path = data_root.join("mimic.db");
        let store = ProfileStore::open(&db_path)?;
        let launch_manager = LaunchManager::new(data_root.clone());
        let vault = VaultManager::new(AppDirs::default_vault_path(&data_root));
        Ok(Self {
            store,
            launch_manager,
            vault,
            vault_bridge: Mutex::new(None),
            data_root,
            cdp: CdpManager::new(),
        })
    }

    pub fn from_parts(
        store: ProfileStore,
        launch_manager: LaunchManager,
        data_root: PathBuf,
    ) -> Self {
        let vault = VaultManager::new(AppDirs::default_vault_path(&data_root));
        Self {
            store,
            launch_manager,
            vault,
            vault_bridge: Mutex::new(None),
            data_root,
            cdp: CdpManager::new(),
        }
    }

    pub async fn ensure_vault_bridge(&self) -> Option<VaultBridgeEndpoint> {
        let vault_dir = AppDirs::vault_dir(&self.data_root);
        if let Some(live) = VaultBridgeServer::read_live_endpoint(&vault_dir) {
            let _ = sync_vault_bridge_to_extensions(&self.data_root, &live.base_url, &live.token);
            return Some(VaultBridgeEndpoint {
                base_url: live.base_url,
                token: live.token,
            });
        }
        let mut guard = self.vault_bridge.lock().await;
        if let Some(server) = guard.as_ref() {
            let _ = sync_vault_bridge_to_extensions(
                &self.data_root,
                server.base_url(),
                server.token(),
            );
            return Some(VaultBridgeEndpoint {
                base_url: server.base_url().to_string(),
                token: server.token().to_string(),
            });
        }
        let server = VaultBridgeServer::start(self.vault.clone()).await.ok()?;
        let endpoint = VaultBridgeEndpoint {
            base_url: server.base_url().to_string(),
            token: server.token().to_string(),
        };
        let _ =
            sync_vault_bridge_to_extensions(&self.data_root, &endpoint.base_url, &endpoint.token);
        *guard = Some(server);
        Some(endpoint)
    }

    pub async fn shutdown_vault_bridge(&self) {
        let mut guard = self.vault_bridge.lock().await;
        if let Some(mut server) = guard.take() {
            server.shutdown();
        }
    }
}

pub struct McpServer {
    ctx: McpContext,
}

impl McpServer {
    pub fn new(ctx: McpContext) -> Self {
        Self { ctx }
    }

    pub fn context(&self) -> &McpContext {
        &self.ctx
    }

    pub async fn shutdown(&self) {
        self.ctx.launch_manager.stop_all_async().await;
        self.ctx.shutdown_vault_bridge().await;
    }

    pub async fn handle_line(&self, line: &str) -> Option<String> {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return None;
        }
        let req: JsonRpcRequest = match serde_json::from_str(trimmed) {
            Ok(req) => req,
            Err(err) => {
                let resp = JsonRpcResponse::err(
                    Value::Null,
                    ERR_PARSE,
                    format!("invalid JSON-RPC payload: {err}"),
                );
                return serde_json::to_string(&resp).ok();
            }
        };
        let resp = self.handle_request(req).await?;
        serde_json::to_string(&resp).ok()
    }

    pub async fn handle_request(&self, req: JsonRpcRequest) -> Option<JsonRpcResponse> {
        let is_notification = req.id.is_none() || req.method.starts_with("notifications/");
        if is_notification {
            return None;
        }
        let id = req.id.unwrap_or(Value::Null);
        if !req.jsonrpc.is_empty() && req.jsonrpc != "2.0" {
            return Some(JsonRpcResponse::err(
                id,
                ERR_INVALID_REQUEST,
                "jsonrpc must be '2.0'",
            ));
        }

        let response = match req.method.as_str() {
            "initialize" => JsonRpcResponse::ok(id, initialize_result()),
            "ping" => JsonRpcResponse::ok(id, json!({})),
            "tools/list" => {
                let tools = all_tool_definitions();
                JsonRpcResponse::ok(id, json!({ "tools": tools }))
            }
            "tools/call" => self.handle_tool_call(id, req.params).await,
            other => JsonRpcResponse::err(
                id,
                ERR_METHOD_NOT_FOUND,
                format!("method not found: {other}"),
            ),
        };
        Some(response)
    }

    async fn handle_tool_call(&self, id: Value, params: Option<Value>) -> JsonRpcResponse {
        let Some(obj) = params.as_ref().and_then(Value::as_object) else {
            return JsonRpcResponse::err(
                id,
                ERR_INVALID_PARAMS,
                "tools/call params must be an object",
            );
        };
        let Some(name) = obj.get("name").and_then(Value::as_str) else {
            return JsonRpcResponse::err(
                id,
                ERR_INVALID_PARAMS,
                "tools/call missing required string 'name'",
            );
        };
        let arguments = obj
            .get("arguments")
            .cloned()
            .unwrap_or_else(|| Value::Object(Default::default()));

        match dispatch_tool(&self.ctx, name, arguments).await {
            Ok(result) => match serde_json::to_value(result) {
                Ok(val) => JsonRpcResponse::ok(id, val),
                Err(err) => JsonRpcResponse::ok(
                    id,
                    serde_json::to_value(ToolCallResult::error(err.to_string()))
                        .unwrap_or_else(|_| json!({ "content": [], "isError": true })),
                ),
            },
            Err(McpError::UnknownTool(tool)) => {
                JsonRpcResponse::err(id, ERR_INVALID_PARAMS, format!("unknown tool: {tool}"))
            }
            Err(err) => {
                let result = ToolCallResult::error(err.to_string());
                JsonRpcResponse::ok(
                    id,
                    serde_json::to_value(result)
                        .unwrap_or_else(|_| json!({ "content": [], "isError": true })),
                )
            }
        }
    }

    pub async fn serve_io<R, W>(&self, mut reader: R, mut writer: W) -> Result<(), McpError>
    where
        R: AsyncBufRead + Unpin,
        W: AsyncWrite + Unpin,
    {
        let mut line = String::new();
        loop {
            line.clear();
            let read = reader.read_line(&mut line).await?;
            if read == 0 {
                break;
            }
            if let Some(reply) = self.handle_line(&line).await {
                writer.write_all(reply.as_bytes()).await?;
                writer.write_all(b"\n").await?;
                writer.flush().await?;
            }
        }
        self.shutdown().await;
        Ok(())
    }

    pub async fn serve_stdio(&self) -> Result<(), McpError> {
        install_signal_handlers();
        let _ = self.ctx.ensure_vault_bridge().await;
        let (tx, mut rx) = mpsc::channel::<Result<String, std::io::Error>>(64);
        std::thread::spawn(move || {
            let stdin = std::io::stdin();
            let mut lock = stdin.lock();
            loop {
                let mut buf = String::new();
                match lock.read_line(&mut buf) {
                    Ok(0) => break,
                    Ok(_) => {
                        if tx.blocking_send(Ok(buf)).is_err() {
                            break;
                        }
                    }
                    Err(err) => {
                        let _ = tx.blocking_send(Err(err));
                        break;
                    }
                }
            }
        });

        let stdout = std::io::stdout();
        loop {
            let item = tokio::select! {
                biased;
                _ = wait_for_shutdown_signal() => break,
                msg = rx.recv() => match msg {
                    Some(v) => v,
                    None => break,
                },
            };
            let line = item?;
            if let Some(reply) = self.handle_line(&line).await {
                let mut out = stdout.lock();
                out.write_all(reply.as_bytes())?;
                out.write_all(b"\n")?;
                out.flush()?;
            }
        }

        self.shutdown().await;
        Ok(())
    }
}
