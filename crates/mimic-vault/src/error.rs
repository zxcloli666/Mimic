use std::path::PathBuf;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum VaultError {
    #[error("vault is locked")]
    Locked,
    #[error("vault file already exists: {0}")]
    AlreadyExists(PathBuf),
    #[error("vault file not found: {0}")]
    NotFound(PathBuf),
    #[error("invalid master password")]
    InvalidPassword,
    #[error("invalid kdbx format: {0}")]
    InvalidFormat(String),
    #[error("validation error: {0}")]
    Validation(String),
    #[error("crypto error: {0}")]
    Crypto(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}
