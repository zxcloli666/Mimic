const VAULT_BG_STORE_JS: &str = include_str!("../assets/vault_bg_store.js");
const VAULT_BG_JS: &str = include_str!("../assets/vault_bg.js");
const VAULT_DOM_JS: &str = include_str!("../assets/vault_dom.js");
const VAULT_UI_STYLES_JS: &str = include_str!("../assets/vault_ui_styles.js");
const VAULT_UI_JS: &str = include_str!("../assets/vault_ui.js");
const VAULT_SAVE_BAR_JS: &str = include_str!("../assets/vault_save_bar.js");
const VAULT_AUTOFILL_JS: &str = include_str!("../assets/vault_autofill.js");
const VAULT_POPUP_HTML: &str = include_str!("../assets/vault_popup.html");
const VAULT_POPUP_CSS: &str = include_str!("../assets/vault_popup.css");
const VAULT_POPUP_JS: &str = include_str!("../assets/vault_popup.js");

pub const VAULT_EXTENSION_FILES: &[&str] = &[
    "vault_bg_store.js",
    "vault_bg.js",
    "vault_dom.js",
    "vault_ui_styles.js",
    "vault_ui.js",
    "vault_save_bar.js",
    "vault_autofill.js",
    "vault_popup.html",
    "vault_popup.css",
    "vault_popup.js",
];

pub struct VaultExtensionAssets {
    pub background_store_js: &'static str,
    pub background_js: String,
    pub dom_js: &'static str,
    pub ui_styles_js: &'static str,
    pub ui_js: &'static str,
    pub save_bar_js: &'static str,
    pub autofill_js: &'static str,
    pub popup_html: &'static str,
    pub popup_css: &'static str,
    pub popup_js: &'static str,
}

pub fn generate_vault_extension_assets(
    profile_id: &str,
    bridge_url: &str,
    token: &str,
) -> VaultExtensionAssets {
    let base_lit = serde_json::to_string(bridge_url.trim_end_matches('/'))
        .unwrap_or_else(|_| "\"\"".to_string());
    let token_lit = serde_json::to_string(token).unwrap_or_else(|_| "\"\"".to_string());
    let profile_lit = serde_json::to_string(profile_id).unwrap_or_else(|_| "\"\"".to_string());

    let background_js = format!(
        "globalThis.__MIMIC_VAULT_CFG = {{ baseUrl: {base_lit}, token: {token_lit}, profileId: {profile_lit} }};\n{VAULT_BG_JS}"
    );

    VaultExtensionAssets {
        background_store_js: VAULT_BG_STORE_JS,
        background_js,
        dom_js: VAULT_DOM_JS,
        ui_styles_js: VAULT_UI_STYLES_JS,
        ui_js: VAULT_UI_JS,
        save_bar_js: VAULT_SAVE_BAR_JS,
        autofill_js: VAULT_AUTOFILL_JS,
        popup_html: VAULT_POPUP_HTML,
        popup_css: VAULT_POPUP_CSS,
        popup_js: VAULT_POPUP_JS,
    }
}
