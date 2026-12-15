use crate::{
    LaunchManager, LaunchOptions, ManagedBinary, RuntimeKind, SessionRecord, SessionRegistry,
    VaultBridgeEndpoint, is_pid_alive,
};
use mimic_core::{
    AppDirs, EnginePreference, FingerprintSpec, Profile, ProfileId, ProfilePaths, ProxyConfig,
    TargetBrowser, TargetOs,
};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

fn make_profile(id: &str) -> Profile {
    Profile {
        id: ProfileId::from(id),
        name: format!("Shared {id}"),
        folder: None,
        tags: Vec::new(),
        notes: String::new(),
        engine: EnginePreference::Auto,
        proxy: ProxyConfig::direct(),
        fingerprint: FingerprintSpec::preset(TargetBrowser::Chrome, TargetOs::MacOs, 77),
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

#[test]
fn app_dirs_provides_sessions_and_vault_paths() {
    let root = Path::new("/tmp/mimic-data");
    let pid = ProfileId::from("p-alpha");
    assert_eq!(AppDirs::sessions_dir(root), root.join("sessions"));
    assert_eq!(
        AppDirs::session_file(root, &pid),
        root.join("sessions/p-alpha.json")
    );
    assert_eq!(AppDirs::vault_dir(root), root.join("vault"));
    assert_eq!(
        AppDirs::default_vault_path(root),
        root.join("vault/mimic.kdbx")
    );
}

#[test]
fn session_registry_persists_live_records_and_prunes_stale_pids() {
    let dir = TempDir::new().unwrap();
    let registry = SessionRegistry::new(dir.path().to_path_buf());

    let live_id = ProfileId::from("live-prof");
    let live_record = SessionRecord {
        profile_id: live_id.clone(),
        pid: std::process::id(),
        owner_pid: std::process::id(),
        proxy_port: 41001,
        cdp_port: Some(42001),
        runtime: RuntimeKind::ManagedChromium,
        binary_path: PathBuf::from("/opt/mimic/chrome"),
        started_at: 1_700_000_001,
    };
    registry.write(&live_record).unwrap();

    let dead_id = ProfileId::from("dead-prof");
    let dead_record = SessionRecord {
        profile_id: dead_id.clone(),
        pid: 999_999_999,
        owner_pid: 999_999_998,
        proxy_port: 41002,
        cdp_port: Some(42002),
        runtime: RuntimeKind::ManagedChromium,
        binary_path: PathBuf::from("/opt/mimic/chrome"),
        started_at: 1_700_000_002,
    };
    registry.write(&dead_record).unwrap();

    let corrupt_path = AppDirs::sessions_dir(dir.path()).join("corrupt.json");
    fs::write(&corrupt_path, b"{invalid-json").unwrap();

    assert!(is_pid_alive(std::process::id()));
    assert!(!is_pid_alive(999_999_999));

    assert_eq!(registry.get_live(&live_id), Some(live_record.clone()));
    assert_eq!(registry.get_live(&dead_id), None);
    assert!(!AppDirs::session_file(dir.path(), &dead_id).exists());

    let listed = registry.list_live();
    assert_eq!(listed, vec![live_record]);
    assert!(!corrupt_path.exists());
}

#[cfg(unix)]
#[tokio::test]
async fn attach_or_launch_attaches_to_external_session_and_stop_all_preserves_it() {
    let dir = TempDir::new().unwrap();
    let stub = create_stub_executable(dir.path(), "stub-shared", "exec sleep 30");
    let binary = stub_binary(stub);

    let profile = make_profile("shared-attach");
    let paths = ProfilePaths::for_profile(dir.path(), &profile.id).unwrap();

    let manager_a = LaunchManager::new(dir.path().to_path_buf());
    let launched = manager_a
        .launch_profile_with_binary(&profile, &paths, None, &binary)
        .await
        .unwrap();
    assert!(!launched.attached);
    assert_eq!(launched.owner_pid, std::process::id());
    assert!(launched.cdp_port.is_some());
    assert!(AppDirs::session_file(dir.path(), &profile.id).is_file());

    let manager_b = LaunchManager::new(dir.path().to_path_buf());
    assert!(manager_b.is_running(&profile.id));
    assert_eq!(manager_b.running_profiles(), vec![profile.id.clone()]);
    let seen = manager_b.session_info(&profile.id).expect("visible via registry");
    assert_eq!(seen.pid, launched.pid);
    assert_eq!(seen.cdp_port, launched.cdp_port);

    let attached = manager_b
        .attach_or_launch_profile(&profile, &paths, None, LaunchOptions::default())
        .await
        .unwrap();
    assert!(attached.attached);
    assert_eq!(attached.pid, launched.pid);
    assert_eq!(attached.cdp_port, launched.cdp_port);
    assert_eq!(attached.proxy_port, launched.proxy_port);

    manager_b.stop_all_async().await;
    drop(manager_b);

    assert!(is_pid_alive(launched.pid));
    assert!(manager_a.is_running(&profile.id));
    assert!(AppDirs::session_file(dir.path(), &profile.id).is_file());

    assert!(manager_a.stop_profile(&profile.id).await.unwrap());
    assert!(!manager_a.is_running(&profile.id));
    assert!(!AppDirs::session_file(dir.path(), &profile.id).exists());
}

#[cfg(unix)]
#[tokio::test]
async fn stop_profile_stops_externally_registered_process_and_marks_clean_exit() {
    use std::process::{Command, Stdio};

    let dir = TempDir::new().unwrap();
    let profile = make_profile("ext-stop");
    let paths = ProfilePaths::for_profile(dir.path(), &profile.id).unwrap();
    paths.ensure_dirs().unwrap();
    let default_dir = paths.browser_data_dir.join("Default");
    fs::create_dir_all(&default_dir).unwrap();
    fs::write(
        default_dir.join("Preferences"),
        r#"{"profile":{"exit_type":"Crashed","exited_cleanly":false}}"#,
    )
    .unwrap();

    let mut external_child = Command::new("/bin/sh")
        .args(["-c", "trap 'exit 0' TERM; sleep 30 & wait $!"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let ext_pid = external_child.id();

    let registry = SessionRegistry::new(dir.path().to_path_buf());
    registry
        .write(&SessionRecord {
            profile_id: profile.id.clone(),
            pid: ext_pid,
            owner_pid: 99_999,
            proxy_port: 43001,
            cdp_port: Some(44001),
            runtime: RuntimeKind::ManagedChromium,
            binary_path: PathBuf::from("/opt/mimic/chrome"),
            started_at: 1_700_000_010,
        })
        .unwrap();

    let manager = LaunchManager::new(dir.path().to_path_buf());
    assert!(manager.is_running(&profile.id));

    let stop_handle = tokio::spawn(async move { manager.stop_profile(&profile.id).await });
    let status = tokio::task::spawn_blocking(move || external_child.wait())
        .await
        .unwrap()
        .unwrap();
    assert!(status.success() || !is_pid_alive(ext_pid));
    assert!(stop_handle.await.unwrap().unwrap());
    assert!(!AppDirs::session_file(dir.path(), &ProfileId::from("ext-stop")).exists());

    let prefs: Value =
        serde_json::from_str(&fs::read_to_string(default_dir.join("Preferences")).unwrap())
            .unwrap();
    assert_eq!(prefs["profile"]["exited_cleanly"], true);
    assert_eq!(prefs["profile"]["exit_type"], "Normal");
    assert_eq!(prefs["profile"]["password_manager_enabled"], false);
    assert_eq!(prefs["credentials_enable_service"], false);
}

#[cfg(unix)]
#[tokio::test]
async fn launch_options_wires_vault_bridge_and_cleans_stale_launch_lock() {
    let dir = TempDir::new().unwrap();
    let stub = create_stub_executable(dir.path(), "stub-vault", "exec sleep 30");
    let binary = stub_binary(stub);

    let profile = make_profile("vault-ext");
    let paths = ProfilePaths::for_profile(dir.path(), &profile.id).unwrap();
    fs::create_dir_all(&paths.root_dir).unwrap();
    let lock_path = paths.root_dir.join(".launch.lock");
    fs::write(&lock_path, "99999999").unwrap();

    let manager = LaunchManager::new(dir.path().to_path_buf());
    let options = LaunchOptions {
        enable_cdp: true,
        vault_bridge: Some(VaultBridgeEndpoint {
            base_url: "http://127.0.0.1:41234".to_string(),
            token: "secret-token-hex".to_string(),
        }),
    };
    let session = manager
        .launch_profile_with_binary_options(&profile, &paths, None, &binary, options)
        .await
        .unwrap();
    assert!(session.cdp_port.is_some());
    assert!(!lock_path.exists());
    assert!(paths.extension_dir.join("vault_autofill.js").is_file());

    let manifest: Value = serde_json::from_str(
        &fs::read_to_string(paths.extension_dir.join("manifest.json")).unwrap(),
    )
    .unwrap();
    let sw_file = manifest["background"]["service_worker"].as_str().unwrap();
    assert!(sw_file.starts_with("vault_bg_") && sw_file.ends_with(".js"));
    assert!(paths.extension_dir.join(sw_file).is_file());

    assert!(manager.stop_profile(&profile.id).await.unwrap());
}
