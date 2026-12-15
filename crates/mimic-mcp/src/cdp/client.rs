use crate::cdp::dialog::{DialogHandle, DialogSession, handle_dialog as handle_dialog_direct};
use crate::cdp::http::{CdpTarget, cdp_http_request, encode_query_component, fetch_targets};
use crate::cdp::ws::WsClient;
use crate::error::McpError;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

const READY_TIMEOUT: Duration = Duration::from_secs(10);
const READY_POLL_INTERVAL: Duration = Duration::from_millis(150);
const COMMAND_TIMEOUT: Duration = Duration::from_secs(30);

pub struct CdpConnection {
    ws: WsClient,
    next_id: u64,
}

impl CdpConnection {
    pub async fn connect(ws_url: &str) -> Result<Self, McpError> {
        let ws = WsClient::connect(ws_url).await?;
        Ok(Self { ws, next_id: 1 })
    }

    pub async fn send(&mut self, method: &str, params: Value) -> Result<Value, McpError> {
        let id = self.next_id;
        self.next_id += 1;
        let payload = json!({
            "id": id,
            "method": method,
            "params": params,
        });
        let raw = serde_json::to_string(&payload)?;
        self.ws.send_text(&raw).await?;

        tokio::time::timeout(COMMAND_TIMEOUT, self.read_reply(id))
            .await
            .map_err(|_| McpError::Timeout(format!("CDP command {method} timed out")))?
    }

    async fn read_reply(&mut self, expected_id: u64) -> Result<Value, McpError> {
        while let Some(text) = self.ws.recv_text().await? {
            let msg: Value = match serde_json::from_str(&text) {
                Ok(v) => v,
                Err(_) => continue,
            };
            if msg.get("id").and_then(Value::as_u64) != Some(expected_id) {
                continue;
            }
            if let Some(err) = msg.get("error") {
                let code = err.get("code").and_then(Value::as_i64).unwrap_or(0);
                let message = err
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown CDP error");
                return Err(McpError::Cdp(format!("{message} (code {code})")));
            }
            return Ok(msg.get("result").cloned().unwrap_or_else(|| json!({})));
        }
        Err(McpError::Cdp("CDP websocket closed before reply".into()))
    }

    pub async fn wait_readable(&mut self) -> Result<(), McpError> {
        self.ws.wait_readable().await
    }

    pub async fn recv_event_once(&mut self) -> Result<Option<String>, McpError> {
        self.ws.recv_text().await
    }

    pub async fn close(mut self) {
        let _ = self.ws.close().await;
    }
}

#[derive(Default)]
struct ProfileCdpState {
    active_target_id: Option<String>,
    dialog_session: Option<DialogSession>,
}

#[derive(Default)]
pub struct CdpManager {
    states: Mutex<HashMap<String, ProfileCdpState>>,
}

