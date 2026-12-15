pub mod mcp_harness;
pub mod mock_http_proxy;
pub mod mock_socks5;
pub mod net_helpers;
pub mod vault_e2e_fixtures;
pub mod vault_popup_harness;

pub mod mock_proxies {
    pub use crate::mock_http_proxy::{
        MockHttpProxy, spawn_http_auth_server, spawn_https_auth_server,
    };
    pub use crate::mock_socks5::{MockSocks5Proxy, spawn_socks5_auth_server};
}
