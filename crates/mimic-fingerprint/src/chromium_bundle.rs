use crate::FingerprintError;
use crate::chromium_newtab::generate_newtab_assets;
use crate::chromium_rules::generate_dnr_rules_json;
use crate::chromium_vault::{VAULT_EXTENSION_FILES, generate_vault_extension_assets};
use crate::js_generator::generate_fingerprint_script;
use mimic_core::{FingerprintSpec, ProfilePaths};
use serde::Serialize;
use std::fs;
use std::path::PathBuf;

#[derive(Serialize)]
struct ChromiumManifest {
    manifest_version: u8,
    name: &'static str,
    version: &'static str,
    permissions: Vec<&'static str>,
    host_permissions: Vec<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    action: Option<ChromiumAction>,
    #[serde(skip_serializing_if = "Option::is_none")]
    background: Option<ChromiumBackground>,
    declarative_net_request: DeclarativeNetRequest,
    chrome_url_overrides: ChromeUrlOverrides,
    content_scripts: Vec<ChromiumContentScript>,
}

#[derive(Serialize)]
struct ChromiumAction {
    default_popup: &'static str,
    default_title: &'static str,
}

#[derive(Serialize)]
struct ChromiumBackground {
    service_worker: &'static str,
}

#[derive(Serialize)]
struct DeclarativeNetRequest {
    rule_resources: Vec<RuleResource>,
}

#[derive(Serialize)]
struct RuleResource {
    id: &'static str,
    enabled: bool,
    path: &'static str,
}

#[derive(Serialize)]
struct ChromeUrlOverrides {
    newtab: &'static str,
}

#[derive(Serialize)]
struct ChromiumContentScript {
    matches: Vec<&'static str>,
    js: Vec<&'static str>,
    run_at: &'static str,
    all_frames: bool,
    match_about_blank: bool,
    match_origin_as_fallback: bool,
    world: &'static str,
}

pub fn write_chromium_bundle(
    paths: &ProfilePaths,
    spec: &FingerprintSpec,
) -> Result<PathBuf, FingerprintError> {
    write_chromium_bundle_with_vault(paths, spec, "", None)
}

pub fn write_chromium_bundle_with_vault(
    paths: &ProfilePaths,
    spec: &FingerprintSpec,
    profile_id: &str,
    vault: Option<(&str, &str)>,
) -> Result<PathBuf, FingerprintError> {
    fs::create_dir_all(&paths.extension_dir)?;

    let vault_cfg = vault.filter(|(url, tok)| !url.trim().is_empty() && !tok.trim().is_empty());

    let mut content_scripts = vec![ChromiumContentScript {
        matches: vec!["<all_urls>"],
        js: vec!["fingerprint.js"],
        run_at: "document_start",
        all_frames: true,
        match_about_blank: true,
        match_origin_as_fallback: true,
        world: "MAIN",
    }];

    let mut permissions = vec![
        "declarativeNetRequest",
        "declarativeNetRequestWithHostAccess",
    ];

    let (action, background) = if vault_cfg.is_some() {
        permissions.extend(["tabs", "activeTab", "storage"]);
        content_scripts.push(ChromiumContentScript {
            matches: vec!["<all_urls>"],
            js: vec![
                "vault_dom.js",
                "vault_ui_styles.js",
                "vault_ui.js",
                "vault_save_bar.js",
                "vault_autofill.js",
            ],
            run_at: "document_idle",
            all_frames: true,
            match_about_blank: false,
            match_origin_as_fallback: false,
            world: "ISOLATED",
        });
        (
            Some(ChromiumAction {
                default_popup: "vault_popup.html",
                default_title: "Mimic Пароли",
            }),
            Some(ChromiumBackground {
                service_worker: "vault_bg.js",
            }),
        )
    } else {
        (None, None)
    };

    let manifest = ChromiumManifest {
        manifest_version: 3,
        name: "Mimic Environment",
        version: "1.0.0",
        permissions,
        host_permissions: vec!["<all_urls>"],
        action,
        background,
        declarative_net_request: DeclarativeNetRequest {
            rule_resources: vec![RuleResource {
                id: "mimic_headers",
                enabled: true,
                path: "rules.json",
            }],
        },
        chrome_url_overrides: ChromeUrlOverrides {
            newtab: "newtab.html",
        },
        content_scripts,
    };

    let manifest_json = serde_json::to_string_pretty(&manifest)?;
    fs::write(paths.extension_dir.join("manifest.json"), manifest_json)?;

    let rules_json = generate_dnr_rules_json(spec)?;
    fs::write(paths.extension_dir.join("rules.json"), rules_json)?;

    let script = generate_fingerprint_script(spec);
    fs::write(paths.extension_dir.join("fingerprint.js"), script)?;

    let newtab = generate_newtab_assets(spec);
    fs::write(paths.extension_dir.join("newtab.html"), newtab.html)?;
    fs::write(paths.extension_dir.join("newtab.css"), newtab.css)?;
    fs::write(paths.extension_dir.join("newtab.js"), newtab.js)?;

    if let Some((bridge_url, token)) = vault_cfg {
        let vault_assets = generate_vault_extension_assets(profile_id, bridge_url, token);
        fs::write(paths.extension_dir.join("vault_bg_store.js"), vault_assets.background_store_js)?;
        fs::write(paths.extension_dir.join("vault_bg.js"), vault_assets.background_js)?;
        fs::write(paths.extension_dir.join("vault_dom.js"), vault_assets.dom_js)?;
        fs::write(paths.extension_dir.join("vault_ui_styles.js"), vault_assets.ui_styles_js)?;
        fs::write(paths.extension_dir.join("vault_ui.js"), vault_assets.ui_js)?;
        fs::write(paths.extension_dir.join("vault_save_bar.js"), vault_assets.save_bar_js)?;
        fs::write(paths.extension_dir.join("vault_autofill.js"), vault_assets.autofill_js)?;
        fs::write(paths.extension_dir.join("vault_popup.html"), vault_assets.popup_html)?;
        fs::write(paths.extension_dir.join("vault_popup.css"), vault_assets.popup_css)?;
        fs::write(paths.extension_dir.join("vault_popup.js"), vault_assets.popup_js)?;
    } else {
        for stale in VAULT_EXTENSION_FILES {
            let _ = fs::remove_file(paths.extension_dir.join(stale));
        }
    }

    Ok(paths.extension_dir.clone())
}
