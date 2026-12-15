use crate::{
    LaunchError, LaunchManager, LaunchOptions, ManagedBinary, RuntimeKind, SessionInfo,
    build_launch_spec, build_launch_spec_with_cdp,
};
use mimic_core::{
    EnginePreference, FingerprintSpec, Profile, ProfileId, ProfilePaths, ProxyConfig,
    TargetBrowser, TargetOs,
};
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

fn make_profile(id: &str) -> Profile {
    Profile {
        id: ProfileId::from(id),
        name: format!("CDP {id}"),
        folder: None,
        tags: Vec::new(),
        notes: String::new(),
        engine: EnginePreference::Auto,
        proxy: ProxyConfig::direct(),
        fingerprint: FingerprintSpec::preset(TargetBrowser::Chrome, TargetOs::MacOs, 42),
        created_at: 1_700_000_000,
        updated_at: 1_700_000_000,
        last_launched_at: None,
    }
}

fn stub_binary(path: PathBuf) -> ManagedBinary {
    ManagedBinary {
        version: "159.0.8154.58-1.1".to_string(),
        binary_path: path,
        bundled: false,
    }
}

#[test]
fn session_info_serde_is_backwards_compatible() {
    let base = SessionInfo {
        profile_id: ProfileId::from("p-serde"),
        pid: 1234,
        owner_pid: 0,
        proxy_port: 41000,
        cdp_port: None,
        runtime: RuntimeKind::ManagedChromium,
        binary_path: PathBuf::from("/opt/mimic/chrome"),
        started_at: 1_700_000_000,
        attached: false,
    };

    let json_without_cdp: Value = serde_json::to_value(&base).unwrap();
    assert!(json_without_cdp.get("cdp_port").is_none());

    let legacy_json = serde_json::json!({
        "profile_id": "p-serde",
        "pid": 1234,
        "proxy_port": 41000,
        "runtime": "ManagedChromium",
        "binary_path": "/opt/mimic/chrome",
        "started_at": 1_700_000_000
    });
    let legacy_decoded: SessionInfo = serde_json::from_value(legacy_json).unwrap();
    assert_eq!(legacy_decoded, base);
    assert_eq!(legacy_decoded.cdp_port, None);
    assert_eq!(legacy_decoded.owner_pid, 0);
    assert!(!legacy_decoded.attached);

    let mut with_cdp = base.clone();
    with_cdp.cdp_port = Some(42123);
    let json_with_cdp: Value = serde_json::to_value(&with_cdp).unwrap();
    assert_eq!(json_with_cdp["cdp_port"], 42123);

    let decoded: SessionInfo = serde_json::from_value(json_with_cdp).unwrap();
    assert_eq!(decoded, with_cdp);
    assert_eq!(decoded.cdp_port, Some(42123));
}

#[test]
fn launch_spec_with_cdp_adds_loopback_flags_and_preserves_sandbox() {
    let dir = TempDir::new().unwrap();
    let profile = make_profile("cdp-spec");
    let paths = ProfilePaths::for_profile(dir.path(), &profile.id).unwrap();
    let binary = stub_binary(dir.path().join("runtime/browser/159/chrome"));

    let plain = build_launch_spec(
        &profile,
        &paths,
        &binary,
        45100,
        None,
        Some("https://example.org"),
    );
    assert!(!plain.args.iter().any(|a| a.starts_with("--remote-debugging-")));

    let cdp = build_launch_spec_with_cdp(
        &profile,
        &paths,
        &binary,
        45100,
        None,
        Some("https://example.org"),
        Some(46222),
    );
    assert_eq!(cdp.program, plain.program);
    assert_eq!(cdp.env, plain.env);
    assert_eq!(cdp.working_dir, plain.working_dir);
    assert!(cdp.args.contains(&"--remote-debugging-port=46222".to_string()));
    assert!(cdp.args.contains(&"--remote-debugging-address=127.0.0.1".to_string()));
    assert!(!cdp.args.iter().any(|a| a.contains("enable-automation")));
    assert!(!cdp.args.iter().any(|a| a.contains("ignore-certificate-errors")));
    assert_eq!(cdp.args.last().map(String::as_str), Some("https://example.org"));

    #[cfg(target_os = "macos")]
    {
        let env: HashMap<&str, &str> = cdp.env.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        assert_eq!(Path::new(env["HOME"]), paths.sandbox_home.as_path());
        assert_eq!(Path::new(env["CFFIXED_USER_HOME"]), paths.sandbox_home.as_path());
        assert_eq!(Path::new(env["TMPDIR"]), paths.sandbox_tmp.as_path());
        assert_eq!(Path::new(env["MAC_CHROMIUM_TMPDIR"]), paths.sandbox_tmp.as_path());
        assert!(cdp.args.contains(&"--disable-metal-shader-cache".to_string()));
    }
}

