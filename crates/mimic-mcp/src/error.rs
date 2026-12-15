use mimic_core::CoreError;
use mimic_launcher::LaunchError;
use mimic_store::StoreError;
use mimic_vault::VaultError;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum McpError {
    #[error("invalid arguments: {0}")]
    InvalidArgs(String),

    #[error("unknown tool: {0}")]
    UnknownTool(String),

    #[error("profile not found: {0}")]
    ProfileNotFound(String),

    #[error("profile is not running: {0}")]
    ProfileNotRunning(String),

    #[error("profile {0} was launched without CDP enabled")]
    CdpNotEnabled(String),

    #[error("cdp error: {0}")]
    Cdp(String),

    #[error("websocket error: {0}")]
    WebSocket(String),

    #[error("timeout: {0}")]
    Timeout(String),

    #[error(transparent)]
    Core(#[from] CoreError),

    #[error(transparent)]
    Store(#[from] StoreError),

    #[error(transparent)]
    Launch(#[from] LaunchError),

    #[error(transparent)]
    Vault(#[from] VaultError),

    #[error(transparent)]
    Json(#[from] serde_json::Error),

    #[error(transparent)]
    Io(#[from] std::io::Error),
}
