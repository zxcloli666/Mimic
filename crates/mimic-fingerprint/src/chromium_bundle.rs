use crate::FingerprintError;
use crate::chromium_newtab::generate_newtab_assets;
use crate::chromium_rules::generate_dnr_rules_json;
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
    declarative_net_request: DeclarativeNetRequest,
    chrome_url_overrides: ChromeUrlOverrides,
    content_scripts: Vec<ChromiumContentScript>,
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
    fs::create_dir_all(&paths.extension_dir)?;

    let manifest = ChromiumManifest {
        manifest_version: 3,
        name: "Mimic Environment",
        version: "1.0.0",
        permissions: vec![
            "declarativeNetRequest",
            "declarativeNetRequestWithHostAccess",
        ],
        host_permissions: vec!["<all_urls>"],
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
        content_scripts: vec![ChromiumContentScript {
            matches: vec!["<all_urls>"],
            js: vec!["fingerprint.js"],
            run_at: "document_start",
            all_frames: true,
            match_about_blank: true,
            match_origin_as_fallback: true,
            world: "MAIN",
        }],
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

    Ok(paths.extension_dir.clone())
}
