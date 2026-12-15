pub mod cdp;
pub mod error;
pub mod protocol;
pub mod server;
pub mod signals;
pub mod tools;

#[cfg(test)]
mod tests_mcp;
#[cfg(test)]
mod tests_vault_mcp;
#[cfg(test)]
mod tests_ws;

pub use error::McpError;
pub use protocol::{
    JsonRpcError, JsonRpcRequest, JsonRpcResponse, ToolCallResult, ToolContent, ToolDefinition,
};
pub use server::{McpContext, McpServer};
