use mimic_core::{FingerprintSpec, ProfileId, ProfilePaths, TargetBrowser, TargetOs};
use mimic_fingerprint::{write_chromium_bundle, write_chromium_bundle_with_vault};
use serde_json::Value;
use std::fs;
use tempfile::TempDir;

#[test]
fn write_chromium_bundle_with_vault_adds_isolated_autofill_and_worker() {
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

    assert_eq!(manifest["background"]["service_worker"], "vault_bg.js");
    let scripts = manifest["content_scripts"].as_array().unwrap();
    assert_eq!(scripts.len(), 2);
    assert_eq!(scripts[0]["world"], "MAIN");
    assert_eq!(scripts[1]["world"], "ISOLATED");
    assert_eq!(scripts[1]["run_at"], "document_idle");
    assert_eq!(
        scripts[1]["js"],
        serde_json::json!(["vault_ui.js", "vault_autofill.js"])
    );

    let bg = fs::read_to_string(ext_dir.join("vault_bg.js")).unwrap();
    assert!(bg.contains("http://127.0.0.1:45123"));
    assert!(bg.contains("deadbeef01234567"));
    assert!(bg.contains("p-vault-1"));
    assert!(bg.contains("X-Mimic-Vault-Token"));

    if let Ok(output) = std::process::Command::new("node")
        .arg("--check")
        .arg(ext_dir.join("vault_bg.js"))
        .output()
    {
        assert!(
            output.status.success(),
            "vault_bg.js syntax error: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    let ui = fs::read_to_string(ext_dir.join("vault_ui.js")).unwrap();
    assert!(ui.contains("attachShadow"));
    assert!(ui.contains("Mimic Пароли"));
    assert!(!ui.contains("deadbeef01234567"));

    let autofill = fs::read_to_string(ext_dir.join("vault_autofill.js")).unwrap();
    assert!(autofill.contains("vault_match"));
    assert!(autofill.contains("vault_save"));
    assert!(!autofill.contains("deadbeef01234567"));

    let fp = fs::read_to_string(ext_dir.join("fingerprint.js")).unwrap();
    assert!(!fp.contains("deadbeef01234567"));

    write_chromium_bundle(&paths, &spec).unwrap();
    let manifest_no_vault: Value =
        serde_json::from_str(&fs::read_to_string(ext_dir.join("manifest.json")).unwrap()).unwrap();
    assert!(manifest_no_vault.get("background").is_none());
    assert_eq!(manifest_no_vault["content_scripts"].as_array().unwrap().len(), 1);
    assert!(!ext_dir.join("vault_bg.js").exists());
}
