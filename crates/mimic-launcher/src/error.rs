use thiserror::Error;

#[derive(Debug, Error)]
pub enum LaunchError {
    #[error("core validation error: {0}")]
    Core(#[from] mimic_core::CoreError),
    #[error("fingerprint bundle error: {0}")]
    Fingerprint(#[from] mimic_fingerprint::FingerprintError),
    #[error("proxy bridge error: {0}")]
    Proxy(#[from] mimic_proxy::ProxyError),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("managed browser runtime is not installed: {0}")]
    RuntimeNotInstalled(String),
    #[error("managed browser runtime download failed: {0}")]
    RuntimeDownload(String),
    #[error("managed browser runtime extraction failed: {0}")]
    RuntimeExtract(String),
    #[error("unsupported platform for managed browser runtime: {0}")]
    UnsupportedPlatform(String),
    #[error("profile is already running: {0}")]
    ProfileAlreadyRunning(String),
    #[error("invalid browser binary: {0}")]
    InvalidBinary(String),
}
