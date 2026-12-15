use http::StatusCode;
use mimic_core::{
    EnginePreference, FingerprintSpec, Profile, ProfileId, ProfilePaths, ProxyConfig,
    TargetBrowser, TargetOs, WebRtcMode,
};
use mimic_fingerprint::{HeaderProfile, write_chromium_bundle};
use mimic_launcher::{
    LaunchError, LaunchManager, ManagedBinary, RuntimeKind, build_launch_spec,
};
use mimic_proxy::{ProfileProxyBridge, ProxyBridgeOptions};
use mimic_tests::net_helpers::{
    build_tls_client_config, fetch_mitm_ca_cert, send_https_via_bridge,
    send_plain_http_via_bridge, spawn_http_echo_server, spawn_https_echo_server,
};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use tempfile::TempDir;

const BROWSERS: [TargetBrowser; 4] = [
    TargetBrowser::Safari,
    TargetBrowser::Chrome,
    TargetBrowser::Edge,
    TargetBrowser::Firefox,
];
const OSES: [TargetOs; 3] = [TargetOs::MacOs, TargetOs::Windows, TargetOs::Linux];

fn build_matrix_profiles() -> Vec<Profile> {
    let configs = [
        ("ru-RU", "ru-RU,ru;q=0.9,en-US;q=0.8", "Europe/Moscow", WebRtcMode::Disabled),
        ("en-US", "en-US,en;q=0.9", "America/New_York", WebRtcMode::ProxyOnly),
        ("de-DE", "de-DE,de;q=0.9,en;q=0.8", "Europe/Berlin", WebRtcMode::PublicOnly),
    ];
    let mut out = Vec::with_capacity(12);
    let mut idx = 0usize;
    for browser in BROWSERS {
        for os in OSES {
            idx += 1;
            let seed = 1000 + (idx as u64) * 97;
            let (locale, accept_lang, tz, webrtc) = configs[idx % configs.len()];
            let mut fp = FingerprintSpec::preset(browser, os, seed);
            fp.locale = locale.to_string();
            fp.accept_language = accept_lang.to_string();
            fp.timezone = tz.to_string();
            fp.webrtc = webrtc;
            out.push(Profile {
                id: ProfileId::from(format!("bench-{idx:02}")),
                name: format!("{browser:?}-{os:?}"),
                folder: None,
                tags: Vec::new(),
                notes: String::new(),
                engine: EnginePreference::Auto,
                proxy: ProxyConfig::direct(),
                fingerprint: fp,
                created_at: 1_700_000_000,
                updated_at: 1_700_000_000,
                last_launched_at: None,
            });
        }
    }
    out
}

