use crate::bridge_descriptor::{
    data_root_for_vault, descriptor_path_for_vault, remove_descriptor_if_owned, write_descriptor,
};
use crate::bridge_handlers::handle_request;
use crate::generator::random_hex;
use crate::{VaultError, VaultManager};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::rt::TokioIo;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use tokio::net::TcpListener;
use tokio::sync::watch;
use tokio::task::JoinHandle;

pub use crate::bridge_descriptor::{
    LiveBridgeEndpoint, VAULT_BRIDGE_CONFIG_FILE, sync_vault_bridge_to_extensions,
};
pub use crate::bridge_handlers::VAULT_TOKEN_HEADER;

pub struct VaultBridgeServer {
    base_url: String,
    token: String,
    port: u16,
    bridge_file: Option<PathBuf>,
    shutdown_tx: Option<watch::Sender<bool>>,
    task: Option<JoinHandle<()>>,
}

impl VaultBridgeServer {
    pub async fn start(vault: VaultManager) -> Result<Self, VaultError> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let addr: SocketAddr = listener.local_addr()?;
        let port = addr.port();
        let base_url = format!("http://127.0.0.1:{port}");
        let token = random_hex(32)?;
        let (shutdown_tx, mut shutdown_rx) = watch::channel(false);

        let bridge_file = descriptor_path_for_vault(vault.path());
        if let Some(ref desc_path) = bridge_file {
            let desc = LiveBridgeEndpoint {
                base_url: base_url.clone(),
                token: token.clone(),
                pid: std::process::id(),
            };
            write_descriptor(desc_path, &desc)?;
        }
        if let Some(data_root) = data_root_for_vault(vault.path()) {
            let _ = sync_vault_bridge_to_extensions(&data_root, &base_url, &token);
        }

        let token_bg = token.clone();
        let conn_shutdown_tx = shutdown_tx.clone();
        let task = tokio::spawn(async move {
            loop {
                if *shutdown_rx.borrow() {
                    break;
                }
                tokio::select! {
                    _ = shutdown_rx.changed() => {
                        if *shutdown_rx.borrow() {
                            break;
                        }
                    }
                    accepted = listener.accept() => {
                        let Ok((stream, _peer)) = accepted else {
                            continue;
                        };
                        let vault_conn = vault.clone();
                        let token_conn = token_bg.clone();
                        let mut conn_rx = conn_shutdown_tx.subscribe();
                        tokio::spawn(async move {
                            let io = TokioIo::new(stream);
                            let svc = service_fn(move |req| {
                                handle_request(req, vault_conn.clone(), token_conn.clone())
                            });
                            let conn = http1::Builder::new().serve_connection(io, svc);
                            tokio::select! {
                                _ = wait_shutdown(&mut conn_rx) => {}
                                _ = conn => {}
                            }
                        });
                    }
                }
            }
        });

        Ok(Self {
            base_url,
            token,
            port,
            bridge_file,
            shutdown_tx: Some(shutdown_tx),
            task: Some(task),
        })
    }

    pub fn read_live_endpoint(vault_dir: &Path) -> Option<LiveBridgeEndpoint> {
        crate::bridge_descriptor::read_live_endpoint(vault_dir)
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    pub fn token(&self) -> &str {
        &self.token
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn shutdown(&mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(true);
        }
        if let Some(handle) = self.task.take() {
            handle.abort();
        }
        if let Some(desc_path) = self.bridge_file.take() {
            remove_descriptor_if_owned(&desc_path, &self.token);
        }
    }
}

async fn wait_shutdown(rx: &mut watch::Receiver<bool>) {
    loop {
        if *rx.borrow() {
            return;
        }
        if rx.changed().await.is_err() {
            return;
        }
    }
}

impl Drop for VaultBridgeServer {
    fn drop(&mut self) {
        self.shutdown();
    }
}
