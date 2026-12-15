use mimic_core::{
    FingerprintSpec, ProfileId, ProfilePaths, TargetBrowser, TargetOs, WebRtcMode,
};
use mimic_fingerprint::{
    generate_fingerprint_script, write_chromium_bundle, write_firefox_bundle,
};
use std::fs;
use std::process::Command;
use tempfile::TempDir;

#[test]
fn generated_scripts_pass_node_syntax_check() {
    let dir = TempDir::new().unwrap();
    for (idx, (browser, os)) in [
        (TargetBrowser::Chrome, TargetOs::Windows),
        (TargetBrowser::Edge, TargetOs::Linux),
        (TargetBrowser::Safari, TargetOs::MacOs),
        (TargetBrowser::Firefox, TargetOs::MacOs),
    ]
    .into_iter()
    .enumerate()
    {
        let spec = FingerprintSpec::preset(browser, os, idx as u64 + 1);
        let script = generate_fingerprint_script(&spec);
        let js_path = dir.path().join(format!("fp_{idx}.js"));
        fs::write(&js_path, &script).unwrap();

        let status = Command::new("node")
            .arg("--check")
            .arg(&js_path)
            .status()
            .expect("node should be available");
        assert!(status.success(), "syntax check failed for {browser:?}");

        let paths =
            ProfilePaths::for_profile(dir.path(), &ProfileId::from(format!("p-{idx}"))).unwrap();
        let ext_dir = write_chromium_bundle(&paths, &spec).unwrap();
        let newtab_status = Command::new("node")
            .arg("--check")
            .arg(ext_dir.join("newtab.js"))
            .status()
            .expect("node should be available");
        assert!(newtab_status.success(), "newtab.js syntax check failed");

        write_firefox_bundle(&paths, &spec, 8080).unwrap();
        let ff_js = paths
            .firefox_dir
            .join("extensions/mimic-fp@mimic.local/fingerprint.js");
        let ff_status = Command::new("node")
            .arg("--check")
            .arg(&ff_js)
            .status()
            .expect("node should be available");
        assert!(ff_status.success(), "firefox wrapper syntax check failed");
    }
}

#[test]
fn js_spoof_runtime_behavior_in_node_vm() {
    let dir = TempDir::new().unwrap();

    let mut chrome_spec = FingerprintSpec::preset(TargetBrowser::Chrome, TargetOs::Windows, 42);
    chrome_spec.locale = "ru-RU".to_string();
    chrome_spec.accept_language = "ru-RU,ru;q=0.9,en-US;q=0.8".to_string();
    chrome_spec.timezone = "America/New_York".to_string();
    chrome_spec.webrtc = WebRtcMode::ProxyOnly;

    let mut safari_spec = FingerprintSpec::preset(TargetBrowser::Safari, TargetOs::MacOs, 42);
    safari_spec.timezone = "Europe/Moscow".to_string();
    safari_spec.webrtc = WebRtcMode::Disabled;

    let mut ff_spec = FingerprintSpec::preset(TargetBrowser::Firefox, TargetOs::Linux, 77);
    ff_spec.timezone = "Asia/Kolkata".to_string();
    ff_spec.webrtc = WebRtcMode::PublicOnly;

    let mut alt_chrome = chrome_spec.clone();
    alt_chrome.noise_seed = 999999;

    let chrome_js = dir.path().join("chrome.js");
    let safari_js = dir.path().join("safari.js");
    let ff_js = dir.path().join("ff.js");
    let alt_chrome_js = dir.path().join("chrome_alt.js");

    fs::write(&chrome_js, generate_fingerprint_script(&chrome_spec)).unwrap();
    fs::write(&safari_js, generate_fingerprint_script(&safari_spec)).unwrap();
    fs::write(&ff_js, generate_fingerprint_script(&ff_spec)).unwrap();
    fs::write(&alt_chrome_js, generate_fingerprint_script(&alt_chrome)).unwrap();

    let runner = dir.path().join("verify.mjs");
    fs::write(&runner, include_str!("js_vm_harness.mjs")).unwrap();

    let output = Command::new("node")
        .arg(&runner)
        .arg(&chrome_js)
        .arg(&safari_js)
        .arg(&ff_js)
        .arg(&alt_chrome_js)
        .output()
        .expect("node failed to run");

    assert!(
        output.status.success(),
        "JS VM harness failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
