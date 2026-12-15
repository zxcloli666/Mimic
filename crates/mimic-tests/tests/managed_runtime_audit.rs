use mimic_core::{AppDirs, Profile, ProfilePaths, TargetBrowser, TargetOs};
use mimic_launcher::{
    LaunchError, LaunchManager, ManagedBinary, RuntimeManager, RuntimePlatform, RuntimeStatus,
    build_launch_spec, prepare_profile_sandbox,
};
use mimic_store::ProfileStore;
use mimic_ui::{UiController, UiPayload};
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_rs_files(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

#[test]
fn launcher_has_zero_system_browser_references() {
    let root = workspace_root();
    let mut files = Vec::new();
    collect_rs_files(&root.join("crates/mimic-launcher/src"), &mut files);
    files.push(root.join("crates/mimic-launcher/Cargo.toml"));
    files.push(root.join("crates/mimic-core/src/paths.rs"));
    files.push(root.join("Cargo.toml"));

    let forbidden = [
        "Brave Browser.app",
        "Brave",
        "/Applications/Google Chrome.app",
        "Google Chrome.app",
        "os_chromium_candidates",
        "os_firefox_candidates",
        "discover_browsers",
        "DetectedBrowser",
        "BrowserBinary",
        "which =",
        "which::",
    ];

    for path in &files {
        let text = fs::read_to_string(path).unwrap();
        for needle in forbidden {
            assert!(
                !text.contains(needle),
                "forbidden system browser ref '{needle}' in {}",
                path.display()
            );
        }
    }
}

#[test]
fn launcher_has_zero_bad_flags_and_zero_chrome_for_testing_refs() {
    let root = workspace_root();

    let cmd_builder = fs::read_to_string(
        root.join("crates/mimic-launcher/src/command_builder.rs"),
    )
    .unwrap();
    let forbidden_flags = [
        "--ignore-certificate-errors-spki-list",
        "--ignore-certificate-errors",
        "--no-sandbox",
        "--disable-web-security",
        "--allow-running-insecure-content",
        "--disable-extensions-except",
    ];
    for flag in forbidden_flags {
        assert!(
            !cmd_builder.contains(flag),
            "forbidden Chromium flag '{flag}' in command_builder.rs"
        );
    }
    assert!(cmd_builder.contains("--load-extension="), "must preserve --load-extension=");

    let mut runtime_files = Vec::new();
    collect_rs_files(&root.join("crates/mimic-launcher/src"), &mut runtime_files);
    let forbidden_cft = [
        "Chrome for Testing",
        "chrome-for-testing",
        "googlechromelabs.github.io",
        "last-known-good-versions",
    ];
    for path in runtime_files {
        let text = fs::read_to_string(&path).unwrap();
        for needle in forbidden_cft {
            assert!(
                !text.contains(needle),
                "forbidden Chrome for Testing ref '{needle}' in {}",
                path.display()
            );
        }
    }
}

#[test]
fn cross_platform_runtime_platforms_and_isolated_resolution() {
    assert_eq!(
        RuntimePlatform::from_os_arch("macos", "aarch64"),
        Some(RuntimePlatform::MacArm64)
    );
    assert_eq!(
        RuntimePlatform::from_os_arch("macos", "x86_64"),
        Some(RuntimePlatform::MacX64)
    );
    assert_eq!(
        RuntimePlatform::from_os_arch("windows", "x86_64"),
        Some(RuntimePlatform::Win64)
    );
    assert_eq!(
        RuntimePlatform::from_os_arch("linux", "x86_64"),
        Some(RuntimePlatform::Linux64)
    );
    assert_eq!(RuntimePlatform::MacArm64.as_str(), "macos-arm64");
    assert_eq!(RuntimePlatform::MacX64.as_str(), "macos-x86_64");
    assert_eq!(RuntimePlatform::Win64.as_str(), "windows-x64");
    assert_eq!(RuntimePlatform::Linux64.as_str(), "linux-x86_64");
    assert!(RuntimePlatform::MacArm64.releases_api_url().contains("ungoogled-chromium-macos"));
    assert!(RuntimePlatform::Win64.releases_api_url().contains("ungoogled-chromium-windows"));
    assert!(RuntimePlatform::Linux64.releases_api_url().contains("ungoogled-chromium-portablelinux"));

    let dir = TempDir::new().unwrap();
    let rt = RuntimeManager::new(dir.path().to_path_buf());
    assert_eq!(rt.status(), RuntimeStatus::NotInstalled);
    assert!(rt.managed_binary().is_none());

    let browser_root = AppDirs::browser_runtime_root(dir.path());
    assert!(browser_root.starts_with(dir.path()));
    assert!(browser_root.ends_with(Path::new("runtime").join("browser")));

    #[cfg(target_os = "macos")]
    let bin_path = browser_root
        .join("136.0.7103.113-1.1")
        .join("Mimic Browser.app/Contents/MacOS/Chromium");
    #[cfg(target_os = "windows")]
    let bin_path = browser_root
        .join("136.0.7103.113-1.1")
        .join("chrome.exe");
    #[cfg(target_os = "linux")]
    let bin_path = browser_root
        .join("136.0.7103.113-1.1")
        .join("chrome");

    fs::create_dir_all(bin_path.parent().unwrap()).unwrap();
    fs::write(&bin_path, b"stub").unwrap();

    let found = rt.managed_binary().expect("managed binary must resolve inside data_root");
    assert_eq!(found.version, "136.0.7103.113-1.1");
    assert_eq!(found.binary_path, bin_path);
    assert!(!found.bundled);
    assert!(matches!(rt.status(), RuntimeStatus::Ready { .. }));
}

#[tokio::test]
async fn launch_fails_without_managed_runtime_and_ipc_covers_new_commands() {
    let dir = TempDir::new().unwrap();
    let store = ProfileStore::open(&dir.path().join("ipc.db")).unwrap();
    let launcher = LaunchManager::new(dir.path().to_path_buf());
    let ctrl = UiController::new(store, launcher, dir.path().to_path_buf());

    let profile = Profile::new("NoRuntime", TargetBrowser::Chrome, TargetOs::MacOs);
    let paths = ProfilePaths::for_profile(dir.path(), &profile.id).unwrap();
    let err = ctrl
        .launch_manager()
        .launch_profile(&profile, &paths, None)
        .await
        .unwrap_err();
    assert!(matches!(err, LaunchError::RuntimeNotInstalled(_)));

    let rt_resp = ctrl
        .handle_json(r#"{"id":"r1","type":"runtime_status"}"#)
        .await;
    assert!(rt_resp.ok);
    let Some(UiPayload::RuntimeStatus(rt_info)) = rt_resp.data else {
        panic!("expected RuntimeStatus");
    };
    assert_eq!(rt_info.state, "not_installed");

    let cat_resp = ctrl
        .handle_json(r#"{"id":"c1","type":"get_catalogs"}"#)
        .await;
    assert!(cat_resp.ok);
    let Some(UiPayload::Catalogs(cats)) = cat_resp.data else {
        panic!("expected Catalogs");
    };
    assert_eq!(cats.browsers.len(), 4);
    assert!(!cats.screen_presets.is_empty());
    assert!(!cats.timezone_presets.is_empty());
    assert!(!cats.locale_presets.is_empty());

    let parse_resp = ctrl
        .handle_json(
            r#"{"id":"p1","type":"parse_proxy","payload":{"input":"10.20.30.40:8080:usr:pa:ss","default_protocol":"Socks5"}}"#,
        )
        .await;
    assert!(parse_resp.ok);
    let Some(UiPayload::ProxyParse(parsed)) = parse_resp.data else {
        panic!("expected ProxyParse");
    };
    assert!(parsed.ok);
    let cfg = parsed.config.unwrap();
    assert_eq!(cfg.host, "10.20.30.40");
    assert_eq!(cfg.port, 8080);
    assert_eq!(cfg.username.as_deref(), Some("usr"));
    assert_eq!(cfg.password.as_deref(), Some("pa:ss"));

    let bulk_resp = ctrl
        .handle_json(
            r#"{"id":"b1","type":"import_proxies","payload":{"text":"socks5://u:p@1.2.3.4:1080\n# comment\n5.6.7.8:3128:a:b\nbad_line_secret:0:x:TOPSECRET","default_protocol":"Http"}}"#,
        )
        .await;
    assert!(bulk_resp.ok);
    let Some(UiPayload::ImportProxies(imp)) = bulk_resp.data else {
        panic!("expected ImportProxies");
    };
    assert_eq!(imp.imported.len(), 2);
    assert_eq!(imp.errors.len(), 1);
    assert_eq!(imp.skipped_empty, 1);
    assert!(!imp.errors[0].input.contains("TOPSECRET"));

    let quick_resp = ctrl
        .handle_json(r#"{"id":"q1","type":"quick_create_profile"}"#)
        .await;
    assert!(quick_resp.ok);
    let Some(UiPayload::Profile(quick_prof)) = quick_resp.data else {
        panic!("expected Profile");
    };
    assert!(!quick_prof.name.is_empty());
}

#[test]
fn sandbox_isolation_audit_confines_env_flags_downloads_and_cwd() {
    let dir = TempDir::new().unwrap();
    let profile = Profile::new("SandboxAudit", TargetBrowser::Chrome, TargetOs::MacOs);
    let paths = ProfilePaths::for_profile(dir.path(), &profile.id).unwrap();
    paths.ensure_dirs().unwrap();
    prepare_profile_sandbox(&paths, &profile.name).unwrap();

    let binary = ManagedBinary {
        version: "159.0.8154.58-1.1".to_string(),
        binary_path: dir.path().join("runtime/browser/159/chrome"),
        bundled: false,
    };
    let spec = build_launch_spec(&profile, &paths, &binary, 47777, None, None);

    assert_eq!(spec.working_dir, paths.sandbox_home);
    assert!(spec.working_dir.starts_with(&paths.sandbox_root));
    assert!(spec.args.contains(&format!("--crash-dumps-dir={}", paths.sandbox_crashpad.display())));
    assert!(spec.args.contains(&"--disable-background-mode".to_string()));
    assert!(spec.args.contains(&"--disable-breakpad".to_string()));
    assert!(spec.args.contains(&"--disable-component-update".to_string()));
    #[cfg(target_os = "macos")]
    assert!(spec.args.contains(&"--disable-metal-shader-cache".to_string()));

    let env: std::collections::HashMap<&str, &str> =
        spec.env.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    #[cfg(unix)]
    for key in [
        "HOME",
        "TMPDIR",
        "TEMP",
        "TMP",
        "XDG_CONFIG_HOME",
        "XDG_CACHE_HOME",
        "XDG_DATA_HOME",
        "XDG_STATE_HOME",
        "XDG_DOWNLOAD_DIR",
    ] {
        let p = Path::new(env.get(key).unwrap_or_else(|| panic!("missing {key}")));
        assert!(p.starts_with(&paths.sandbox_root), "{key} outside sandbox: {}", p.display());
    }

    let prefs: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(paths.browser_data_dir.join("Default/Preferences")).unwrap(),
    )
    .unwrap();
    let dl = paths.sandbox_downloads.display().to_string();
    assert_eq!(prefs["download"]["default_directory"], dl);
    assert_eq!(prefs["savefile"]["default_directory"], dl);
    assert_eq!(prefs["background_mode"]["enabled"], false);
}
