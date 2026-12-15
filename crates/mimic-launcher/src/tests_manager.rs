use crate::{
    LaunchError, LaunchManager, ManagedBinary, RuntimeKind, build_launch_spec, effective_tls_mitm,
    prepare_profile_dir,
};
use mimic_core::{
    EnginePreference, FingerprintSpec, Profile, ProfileId, ProfilePaths, ProxyConfig,
    TargetBrowser, TargetOs, WebRtcMode,
};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::TempDir;
use tokio::net::TcpStream;

fn make_profile(id: &str, browser: TargetBrowser, os: TargetOs) -> Profile {
    Profile {
        id: ProfileId::from(id),
        name: format!("Profile {id}"),
        folder: None,
        tags: Vec::new(),
        notes: String::new(),
        engine: EnginePreference::Auto,
        proxy: ProxyConfig::direct(),
        fingerprint: FingerprintSpec::preset(browser, os, 99),
        created_at: 1_700_000_000,
        updated_at: 1_700_000_000,
        last_launched_at: None,
    }
}

fn stub_managed_binary(path: PathBuf) -> ManagedBinary {
    ManagedBinary {
        version: "159.0.8154.58-1.1".to_string(),
        binary_path: path,
        bundled: false,
    }
}

#[cfg(unix)]
fn create_stub_executable(dir: &Path, name: &str, script_body: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let path = dir.join(name);
    fs::write(&path, format!("#!/bin/sh\n{script_body}\n")).unwrap();
    let mut perms = fs::metadata(&path).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&path, perms).unwrap();
    path
}

#[cfg(windows)]
fn create_stub_executable(dir: &Path, name: &str, script_body: &str) -> PathBuf {
    let path = dir.join(format!("{name}.bat"));
    let win_body = if script_body.contains("sleep") {
        "ping -n 30 127.0.0.1 > nul"
    } else {
        "exit /b 0"
    };
    fs::write(&path, format!("@echo off\r\n{win_body}\r\n")).unwrap();
    path
}

#[test]
fn builds_clean_isolated_launch_specs_with_zero_bad_flags() {
    let dir = TempDir::new().unwrap();
    let paths = ProfilePaths::for_profile(dir.path(), &ProfileId::from("p1")).unwrap();
    let binary = stub_managed_binary(dir.path().join("runtime/browser/159/chrome"));

    for (browser, os) in [
        (TargetBrowser::Chrome, TargetOs::Windows),
        (TargetBrowser::Edge, TargetOs::Windows),
        (TargetBrowser::Safari, TargetOs::MacOs),
        (TargetBrowser::Firefox, TargetOs::Linux),
    ] {
        let mut profile = make_profile("p1", browser, os);
        profile.proxy.tls_mitm = true;
        profile.fingerprint.webrtc = WebRtcMode::ProxyOnly;
        assert!(!effective_tls_mitm(&profile));

        let spec = build_launch_spec(&profile, &paths, &binary, 45123, Some("ignored="), Some("https://example.org"));
        assert_eq!(spec.program, binary.binary_path);
        assert_eq!(spec.runtime, RuntimeKind::ManagedChromium);
        assert!(spec.args.contains(&format!("--user-data-dir={}", paths.browser_data_dir.display())));
        assert!(spec.args.contains(&format!("--disk-cache-dir={}", paths.cache_dir.display())));
        assert!(spec.args.contains(&"--proxy-server=http://127.0.0.1:45123".to_string()));
        assert!(spec.args.contains(&format!("--load-extension={}", paths.extension_dir.display())));
        assert!(spec.args.contains(&format!("--disable-extensions-except={}", paths.extension_dir.display())));
        assert!(!spec.args.iter().any(|a| a.contains("ignore-certificate-errors")));
        assert!(!spec.args.iter().any(|a| a.contains("enable-automation")));
        assert!(spec.args.contains(&"--force-webrtc-ip-handling-policy=disable_non_proxied_udp".to_string()));
        assert!(spec.args.contains(&format!("--lang={}", profile.fingerprint.locale)));
        assert!(spec.args.contains(&format!("--window-size={},{}", profile.fingerprint.screen.width, profile.fingerprint.screen.height)));
        assert!(spec.args.contains(&"--no-first-run".to_string()));
        assert!(spec.args.contains(&"--no-default-browser-check".to_string()));
        assert!(spec.args.contains(&"--hide-crash-restore-bubble".to_string()));
        assert!(spec.args.contains(&"--disable-session-crashed-bubble".to_string()));
        assert!(spec.args.contains(&format!("--crash-dumps-dir={}", paths.sandbox_crashpad.display())));
        assert!(spec.args.contains(&"--disable-background-mode".to_string()));
        assert!(spec.args.contains(&"--password-store=basic".to_string()));
        assert_eq!(spec.args.last().unwrap(), "https://example.org");
        assert_eq!(spec.working_dir, paths.sandbox_home);
        assert!(spec.env.contains(&("TZ".to_string(), profile.fingerprint.timezone)));
    }

    let mut pub_only = make_profile("p2", TargetBrowser::Edge, TargetOs::Windows);
    pub_only.fingerprint.webrtc = WebRtcMode::PublicOnly;
    let spec = build_launch_spec(&pub_only, &paths, &binary, 45124, None, None);
    assert!(spec.args.contains(&"--force-webrtc-ip-handling-policy=default_public_interface_only".to_string()));
}

