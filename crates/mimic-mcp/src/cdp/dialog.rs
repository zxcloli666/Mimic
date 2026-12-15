use crate::cdp::client::CdpConnection;
use crate::error::McpError;
use serde_json::{Value, json};
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;

const ENABLE_TIMEOUT: Duration = Duration::from_secs(2);
const DRAIN_FRAME_TIMEOUT: Duration = Duration::from_secs(2);

struct DialogCommand {
    accept: bool,
    prompt_text: Option<String>,
    reply: oneshot::Sender<Result<Value, McpError>>,
}

pub struct DialogSession {
    target_id: String,
    ws_url: String,
    tx: mpsc::Sender<DialogCommand>,
    task: JoinHandle<()>,
}

impl DialogSession {
    pub async fn connect(target_id: String, ws_url: String) -> Result<Self, McpError> {
        let mut conn = CdpConnection::connect(&ws_url).await?;
        let enabled = tokio::time::timeout(
            ENABLE_TIMEOUT,
            conn.send("Page.enable", json!({})),
        )
        .await;
        if !matches!(enabled, Ok(Ok(_))) {
            conn.close().await;
            return Err(McpError::Cdp("Page.enable failed for dialog session".into()));
        }

        let (tx, rx) = mpsc::channel::<DialogCommand>(8);
        let task = tokio::spawn(run_dialog_loop(conn, rx));
        Ok(Self {
            target_id,
            ws_url,
            tx,
            task,
        })
    }

    pub fn matches(&self, target_id: &str, ws_url: &str) -> bool {
        self.target_id == target_id && self.ws_url == ws_url && !self.is_closed()
    }

    pub fn is_closed(&self) -> bool {
        self.tx.is_closed() || self.task.is_finished()
    }

    pub fn sender(&self) -> DialogHandle {
        DialogHandle {
            tx: self.tx.clone(),
        }
    }
}

impl Drop for DialogSession {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[derive(Clone)]
pub struct DialogHandle {
    tx: mpsc::Sender<DialogCommand>,
}

impl DialogHandle {
    pub async fn handle(
        &self,
        accept: bool,
        prompt_text: Option<&str>,
    ) -> Result<Value, McpError> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.tx
            .send(DialogCommand {
                accept,
                prompt_text: prompt_text.map(str::to_string),
                reply: reply_tx,
            })
            .await
            .map_err(|_| McpError::Cdp("persistent dialog session closed".into()))?;
        reply_rx
            .await
            .map_err(|_| McpError::Cdp("persistent dialog session dropped reply".into()))?
    }
}

async fn run_dialog_loop(mut conn: CdpConnection, mut rx: mpsc::Receiver<DialogCommand>) {
    loop {
        tokio::select! {
            biased;
            cmd = rx.recv() => {
                let Some(cmd) = cmd else {
                    break;
                };
                let res = handle_dialog(&mut conn, cmd.accept, cmd.prompt_text.as_deref()).await;
                let failed_ws = matches!(res, Err(McpError::WebSocket(_)));
                let _ = cmd.reply.send(res);
                if failed_ws {
                    break;
                }
            }
            ready = conn.wait_readable() => {
                if ready.is_err() {
                    break;
                }
                match tokio::time::timeout(DRAIN_FRAME_TIMEOUT, conn.recv_event_once()).await {
                    Ok(Ok(Some(_))) => {}
                    _ => break,
                }
            }
        }
    }
    conn.close().await;
}

pub async fn handle_dialog(
    conn: &mut CdpConnection,
    accept: bool,
    prompt_text: Option<&str>,
) -> Result<Value, McpError> {
    let mut params = json!({ "accept": accept });
    if let Some(text) = prompt_text {
        params["promptText"] = json!(text);
    }
    conn.send("Page.handleJavaScriptDialog", params).await?;
    Ok(json!({
        "handled": true,
        "accept": accept,
        "prompt_text": prompt_text
    }))
}
