use mimic_core::CoreError;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ProxyError {
    #[error("invalid proxy configuration: {0}")]
    InvalidConfig(#[from] CoreError),
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),
    #[error("tls error: {0}")]
    Tls(String),
    #[error("certificate error: {0}")]
    Cert(String),
    #[error("upstream proxy error: {0}")]
    Upstream(String),
    #[error("http error: {0}")]
    Http(String),
    #[error("socks5 error: {0}")]
    Socks5(String),
    #[error("protocol error: {0}")]
    Protocol(String),
}

pub(crate) fn sanitize_secret(message: &str, secret: Option<&str>) -> String {
    match secret {
        Some(pw) if !pw.is_empty() => message.replace(pw, "***"),
        _ => message.to_string(),
    }
}