#[tokio::test]
async fn profiles_bundles_launch_specs_headers_and_js_vm_bench() {
    let dir = TempDir::new().unwrap();
    let profiles = build_matrix_profiles();
    let http_echo = spawn_http_echo_server().await;
    let (https_echo, https_cert) = spawn_https_echo_server().await;

    let mut distinct_dirs = HashSet::new();
    let mut vm_cases = Vec::new();
    let cr_bin = ManagedBinary {
        version: "136.0.7103.113-1.1".to_string(),
        binary_path: PathBuf::from("/managed/runtime/browser/Mimic Browser.app/Contents/MacOS/Chromium"),
        bundled: false,
    };

    for profile in &profiles {
        let paths = ProfilePaths::for_profile(dir.path(), &profile.id).unwrap();
        paths.ensure_dirs().unwrap();
        for p in [
            &paths.root_dir, &paths.browser_data_dir, &paths.cache_dir,
            &paths.extension_dir, &paths.firefox_dir, &paths.certs_dir,
        ] {
            assert!(distinct_dirs.insert(p.clone()), "duplicate profile dir: {}", p.display());
        }

        let ext_dir = write_chromium_bundle(&paths, &profile.fingerprint).unwrap();
        let mv3: Value = serde_json::from_str(
            &fs::read_to_string(ext_dir.join("manifest.json")).unwrap(),
        ).unwrap();
        assert_eq!(mv3["manifest_version"], 3);
        assert_eq!(mv3["content_scripts"][0]["world"], "MAIN");
        assert_eq!(mv3["chrome_url_overrides"]["newtab"], "newtab.html");
        assert_eq!(mv3["declarative_net_request"]["rule_resources"][0]["path"], "rules.json");
        assert!(ext_dir.join("rules.json").is_file());
        assert!(ext_dir.join("newtab.html").is_file());
        assert!(ext_dir.join("newtab.css").is_file());
        assert!(ext_dir.join("newtab.js").is_file());
        let fp_js_path = ext_dir.join("fingerprint.js");
        assert!(fp_js_path.is_file());

        let cr_spec = build_launch_spec(
            profile, &paths, &cr_bin, 41111, None, None,
        );
        assert_eq!(cr_spec.runtime, RuntimeKind::ManagedChromium);
        assert_eq!(cr_spec.program, cr_bin.binary_path);
        assert!(cr_spec.env.iter().any(|(k, v)| k == "TZ" && v == &profile.fingerprint.timezone));
        assert!(cr_spec.args.contains(&format!("--user-data-dir={}", paths.browser_data_dir.display())));
        assert!(cr_spec.args.contains(&"--proxy-server=http://127.0.0.1:41111".to_string()));
        assert!(cr_spec.args.contains(&"--proxy-bypass-list=127.0.0.1;localhost;[::1]".to_string()));
        assert!(cr_spec.args.contains(&"--hide-crash-restore-bubble".to_string()));
        assert!(cr_spec.args.contains(&"--disable-session-crashed-bubble".to_string()));
        assert!(!cr_spec.args.iter().any(|a| a.starts_with("--ignore-certificate-errors")));

        // Live HTTP + HTTPS header verification through ProfileProxyBridge (explicit MITM mode)
        let normalizer = Arc::new(HeaderProfile::from_fingerprint(&profile.fingerprint));
        let mut mitm_cfg = ProxyConfig::direct();
        assert!(!mitm_cfg.tls_mitm, "default ProxyConfig must disable tls_mitm");
        mitm_cfg.tls_mitm = true;
        let bridge = ProfileProxyBridge::spawn(
            mitm_cfg,
            normalizer,
            ProxyBridgeOptions { extra_root_certs: vec![https_cert.clone()] },
        ).await.unwrap();

        let (st_h, body_h) = send_plain_http_via_bridge(
            bridge.local_port(), http_echo, "/bench", &[("sec-ch-ua", "\"Old\"")],
        ).await;
        assert_eq!(st_h, StatusCode::OK);
        let ca = fetch_mitm_ca_cert(bridge.local_port(), https_echo).await;
        let (st_s, body_s) = send_https_via_bridge(
            bridge.local_port(), https_echo, build_tls_client_config(ca), "/bench-tls", &[("sec-ch-ua", "\"Old\"")],
        ).await.unwrap();
        assert_eq!(st_s, StatusCode::OK);

        for body in [&body_h, &body_s] {
            assert!(body.contains(&format!("user-agent={}", profile.fingerprint.user_agent)));
            assert!(body.contains(&format!("accept-language={}", profile.fingerprint.accept_language)));
            match profile.fingerprint.target_browser {
                TargetBrowser::Chrome | TargetBrowser::Edge => assert!(body.contains("sec-ch-ua=")),
                TargetBrowser::Safari | TargetBrowser::Firefox => assert!(!body.contains("sec-ch-ua")),
            }
        }
        bridge.shutdown().await;

        vm_cases.push(build_vm_case(&fp_js_path, &profile.fingerprint));
    }

    assert_eq!(distinct_dirs.len(), profiles.len() * 6);

    let manifest_path = dir.path().join("vm_cases.json");
    fs::write(&manifest_path, serde_json::to_string_pretty(&vm_cases).unwrap()).unwrap();
    let harness = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/bench_vm_harness.mjs");
    let output = Command::new("node").arg(&harness).arg(&manifest_path).output().unwrap();
    assert!(
        output.status.success(),
        "node bench failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
}

fn build_vm_case(script_path: &Path, fp: &FingerprintSpec) -> Value {
    let product_sub = if fp.target_browser == TargetBrowser::Firefox { "20100101" } else { "20030107" };
    let oscpu = match (fp.target_browser, fp.target_os) {
        (TargetBrowser::Firefox, TargetOs::MacOs) => Some("Intel Mac OS X 10.15"),
        (TargetBrowser::Firefox, TargetOs::Windows) => Some("Windows NT 10.0; Win64; x64"),
        (TargetBrowser::Firefox, TargetOs::Linux) => Some("Linux x86_64"),
        _ => None,
    };
    let has_ua_data = matches!(fp.target_browser, TargetBrowser::Chrome | TargetBrowser::Edge);
    let ua_plat = has_ua_data.then_some(match fp.target_os {
        TargetOs::MacOs => "macOS",
        TargetOs::Windows => "Windows",
        TargetOs::Linux => "Linux",
    });
    let expected_offset_jan = match fp.timezone.as_str() {
        "Europe/Moscow" => -180,
        "America/New_York" => 300,
        "Europe/Berlin" => -60,
        _ => 0,
    };
    let langs: Vec<&str> = fp.accept_language.split(',')
        .filter_map(|p| p.split(';').next().map(str::trim))
        .filter(|s| !s.is_empty())
        .collect();

    json!({
        "scriptPath": script_path,
        "browser": fp.target_browser.as_str(),
        "userAgent": fp.user_agent,
        "platform": fp.platform,
        "vendor": fp.vendor,
        "productSub": product_sub,
        "oscpu": oscpu,
        "deviceMemory": fp.device_memory,
        "hasUaData": has_ua_data,
        "uaDataPlatform": ua_plat,
        "hasConnection": has_ua_data,
        "locale": fp.locale,
        "languages": langs,
        "timezone": fp.timezone,
        "expectedOffsetJan": expected_offset_jan,
        "screen": {
            "width": fp.screen.width,
            "height": fp.screen.height,
            "availWidth": fp.screen.avail_width,
            "availHeight": fp.screen.avail_height,
            "colorDepth": fp.screen.color_depth,
            "pixelRatio": fp.screen.pixel_ratio_f64(),
        },
        "webglVendor": fp.webgl.vendor,
        "webglRenderer": fp.webgl.renderer,
        "webrtc": format!("{:?}", fp.webrtc),
    })
}

#[cfg(unix)]
fn write_stub_bin(dir: &Path, name: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let p = dir.join(name);
    fs::write(&p, "#!/bin/sh\nsleep 30\n").unwrap();
    let mut perms = fs::metadata(&p).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&p, perms).unwrap();
    p
}