#[test]
fn prepare_profile_dir_patches_preferences_and_cleans_stale_singletons() {
    let dir = TempDir::new().unwrap();
    let user_data = dir.path().join("browser_data");
    let default_dir = user_data.join("Default");
    fs::create_dir_all(&default_dir).unwrap();

    fs::write(
        default_dir.join("Preferences"),
        r#"{"profile":{"exit_type":"Crashed","exited_cleanly":false},"custom":{"keep":42}}"#,
    )
    .unwrap();

    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("host-99999999", user_data.join("SingletonLock")).unwrap();
        fs::write(user_data.join("SingletonSocket"), b"").unwrap();
        fs::write(user_data.join("SingletonCookie"), b"").unwrap();
    }

    prepare_profile_dir(&user_data, "Work Account").unwrap();

    let raw = fs::read_to_string(default_dir.join("Preferences")).unwrap();
    let prefs: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(prefs["profile"]["exit_type"], "Normal");
    assert_eq!(prefs["profile"]["exited_cleanly"], true);
    assert_eq!(prefs["profile"]["name"], "Work Account");
    assert_eq!(prefs["profile"]["password_manager_enabled"], false);
    assert_eq!(prefs["browser"]["has_seen_welcome_page"], true);
    assert_eq!(prefs["browser"]["check_default_browser"], false);
    assert_eq!(prefs["translate"]["enabled"], false);
    assert_eq!(prefs["credentials_enable_service"], false);
    assert_eq!(prefs["custom"]["keep"], 42);

    #[cfg(unix)]
    {
        assert!(user_data.join("SingletonLock").symlink_metadata().is_err());
        assert!(user_data.join("SingletonSocket").symlink_metadata().is_err());
        assert!(user_data.join("SingletonCookie").symlink_metadata().is_err());

        let live_target = format!("host-{}", std::process::id());
        std::os::unix::fs::symlink(&live_target, user_data.join("SingletonLock")).unwrap();
        prepare_profile_dir(&user_data, "Work Account").unwrap();
        assert!(user_data.join("SingletonLock").symlink_metadata().is_ok());
    }
}

#[tokio::test]
async fn launch_profile_returns_runtime_not_installed_when_missing() {
    if std::env::var_os("MIMIC_MANAGED_BROWSER_BIN").is_some() {
        return;
    }
    let dir = TempDir::new().unwrap();
    let profile = make_profile("prof-missing", TargetBrowser::Chrome, TargetOs::MacOs);
    let paths = ProfilePaths::for_profile(dir.path(), &profile.id).unwrap();
    let manager = LaunchManager::new(dir.path().to_path_buf());

    let err = manager
        .launch_profile(&profile, &paths, None)
        .await
        .unwrap_err();
    assert!(matches!(err, LaunchError::RuntimeNotInstalled(_)));
}