#[tokio::test]
async fn launch_profile_with_options_requires_installed_runtime() {
    if std::env::var_os("MIMIC_MANAGED_BROWSER_BIN").is_some() {
        return;
    }
    let dir = TempDir::new().unwrap();
    let profile = make_profile("cdp-missing");
    let paths = ProfilePaths::for_profile(dir.path(), &profile.id).unwrap();
    let manager = LaunchManager::new(dir.path().to_path_buf());

    let err = manager
        .launch_profile_with_options(&profile, &paths, None, LaunchOptions::default())
        .await
        .unwrap_err();
    assert!(matches!(err, LaunchError::RuntimeNotInstalled(_)));
}

#[cfg(unix)]
#[tokio::test]
async fn launch_manager_enables_cdp_only_when_requested_and_keeps_sandbox() {
    use std::os::unix::fs::PermissionsExt;

    let dir = TempDir::new().unwrap();
    let report = dir.path().join("cdp_launch_report.txt");
    let stub = dir.path().join("stub-cdp-browser");
    let script = format!(
        "#!/bin/sh\n{{\n  printf 'PWD=%s\\n' \"$(pwd)\"\n  printf 'HOME=%s\\n' \"$HOME\"\n  printf 'TMPDIR=%s\\n' \"$TMPDIR\"\n  printf 'XDG_DOWNLOAD_DIR=%s\\n' \"$XDG_DOWNLOAD_DIR\"\n  for arg in \"$@\"; do printf 'ARG=%s\\n' \"$arg\"; done\n}} > \"{}\"\nexec sleep 30\n",
        report.display()
    );
    fs::write(&stub, script).unwrap();
    let mut perms = fs::metadata(&stub).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&stub, perms).unwrap();

    let binary = stub_binary(stub);
    let manager = LaunchManager::new(dir.path().to_path_buf());

    let p_plain = make_profile("cdp-off");
    let paths_plain = ProfilePaths::for_profile(dir.path(), &p_plain.id).unwrap();
    let s_plain = manager
        .launch_profile_with_binary_options(
            &p_plain,
            &paths_plain,
            None,
            &binary,
            LaunchOptions {
                enable_cdp: false,
                vault_bridge: None,
            },
        )
        .await
        .unwrap();
    assert_eq!(s_plain.cdp_port, None);
    assert_eq!(manager.session_info(&p_plain.id).unwrap().cdp_port, None);
    assert!(manager.stop_profile(&p_plain.id).await.unwrap());

    let _ = fs::remove_file(&report);
    let p_cdp = make_profile("cdp-on");
    let paths_cdp = ProfilePaths::for_profile(dir.path(), &p_cdp.id).unwrap();
    let s_cdp = manager
        .launch_profile_with_binary(&p_cdp, &paths_cdp, Some("about:blank"), &binary)
        .await
        .unwrap();

    let cdp_port = s_cdp.cdp_port.expect("cdp_port should be assigned");
    assert!(cdp_port > 0);
    assert_ne!(cdp_port, s_cdp.proxy_port);
    assert_eq!(manager.session_info(&p_cdp.id).unwrap().cdp_port, Some(cdp_port));

    for _ in 0..40 {
        if fs::metadata(&report).map(|m| m.len() > 0).unwrap_or(false) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }

    let content = fs::read_to_string(&report).expect("stub report written");
    let mut args = Vec::new();
    let mut env = HashMap::new();
    for line in content.lines() {
        if let Some(arg) = line.strip_prefix("ARG=") {
            args.push(arg.to_string());
        } else if let Some((k, v)) = line.split_once('=') {
            env.insert(k.to_string(), v.to_string());
        }
    }

    assert!(args.contains(&format!("--remote-debugging-port={cdp_port}")));
    assert!(args.contains(&"--remote-debugging-address=127.0.0.1".to_string()));
    assert!(!args.iter().any(|a| a.contains("enable-automation")));
    assert_eq!(args.last().map(String::as_str), Some("about:blank"));
    assert_eq!(
        fs::canonicalize(&env["PWD"]).unwrap(),
        fs::canonicalize(&paths_cdp.sandbox_home).unwrap()
    );
    assert_eq!(Path::new(&env["HOME"]), paths_cdp.sandbox_home.as_path());
    assert_eq!(Path::new(&env["TMPDIR"]), paths_cdp.sandbox_tmp.as_path());
    assert_eq!(
        Path::new(&env["XDG_DOWNLOAD_DIR"]),
        paths_cdp.sandbox_downloads.as_path()
    );

    let prefs: Value = serde_json::from_str(
        &fs::read_to_string(paths_cdp.browser_data_dir.join("Default/Preferences")).unwrap(),
    )
    .unwrap();
    assert_eq!(
        prefs["download"]["default_directory"],
        paths_cdp.sandbox_downloads.display().to_string()
    );

    assert!(manager.stop_profile(&p_cdp.id).await.unwrap());
}