#[cfg(windows)]
fn write_stub_bin(dir: &Path, name: &str) -> PathBuf {
    let p = dir.join(format!("{name}.bat"));
    fs::write(&p, "@echo off\r\nping -n 30 127.0.0.1 > nul\r\n").unwrap();
    p
}

#[tokio::test]
async fn launch_manager_managed_binary_lifecycle_and_no_system_fallback() {
    let dir = TempDir::new().unwrap();
    let stub = write_stub_bin(dir.path(), "stub-browser");
    let binary = ManagedBinary {
        version: "stub-1".to_string(),
        binary_path: stub.clone(),
        bundled: false,
    };
    let profile = Profile::new("Lifecycle", TargetBrowser::Chrome, TargetOs::MacOs);
    let paths = ProfilePaths::for_profile(dir.path(), &profile.id).unwrap();

    let manager = LaunchManager::new(dir.path().to_path_buf());
    let missing = manager.launch_profile(&profile, &paths, Some("about:blank")).await;
    assert!(
        matches!(missing, Err(LaunchError::RuntimeNotInstalled(_))),
        "expected RuntimeNotInstalled on clean data_root, got {missing:?}"
    );

    let session = manager
        .launch_profile_with_binary(&profile, &paths, Some("about:blank"), &binary)
        .await
        .unwrap();
    assert_eq!(session.runtime, RuntimeKind::ManagedChromium);
    assert_eq!(session.binary_path, stub);
    assert!(manager.is_running(&session.profile_id));
    assert_eq!(manager.running_profiles(), vec![profile.id.clone()]);
    assert!(manager.stop_profile(&profile.id).await.unwrap());
    assert!(!manager.is_running(&profile.id));
}