#[tokio::test]
async fn launch_manager_manages_session_and_proxy_lifecycle() {
    let dir = TempDir::new().unwrap();
    let stub = create_stub_executable(dir.path(), "stub-managed-browser", "exec sleep 30");
    let binary = stub_managed_binary(stub.clone());

    let profile = make_profile("prof-chrome", TargetBrowser::Chrome, TargetOs::MacOs);
    let paths = ProfilePaths::for_profile(dir.path(), &profile.id).unwrap();
    let manager = LaunchManager::new(dir.path().to_path_buf());

    let session = manager
        .launch_profile_with_binary(&profile, &paths, Some("about:blank"), &binary)
        .await
        .unwrap();

    assert_eq!(session.profile_id, profile.id);
    assert!(session.pid > 0);
    assert!(session.proxy_port > 0);
    assert_eq!(session.runtime, RuntimeKind::ManagedChromium);
    assert_eq!(session.binary_path, stub);
    assert!(manager.is_running(&profile.id));
    assert_eq!(manager.running_profiles(), vec![profile.id.clone()]);
    assert!(paths.extension_dir.join("manifest.json").is_file());
    assert!(paths.extension_dir.join("fingerprint.js").is_file());
    assert!(
        paths
            .browser_data_dir
            .join("Default/Preferences")
            .is_file()
    );

    let conn = TcpStream::connect(("127.0.0.1", session.proxy_port)).await;
    assert!(conn.is_ok(), "proxy bridge should listen on assigned port");
    drop(conn);

    let dup_err = manager
        .launch_profile_with_binary(&profile, &paths, None, &binary)
        .await
        .unwrap_err();
    assert!(matches!(dup_err, LaunchError::ProfileAlreadyRunning(_)));

    assert!(manager.stop_profile(&profile.id).await.unwrap());
    assert!(!manager.is_running(&profile.id));
    assert!(manager.running_profiles().is_empty());
    assert!(!manager.stop_profile(&profile.id).await.unwrap());
}

#[cfg(unix)]
#[tokio::test]
async fn stop_profile_delivers_sigterm_before_sigkill() {
    let dir = TempDir::new().unwrap();
    let ready = dir.path().join("ready.txt");
    let marker = dir.path().join("term_marker.txt");
    let script = format!(
        "trap 'printf graceful > \"{}\"; exit 0' TERM\nprintf ok > \"{}\"\nsleep 30 &\nwait $!",
        marker.display(),
        ready.display()
    );
    let stub = create_stub_executable(dir.path(), "stub-graceful", &script);
    let binary = stub_managed_binary(stub);

    let profile = make_profile("prof-term", TargetBrowser::Chrome, TargetOs::MacOs);
    let paths = ProfilePaths::for_profile(dir.path(), &profile.id).unwrap();
    let manager = LaunchManager::new(dir.path().to_path_buf());

    manager
        .launch_profile_with_binary(&profile, &paths, None, &binary)
        .await
        .unwrap();
    for _ in 0..40 {
        if ready.is_file() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    assert!(ready.is_file(), "stub process did not initialize trap in time");
    assert!(manager.stop_profile(&profile.id).await.unwrap());
    assert_eq!(fs::read_to_string(&marker).unwrap_or_default(), "graceful");
}

#[tokio::test]
async fn launch_manager_reaps_exited_child_processes_and_stops_all() {
    let dir = TempDir::new().unwrap();
    let quick = stub_managed_binary(create_stub_executable(dir.path(), "stub-quick", "exit 0"));
    let slow = stub_managed_binary(create_stub_executable(dir.path(), "stub-slow", "exec sleep 30"));

    let p_exit = make_profile("prof-exit", TargetBrowser::Chrome, TargetOs::MacOs);
    let p_ff = make_profile("prof-ff", TargetBrowser::Firefox, TargetOs::Linux);
    let p_saf = make_profile("prof-saf", TargetBrowser::Safari, TargetOs::MacOs);

    let manager = LaunchManager::new(dir.path().to_path_buf());
    let paths_exit = ProfilePaths::for_profile(dir.path(), &p_exit.id).unwrap();
    manager
        .launch_profile_with_binary(&p_exit, &paths_exit, None, &quick)
        .await
        .unwrap();

    let mut reaped = false;
    for _ in 0..40 {
        if !manager.is_running(&p_exit.id) {
            reaped = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    assert!(reaped, "exited child process should be reaped automatically");

    let paths_ff = ProfilePaths::for_profile(dir.path(), &p_ff.id).unwrap();
    let paths_saf = ProfilePaths::for_profile(dir.path(), &p_saf.id).unwrap();
    manager
        .launch_profile_with_binary(&p_ff, &paths_ff, None, &slow)
        .await
        .unwrap();
    manager
        .launch_profile_with_binary(&p_saf, &paths_saf, None, &slow)
        .await
        .unwrap();

    assert_eq!(manager.running_profiles().len(), 2);
    manager.stop_all();
    assert!(manager.running_profiles().is_empty());
}
