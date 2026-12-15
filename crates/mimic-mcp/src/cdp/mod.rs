pub mod actions;
pub mod client;
pub mod deep;
pub mod dialog;
pub mod http;
pub mod input;
pub mod keys;
pub mod scripts;
pub mod upload;
pub mod ws;

pub use client::{CdpConnection, CdpManager};
pub use http::CdpTarget;
pub use ws::WsClient;
