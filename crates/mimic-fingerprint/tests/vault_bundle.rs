use mimic_core::{FingerprintSpec, ProfileId, ProfilePaths, TargetBrowser, TargetOs};
use mimic_fingerprint::{write_chromium_bundle, write_chromium_bundle_with_vault};
use serde_json::Value;
use std::fs;
use tempfile::TempDir;

#[test]
fn write_chromium_bundle_with_vault_adds_isolated_autofill_worker_and_popup() {
    let dir = TempDir::new().unwrap();
    let paths = ProfilePaths::for_profile(dir.path(), &ProfileId::from("p-vault-1")).unwrap();
    let spec = FingerprintSpec::preset(TargetBrowser::Chrome, TargetOs::MacOs, 7);

    let ext_dir = write_chromium_bundle_with_vault(
        &paths,
        &spec,
        "p-vault-1",
        Some(("http://127.0.0.1:45123", "deadbeef01234567")),
    )
    .unwrap();

    let manifest_raw = fs::read_to_string(ext_dir.join("manifest.json")).unwrap();
    let manifest: Value = serde_json::from_str(&manifest_raw).unwrap();

    let sw_file = manifest["background"]["service_worker"]
        .as_str()
        .expect("service_worker filename");
    assert!(
        sw_file.starts_with("vault_bg_") && sw_file.ends_with(".js") && sw_file != "vault_bg_store.js",
        "unexpected service_worker filename: {sw_file}"
    );
    assert_eq!(manifest["action"]["default_popup"], "vault_popup.html");
    assert_eq!(manifest["action"]["default_title"], "Mimic Пароли");

    let perms = manifest["permissions"].as_array().unwrap();
    for expected in ["declarativeNetRequest", "tabs", "activeTab", "storage"] {
        assert!(perms.iter().any(|p| p == expected), "missing permission {expected}");
    }

    let scripts = manifest["content_scripts"].as_array().unwrap();
    assert_eq!(scripts.len(), 2);
    assert_eq!(scripts[0]["world"], "MAIN");
    assert_eq!(scripts[1]["world"], "ISOLATED");
    assert_eq!(scripts[1]["run_at"], "document_idle");
    assert_eq!(
        scripts[1]["js"],
        serde_json::json!([
            "vault_dom.js",
            "vault_ui_styles.js",
            "vault_ui.js",
            "vault_save_bar.js",
            "vault_autofill.js"
        ])
    );

    let bridge_cfg: Value = serde_json::from_str(
        &fs::read_to_string(ext_dir.join("vault_bridge.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(bridge_cfg["base_url"], "http://127.0.0.1:45123");
    assert_eq!(bridge_cfg["token"], "deadbeef01234567");

    let bg_store = fs::read_to_string(ext_dir.join("vault_bg_store.js")).unwrap();
    assert!(bg_store.contains("vault_bridge.json"));
    assert!(bg_store.contains("X-Mimic-Vault-Token"));
    assert!(bg_store.contains("no-store"));

    let bg = fs::read_to_string(ext_dir.join(sw_file)).unwrap();
    assert!(!bg.contains("deadbeef01234567"), "token must not be hardcoded in service worker");
    assert!(bg.contains("p-vault-1"));
    assert!(bg.contains("vault_reconnect"));
    assert!(bg.contains("/v1/entries"));
    assert!(bg.contains("/v1/unlock"));
    assert!(bg.contains("/v1/create"));
    assert!(bg.contains("capture_credentials"));

    let js_files = [
        "vault_bg_store.js",
        sw_file,
        "vault_dom.js",
        "vault_ui_styles.js",
        "vault_ui.js",
        "vault_save_bar.js",
        "vault_autofill.js",
        "vault_popup.js",
    ];
    for file in js_files {
        let path = ext_dir.join(file);
        assert!(path.is_file(), "missing {file}");
        if let Ok(output) = std::process::Command::new("node")
            .arg("--check")
            .arg(&path)
            .output()
        {
            assert!(
                output.status.success(),
                "{file} syntax error: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
        let content = fs::read_to_string(&path).unwrap();
        assert!(!content.contains("deadbeef01234567"), "token leaked into {file}");
    }

    let ui_styles = fs::read_to_string(ext_dir.join("vault_ui_styles.js")).unwrap();
    assert!(ui_styles.contains("attachShadow"));
    assert!(ui_styles.contains("key-btn"));

    let ui = fs::read_to_string(ext_dir.join("vault_ui.js")).unwrap();
    assert!(ui.contains("Mimic Пароли"));
    assert!(ui.contains("Выбрать из всех паролей..."));
    assert!(ui.contains("Повторить"));

    let save_bar = fs::read_to_string(ext_dir.join("vault_save_bar.js")).unwrap();
    assert!(save_bar.contains("Обновить пароль в Mimic?"));
    assert!(save_bar.contains("Сохранить пароль в Mimic?"));
    assert!(save_bar.contains("Повторить"));

    let autofill = fs::read_to_string(ext_dir.join("vault_autofill.js")).unwrap();
    assert!(autofill.contains("vault_match"));
    assert!(autofill.contains("vault_reconnect"));
    assert!(autofill.contains("vault_save"));
    assert!(autofill.contains("fill_credentials"));
    assert!(autofill.contains("check_pending_save"));

    let popup_html = fs::read_to_string(ext_dir.join("vault_popup.html")).unwrap();
    let popup_css = fs::read_to_string(ext_dir.join("vault_popup.css")).unwrap();
    let popup_js = fs::read_to_string(ext_dir.join("vault_popup.js")).unwrap();
    assert!(popup_html.contains("vault_popup.js"));
    assert!(popup_html.contains("Mimic Пароли"));
    assert!(popup_html.contains("retry-btn"));
    assert!(popup_html.contains("refresh-btn"));
    assert!(popup_html.contains("Повторить"));
    assert!(popup_js.contains("vault_reconnect"));
    assert!(popup_js.contains("Подключение..."));
    assert!(!popup_html.contains("http://"));
    assert!(!popup_html.contains("href=\"https://"));
    assert!(!popup_html.contains("src=\"https://"));
    assert!(!popup_css.contains("http://") && !popup_css.contains("https://"));

    let fp = fs::read_to_string(ext_dir.join("fingerprint.js")).unwrap();
    assert!(!fp.contains("deadbeef01234567"));

    write_chromium_bundle(&paths, &spec).unwrap();
    let manifest_no_vault: Value =
        serde_json::from_str(&fs::read_to_string(ext_dir.join("manifest.json")).unwrap()).unwrap();
    let sw_no_vault = manifest_no_vault["background"]["service_worker"]
        .as_str()
        .expect("service_worker filename");
    assert!(sw_no_vault.starts_with("vault_bg_") && sw_no_vault.ends_with(".js"));
    assert_eq!(manifest_no_vault["action"]["default_popup"], "vault_popup.html");
    assert_eq!(manifest_no_vault["content_scripts"].as_array().unwrap().len(), 2);
    let empty_cfg: Value = serde_json::from_str(
        &fs::read_to_string(ext_dir.join("vault_bridge.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(empty_cfg["base_url"], "");
    assert_eq!(empty_cfg["token"], "");
}
