pub mod aes256;
pub mod bridge;
mod bridge_descriptor;
mod bridge_entries;
mod bridge_handlers;
#[cfg(test)]
mod bridge_tests;
pub mod error;
pub mod generator;
pub mod kdbx_format;
mod kdbx_header;
pub mod kdbx_xml;
mod kdbx_xml_write;
pub mod manager;
mod manager_ops;
pub mod salsa20;
mod storage;
pub mod types;
mod url_match;

pub use bridge::{
    LiveBridgeEndpoint, VAULT_BRIDGE_CONFIG_FILE, VAULT_TOKEN_HEADER, VaultBridgeServer,
    sync_vault_bridge_to_extensions,
};
pub use error::VaultError;
pub use generator::generate_password;
pub use kdbx_format::{KDBX_MAGIC, KDBX_VERSION_3_1};
pub use manager::VaultManager;
pub use types::{VaultEntry, VaultStatus};
