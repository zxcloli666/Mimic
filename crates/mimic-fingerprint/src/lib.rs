pub mod chromium_bundle;
mod chromium_newtab;
mod chromium_rules;
mod chromium_vault;
pub mod firefox_bundle;
pub mod headers;
pub mod js_generator;
mod js_graphics;
mod js_intl_rtc;
mod js_navigator;
mod js_rtc_worker;

pub use chromium_bundle::{write_chromium_bundle, write_chromium_bundle_with_vault};
pub use firefox_bundle::write_firefox_bundle;
pub use headers::HeaderProfile;
pub use js_generator::{generate_fingerprint_script, generate_worker_preamble};
pub use mimic_core::HttpHeaderNormalizer;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum FingerprintError {
    #[error("filesystem error: {0}")]
    Io(#[from] std::io::Error),
    #[error("json serialization error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("core validation error: {0}")]
    Core(#[from] mimic_core::CoreError),
}

#[cfg(test)]
mod tests {
    use super::write_chromium_bundle_with_vault;
    use mimic_core::{FingerprintSpec, ProfileId, ProfilePaths, TargetBrowser, TargetOs};
    use std::fs;
    use tempfile::TempDir;

    fn read_manifest_version(ext_dir: &std::path::Path) -> String {
        let raw = fs::read_to_string(ext_dir.join("manifest.json")).unwrap();
        let val: serde_json::Value = serde_json::from_str(&raw).unwrap();
        val["version"].as_str().unwrap().to_string()
    }

    #[test]
    fn manifest_version_upgrades_legacy_and_bumps_on_content_change() {
        let dir = TempDir::new().unwrap();
        let id = ProfileId::new();
        let paths = ProfilePaths::for_profile(dir.path(), &id).unwrap();
        fs::create_dir_all(&paths.extension_dir).unwrap();
        fs::write(
            paths.extension_dir.join("manifest.json"),
            r#"{"manifest_version":3,"name":"Mimic Environment","version":"1.0.0"}"#,
        )
        .unwrap();
        fs::write(paths.extension_dir.join("vault_bg.js"), "// legacy").unwrap();

        let spec = FingerprintSpec::preset(TargetBrowser::Chrome, TargetOs::MacOs, 42);
        let ext = write_chromium_bundle_with_vault(
            &paths,
            &spec,
            id.as_str(),
            Some(("http://127.0.0.1:41001", "tok-1")),
        )
        .unwrap();
        let v1 = read_manifest_version(&ext);
        assert!(v1.starts_with("2.1."), "expected upgraded version, got {v1}");
        assert!(!ext.join("vault_bg.js").exists(), "legacy vault_bg.js must be removed");
        let sw1 = serde_json::from_str::<serde_json::Value>(
            &fs::read_to_string(ext.join("manifest.json")).unwrap(),
        )
        .unwrap()["background"]["service_worker"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(ext.join(&sw1).is_file());

        let _ = write_chromium_bundle_with_vault(
            &paths,
            &spec,
            id.as_str(),
            Some(("http://127.0.0.1:41002", "tok-2")),
        )
        .unwrap();
        let v2 = read_manifest_version(&ext);
        assert_eq!(v1, v2);

        let spec_ff = FingerprintSpec::preset(TargetBrowser::Firefox, TargetOs::Linux, 42);
        let _ = write_chromium_bundle_with_vault(
            &paths,
            &spec_ff,
            id.as_str(),
            Some(("http://127.0.0.1:41002", "tok-2")),
        )
        .unwrap();
        let v3 = read_manifest_version(&ext);
        assert!(v3.starts_with("2.2."), "expected bumped revision 2.2.*, got {v3}");
        let sw3 = serde_json::from_str::<serde_json::Value>(
            &fs::read_to_string(ext.join("manifest.json")).unwrap(),
        )
        .unwrap()["background"]["service_worker"]
            .as_str()
            .unwrap()
            .to_string();
        assert_ne!(sw1, sw3);
        assert!(!ext.join(&sw1).exists(), "stale versioned service worker must be cleaned up");
        assert!(ext.join(&sw3).is_file());
    }
}