impl CdpManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn clear_profile(&self, profile_id: &str) {
        self.states.lock().await.remove(profile_id);
    }

    pub async fn active_target_id(&self, profile_id: &str) -> Option<String> {
        self.states
            .lock()
            .await
            .get(profile_id)
            .and_then(|s| s.active_target_id.clone())
    }

    pub async fn set_active_target(&self, profile_id: &str, target_id: String) {
        let mut guard = self.states.lock().await;
        let state = guard.entry(profile_id.to_string()).or_default();
        if state.active_target_id.as_deref() != Some(target_id.as_str()) {
            state.dialog_session = None;
        }
        state.active_target_id = Some(target_id);
    }

    pub async fn list_page_targets(&self, port: u16) -> Result<Vec<CdpTarget>, McpError> {
        let deadline = Instant::now() + READY_TIMEOUT;

        loop {
            match fetch_targets(port).await {
                Ok(targets) => {
                    let pages: Vec<CdpTarget> = targets
                        .into_iter()
                        .filter(|t| t.target_type == "page" && t.ws_url.is_some())
                        .collect();
                    if !pages.is_empty() || Instant::now() >= deadline {
                        return Ok(pages);
                    }
                }
                Err(err) => {
                    if Instant::now() >= deadline {
                        return Err(err);
                    }
                }
            }
            tokio::time::sleep(READY_POLL_INTERVAL).await;
        }
    }

    pub async fn resolve_active_target(
        &self,
        profile_id: &str,
        port: u16,
    ) -> Result<CdpTarget, McpError> {
        let pages = self.list_page_targets(port).await?;
        if pages.is_empty() {
            return Err(McpError::Cdp("no open page targets in browser".into()));
        }
        let saved = self.active_target_id(profile_id).await;
        if let Some(ref tid) = saved
            && let Some(found) = pages.iter().find(|p| &p.id == tid)
        {
            return Ok(found.clone());
        }
        let first = pages[0].clone();
        self.set_active_target(profile_id, first.id.clone()).await;
        Ok(first)
    }

    pub async fn connect_active(
        &self,
        profile_id: &str,
        port: u16,
    ) -> Result<(CdpTarget, CdpConnection), McpError> {
        let target = self.resolve_active_target(profile_id, port).await?;
        let ws_url = target
            .ws_url
            .as_deref()
            .ok_or_else(|| McpError::Cdp("target missing webSocketDebuggerUrl".into()))?;
        self.ensure_dialog_session(profile_id, &target.id, ws_url)
            .await;
        let conn = CdpConnection::connect(ws_url).await?;
        Ok((target, conn))
    }

    pub async fn handle_dialog(
        &self,
        profile_id: &str,
        port: u16,
        accept: bool,
        prompt_text: Option<&str>,
    ) -> Result<Value, McpError> {
        let handle: Option<DialogHandle> = {
            let guard = self.states.lock().await;
            guard
                .get(profile_id)
                .and_then(|st| st.dialog_session.as_ref())
                .filter(|s| !s.is_closed())
                .map(DialogSession::sender)
        };
        if let Some(dialog) = handle {
            return dialog.handle(accept, prompt_text).await;
        }
        let target = self.resolve_active_target(profile_id, port).await?;
        let ws_url = target
            .ws_url
            .as_deref()
            .ok_or_else(|| McpError::Cdp("target missing webSocketDebuggerUrl".into()))?;
        let mut conn = CdpConnection::connect(ws_url).await?;
        let res = handle_dialog_direct(&mut conn, accept, prompt_text).await;
        conn.close().await;
        res
    }

    async fn ensure_dialog_session(&self, profile_id: &str, target_id: &str, ws_url: &str) {
        {
            let guard = self.states.lock().await;
            if let Some(session) = guard
                .get(profile_id)
                .and_then(|st| st.dialog_session.as_ref())
                && session.matches(target_id, ws_url)
            {
                return;
            }
        }
        if let Ok(session) = DialogSession::connect(target_id.to_string(), ws_url.to_string()).await
        {
            let mut guard = self.states.lock().await;
            let state = guard.entry(profile_id.to_string()).or_default();
            if state.active_target_id.as_deref() == Some(target_id) {
                state.dialog_session = Some(session);
            }
        }
    }

    pub async fn new_tab(
        &self,
        profile_id: &str,
        port: u16,
        url: Option<&str>,
    ) -> Result<CdpTarget, McpError> {
        let _ = self.list_page_targets(port).await?;
        let path = match url.map(str::trim).filter(|u| !u.is_empty()) {
            Some(u) => format!("/json/new?{}", encode_query_component(u)),
            None => "/json/new".to_string(),
        };
        let (status, body) = match cdp_http_request(port, "PUT", &path).await {
            Ok((405, _)) => cdp_http_request(port, "GET", &path).await?,
            other => other?,
        };
        if !(200..300).contains(&status) {
            return Err(McpError::Cdp(format!(
                "failed to open new tab (HTTP {status}): {body}"
            )));
        }
        let target: CdpTarget = serde_json::from_str(&body)
            .map_err(|e| McpError::Cdp(format!("parse /json/new response: {e}")))?;
        self.set_active_target(profile_id, target.id.clone()).await;
        Ok(target)
    }

    pub async fn switch_tab(
        &self,
        profile_id: &str,
        port: u16,
        target_id: &str,
    ) -> Result<CdpTarget, McpError> {
        let pages = self.list_page_targets(port).await?;
        let target = pages
            .into_iter()
            .find(|t| t.id == target_id)
            .ok_or_else(|| McpError::Cdp(format!("tab not found: {target_id}")))?;
        let _ = cdp_http_request(port, "GET", &format!("/json/activate/{target_id}")).await;
        self.set_active_target(profile_id, target.id.clone()).await;
        Ok(target)
    }

    pub async fn close_tab(
        &self,
        profile_id: &str,
        port: u16,
        target_id: Option<&str>,
    ) -> Result<String, McpError> {
        let resolved_id = match target_id.map(str::trim).filter(|s| !s.is_empty()) {
            Some(id) => id.to_string(),
            None => self.resolve_active_target(profile_id, port).await?.id,
        };
        let (status, body) =
            cdp_http_request(port, "GET", &format!("/json/close/{resolved_id}")).await?;
        if !(200..300).contains(&status) {
            return Err(McpError::Cdp(format!(
                "failed to close tab {resolved_id} (HTTP {status}): {body}"
            )));
        }
        let current = self.active_target_id(profile_id).await;
        if current.as_deref() == Some(resolved_id.as_str()) {
            let mut guard = self.states.lock().await;
            if let Some(st) = guard.get_mut(profile_id) {
                st.active_target_id = None;
                st.dialog_session = None;
            }
        }
        Ok(resolved_id)
    }
}
