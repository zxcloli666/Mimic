pub const INDEX_HTML_TEMPLATE: &str = include_str!("../assets/index.html");
pub const TOKENS_CSS: &str = include_str!("../assets/tokens.css");
pub const LAYOUT_CSS: &str = include_str!("../assets/layout.css");
pub const COMPONENTS_CSS: &str = include_str!("../assets/components.css");
pub const MODAL_CSS: &str = include_str!("../assets/modal.css");
pub const TZ_MAP_CSS: &str = include_str!("../assets/tz_map.css");
pub const ICONS_JS: &str = include_str!("../assets/icons.js");
pub const IPC_JS: &str = include_str!("../assets/ipc.js");
pub const STATE_JS: &str = include_str!("../assets/state.js");
pub const SIDEBAR_JS: &str = include_str!("../assets/sidebar.js");
pub const PROFILES_VIEW_JS: &str = include_str!("../assets/profiles_view.js");
pub const PROXIES_VIEW_JS: &str = include_str!("../assets/proxies_view.js");
pub const VAULT_VIEW_JS: &str = include_str!("../assets/vault_view.js");
pub const TZ_MAP_SVG_JS: &str = include_str!("../assets/tz_map_svg.js");
pub const TZ_MAP_JS: &str = include_str!("../assets/tz_map.js");
pub const EDITOR_MODAL_JS: &str = include_str!("../assets/editor_modal.js");
pub const APP_JS: &str = include_str!("../assets/app.js");

pub fn render_index_html() -> String {
    INDEX_HTML_TEMPLATE
        .replace("/*__TOKENS_CSS__*/", TOKENS_CSS)
        .replace("/*__LAYOUT_CSS__*/", LAYOUT_CSS)
        .replace("/*__COMPONENTS_CSS__*/", COMPONENTS_CSS)
        .replace("/*__MODAL_CSS__*/", MODAL_CSS)
        .replace("/*__TZ_MAP_CSS__*/", TZ_MAP_CSS)
        .replace("/*__ICONS_JS__*/", ICONS_JS)
        .replace("/*__IPC_JS__*/", IPC_JS)
        .replace("/*__STATE_JS__*/", STATE_JS)
        .replace("/*__SIDEBAR_JS__*/", SIDEBAR_JS)
        .replace("/*__PROFILES_VIEW_JS__*/", PROFILES_VIEW_JS)
        .replace("/*__PROXIES_VIEW_JS__*/", PROXIES_VIEW_JS)
        .replace("/*__VAULT_VIEW_JS__*/", VAULT_VIEW_JS)
        .replace("/*__TZ_MAP_SVG_JS__*/", TZ_MAP_SVG_JS)
        .replace("/*__TZ_MAP_JS__*/", TZ_MAP_JS)
        .replace("/*__EDITOR_MODAL_JS__*/", EDITOR_MODAL_JS)
        .replace("/*__APP_JS__*/", APP_JS)
}
