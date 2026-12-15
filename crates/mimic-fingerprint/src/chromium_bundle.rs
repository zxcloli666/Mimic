use crate::FingerprintError;
use crate::chromium_newtab::generate_newtab_assets;
use crate::chromium_rules::generate_dnr_rules_json;
use crate::chromium_vault::{VAULT_BRIDGE_CONFIG_FILE, generate_vault_extension_assets};
use crate::js_generator::generate_fingerprint_script;
use mimic_core::{FingerprintSpec, ProfilePaths};
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Serialize)]
struct ChromiumManifest {
    manifest_version: u8,
    name: &'static str,
    version: String,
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
    service_worker: String,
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

    let (bridge_url, token) = vault
        .filter(|(url, tok)| !url.trim().is_empty() && !tok.trim().is_empty())
        .unwrap_or(("", ""));

    let content_scripts = vec![
        ChromiumContentScript {
            matches: vec!["<all_urls>"],
            js: vec!["fingerprint.js"],
            run_at: "document_start",
            all_frames: true,
            match_about_blank: true,
            match_origin_as_fallback: true,
            world: "MAIN",
        },
        ChromiumContentScript {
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
        },
    ];

    let permissions = vec![
        "declarativeNetRequest",
        "declarativeNetRequestWithHostAccess",
        "tabs",
        "activeTab",
        "storage",
    ];

    let action = Some(ChromiumAction {
        default_popup: "vault_popup.html",
        default_title: "Mimic Пароли",
    });

    let rules_json = generate_dnr_rules_json(spec)?;
    let script = generate_fingerprint_script(spec);
    let newtab = generate_newtab_assets(spec);
    let vault_assets = generate_vault_extension_assets(profile_id, bridge_url, token);

    let content_hash = fnv1a32(&[
        b"mimic-ext-v2",
        vault_assets.background_store_js.as_bytes(),
        vault_assets.background_js.as_bytes(),
        vault_assets.dom_js.as_bytes(),
        vault_assets.ui_styles_js.as_bytes(),
        vault_assets.ui_js.as_bytes(),
        vault_assets.save_bar_js.as_bytes(),
        vault_assets.autofill_js.as_bytes(),
        vault_assets.popup_html.as_bytes(),
        vault_assets.popup_css.as_bytes(),
        vault_assets.popup_js.as_bytes(),
        rules_json.as_bytes(),
    ]);
    let manifest_version = resolve_manifest_version(&paths.extension_dir, content_hash);
    let service_worker_file = format!("vault_bg_{content_hash:08x}.js");
    let background = Some(ChromiumBackground {
        service_worker: service_worker_file.clone(),
    });

    let manifest = ChromiumManifest {
        manifest_version: 3,
        name: "Mimic Environment",
        version: manifest_version,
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
    fs::write(paths.extension_dir.join("rules.json"), rules_json)?;
    fs::write(paths.extension_dir.join("fingerprint.js"), script)?;
    fs::write(paths.extension_dir.join("newtab.html"), newtab.html)?;
    fs::write(paths.extension_dir.join("newtab.css"), newtab.css)?;
    fs::write(paths.extension_dir.join("newtab.js"), newtab.js)?;

    cleanup_stale_service_workers(&paths.extension_dir, &service_worker_file);
    write_private_file(
        &paths.extension_dir.join(VAULT_BRIDGE_CONFIG_FILE),
        vault_assets.bridge_config_json.as_bytes(),
    )?;
    fs::write(paths.extension_dir.join("vault_bg_store.js"), vault_assets.background_store_js)?;
    fs::write(paths.extension_dir.join(&service_worker_file), &vault_assets.background_js)?;
    fs::write(paths.extension_dir.join("vault_dom.js"), vault_assets.dom_js)?;
    fs::write(paths.extension_dir.join("vault_ui_styles.js"), vault_assets.ui_styles_js)?;
    fs::write(paths.extension_dir.join("vault_ui.js"), vault_assets.ui_js)?;
    fs::write(paths.extension_dir.join("vault_save_bar.js"), vault_assets.save_bar_js)?;
    fs::write(paths.extension_dir.join("vault_autofill.js"), vault_assets.autofill_js)?;
    fs::write(paths.extension_dir.join("vault_popup.html"), vault_assets.popup_html)?;
    fs::write(paths.extension_dir.join("vault_popup.css"), vault_assets.popup_css)?;
    fs::write(paths.extension_dir.join("vault_popup.js"), vault_assets.popup_js)?;

    Ok(paths.extension_dir.clone())
}

fn cleanup_stale_service_workers(extension_dir: &Path, active_file: &str) {
    let Ok(entries) = fs::read_dir(extension_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(s) = name.to_str() else {
            continue;
        };
        let is_old_sw = s == "vault_bg.js"
            || (s.starts_with("vault_bg_") && s.ends_with(".js") && s != "vault_bg_store.js");
        if is_old_sw && s != active_file {
            let _ = fs::remove_file(entry.path());
        }
    }
}

fn resolve_manifest_version(extension_dir: &Path, hash: u32) -> String {
    let hi = (hash >> 16) as u16;
    let lo = (hash & 0xffff) as u16;
    if let Some((2, rev, old_hi, old_lo)) = read_existing_manifest_version(extension_dir)
        && rev >= 1
    {
        if old_hi == hi && old_lo == lo {
            return format!("2.{rev}.{hi}.{lo}");
        }
        let next_rev = if rev == u16::MAX { 1 } else { rev + 1 };
        return format!("2.{next_rev}.{hi}.{lo}");
    }
    format!("2.1.{hi}.{lo}")
}

fn read_existing_manifest_version(extension_dir: &Path) -> Option<(u16, u16, u16, u16)> {
    let raw = fs::read_to_string(extension_dir.join("manifest.json")).ok()?;
    let val: serde_json::Value = serde_json::from_str(&raw).ok()?;
    let ver = val.get("version")?.as_str()?;
    let mut nums = ver.split('.').map(|s| s.parse::<u16>().ok());
    let a = nums.next()??;
    let b = nums.next()??;
    let c = nums.next()??;
    let d = nums.next()??;
    if nums.next().is_some() {
        return None;
    }
    Some((a, b, c, d))
}

fn fnv1a32(parts: &[&[u8]]) -> u32 {
    let mut hash: u32 = 0x811c_9dc5;
    for chunk in parts {
        for &b in *chunk {
            hash ^= u32::from(b);
            hash = hash.wrapping_mul(0x0100_0193);
        }
        hash ^= 0xff;
        hash = hash.wrapping_mul(0x0100_0193);
    }
    hash
}

fn write_private_file(path: &Path, content: &[u8]) -> Result<(), std::io::Error> {
    fs::write(path, content)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    }
    Ok(())
}
