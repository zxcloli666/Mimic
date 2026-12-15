use crate::{RuntimeManager, RuntimePlatform, RuntimeStatus, resolve_app_bundle_binary};
use std::fs;
use std::io::{Cursor, Write};
use std::sync::Arc;
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use zip::CompressionMethod;
use zip::write::SimpleFileOptions;

fn mock_asset_name(platform: RuntimePlatform, version: &str) -> String {
    match platform {
        RuntimePlatform::MacArm64 => format!("ungoogled-chromium_{version}_arm64-macos.zip"),
        RuntimePlatform::MacX64 => format!("ungoogled-chromium_{version}_x86_64-macos.zip"),
        RuntimePlatform::Win64 => format!("ungoogled-chromium_{version}_windows_x64.zip"),
        RuntimePlatform::Linux64 => format!("ungoogled-chromium-{version}-x86_64_linux.zip"),
    }
}

fn build_mock_release_zip(platform: RuntimePlatform, version: &str) -> Vec<u8> {
    let mut buf = Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buf);
        let exec_opts = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .unix_permissions(0o755);

        match platform {
            RuntimePlatform::MacArm64 | RuntimePlatform::MacX64 => {
                let plist = "<plist><dict><key>CFBundleExecutable</key><string>Chromium</string></dict></plist>";
                writer.start_file("Mimic Browser.app/Contents/Info.plist", exec_opts).unwrap();
                writer.write_all(plist.as_bytes()).unwrap();
                writer.start_file("Mimic Browser.app/Contents/MacOS/Chromium", exec_opts).unwrap();
                writer.write_all(b"#!/bin/sh\nexit 0\n").unwrap();
                writer.start_file("Mimic Browser.app/Contents/Frameworks/Versions/159/lib.txt", exec_opts).unwrap();
                writer.write_all(b"ok").unwrap();
                writer.add_symlink("Mimic Browser.app/Contents/Frameworks/Versions/Current", "159", exec_opts).unwrap();
            }
            RuntimePlatform::Win64 => {
                let entry = format!("ungoogled-chromium_{version}_windows_x64/chrome.exe");
                writer.start_file(entry, exec_opts).unwrap();
                writer.write_all(b"MZ").unwrap();
            }
            RuntimePlatform::Linux64 => {
                let entry = format!("ungoogled-chromium-{version}-x86_64_linux/chrome");
                writer.start_file(entry, exec_opts).unwrap();
                writer.write_all(b"#!/bin/sh\nexit 0\n").unwrap();
            }
        }
        writer.finish().unwrap();
    }
    buf.into_inner()
}

async fn spawn_mock_github_release_server(version: &str, platform: RuntimePlatform) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let asset_name = mock_asset_name(platform, version);
    let zip_bytes = Arc::new(build_mock_release_zip(platform, version));
    let metadata_body = Arc::new(
        serde_json::json!({
            "tag_name": version,
            "assets": [
                {
                    "name": asset_name,
                    "browser_download_url": format!("http://{addr}/asset.zip")
                }
            ]
        })
        .to_string()
        .into_bytes(),
    );

    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            let zip_bytes = Arc::clone(&zip_bytes);
            let metadata_body = Arc::clone(&metadata_body);
            tokio::spawn(async move {
                let mut req_buf = [0u8; 2048];
                let Ok(n) = stream.read(&mut req_buf).await else {
                    return;
                };
                let req = String::from_utf8_lossy(&req_buf[..n]);
                let (content_type, body): (&str, &[u8]) = if req.starts_with("GET /asset.zip") {
                    ("application/zip", &zip_bytes)
                } else {
                    ("application/json", &metadata_body)
                };
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(header.as_bytes()).await;
                let _ = stream.write_all(body).await;
            });
        }
    });

    format!("http://{addr}/releases/latest")
}

#[test]
fn platform_mapping_covers_macos_windows_and_linux() {
    assert_eq!(RuntimePlatform::from_os_arch("macos", "aarch64"), Some(RuntimePlatform::MacArm64));
    assert_eq!(RuntimePlatform::from_os_arch("macos", "x86_64"), Some(RuntimePlatform::MacX64));
    assert_eq!(RuntimePlatform::from_os_arch("windows", "x86_64"), Some(RuntimePlatform::Win64));
    assert_eq!(RuntimePlatform::from_os_arch("linux", "x86_64"), Some(RuntimePlatform::Linux64));
    assert_eq!(RuntimePlatform::from_os_arch("freebsd", "x86_64"), None);
    assert!(RuntimePlatform::MacArm64.releases_api_url().contains("ungoogled-chromium-macos"));
    assert!(RuntimePlatform::Win64.releases_api_url().contains("ungoogled-chromium-windows"));
    assert!(RuntimePlatform::Linux64.releases_api_url().contains("ungoogled-chromium-portablelinux"));
}

#[test]
fn empty_data_root_and_legacy_chromium_dir_are_not_picked_up() {
    if std::env::var_os("MIMIC_MANAGED_BROWSER_BIN").is_some() {
        return;
    }
    let dir = TempDir::new().unwrap();
    let legacy = dir
        .path()
        .join("runtime/chromium/134.0.0.0/Chromium.app/Contents/MacOS/Chromium");
    fs::create_dir_all(legacy.parent().unwrap()).unwrap();
    fs::write(&legacy, b"legacy").unwrap();

    let manager = RuntimeManager::new(dir.path().to_path_buf());
    assert!(manager.managed_runtime_dir().ends_with("runtime/browser"));
    assert_eq!(manager.managed_binary(), None);
    assert_eq!(manager.status(), RuntimeStatus::NotInstalled);
}

#[test]
fn resolves_rebranded_mimic_browser_app_bundle_binary() {
    let dir = TempDir::new().unwrap();
    let app = dir.path().join("Mimic Browser.app");
    let exec = app.join("Contents/MacOS/Chromium");
    fs::create_dir_all(exec.parent().unwrap()).unwrap();
    fs::write(&exec, b"").unwrap();
    fs::write(
        app.join("Contents/Info.plist"),
        "<plist><dict><key>CFBundleExecutable</key><string>Chromium</string></dict></plist>",
    )
    .unwrap();

    assert_eq!(resolve_app_bundle_binary(&app), Some(exec.clone()));
    assert_eq!(resolve_app_bundle_binary(&exec), Some(exec));

    let empty = dir.path().join("Empty.app");
    fs::create_dir_all(empty.join("Contents/MacOS")).unwrap();
    assert_eq!(resolve_app_bundle_binary(&empty), None);
}

#[tokio::test]
async fn installs_managed_runtime_with_progress_and_atomic_layout() {
    if std::env::var_os("MIMIC_MANAGED_BROWSER_BIN").is_some() {
        return;
    }
    let Some(platform) = RuntimePlatform::current() else {
        return;
    };
    let metadata_url = spawn_mock_github_release_server("159.0.8154.58-1.1", platform).await;
    let dir = TempDir::new().unwrap();
    let manager = RuntimeManager::with_metadata_url(dir.path().to_path_buf(), metadata_url);

    let mut events = Vec::new();
    let installed = manager
        .install_with_progress(|progress| events.push(progress.status))
        .await
        .unwrap();

    assert_eq!(installed.version, "159.0.8154.58-1.1");
    assert!(!installed.bundled);
    assert!(installed.binary_path.is_file());
    assert!(installed.binary_path.starts_with(manager.managed_runtime_dir()));
    assert!(events.iter().any(|s| matches!(s, RuntimeStatus::Downloading { .. })));
    assert!(events.iter().any(|s| matches!(s, RuntimeStatus::Extracting)));
    assert!(matches!(events.last(), Some(RuntimeStatus::Ready { .. })));

    let browser_root = manager.managed_runtime_dir();
    assert!(browser_root.join("active.json").is_file());
    for entry in fs::read_dir(&browser_root).unwrap().flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        assert!(!name.starts_with(".staging-"), "leftover staging dir: {name}");
        assert!(!name.starts_with(".download-"), "leftover archive: {name}");
    }

    #[cfg(target_os = "macos")]
    {
        let link = browser_root
            .join("159.0.8154.58-1.1")
            .join("Mimic Browser.app/Contents/Frameworks/Versions/Current");
        assert!(link.symlink_metadata().unwrap().file_type().is_symlink());
    }

    let reopened = RuntimeManager::new(dir.path().to_path_buf());
    assert!(matches!(
        reopened.status(),
        RuntimeStatus::Ready { version, .. } if version == "159.0.8154.58-1.1"
    ));
}

#[tokio::test]
async fn background_install_transitions_to_ready_and_deduplicates() {
    if std::env::var_os("MIMIC_MANAGED_BROWSER_BIN").is_some() {
        return;
    }
    let Some(platform) = RuntimePlatform::current() else {
        return;
    };
    let metadata_url = spawn_mock_github_release_server("159.0.8154.58-2", platform).await;
    let dir = TempDir::new().unwrap();
    let manager = RuntimeManager::with_metadata_url(dir.path().to_path_buf(), metadata_url);

    let first = manager.start_install_background();
    let second = manager.start_install_background();
    assert!(first.is_busy() || first.is_ready());
    assert!(second.is_busy() || second.is_ready());

    let mut ready = false;
    for _ in 0..80 {
        if let RuntimeStatus::Ready { version, .. } = manager.status() {
            assert_eq!(version, "159.0.8154.58-2");
            ready = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    assert!(ready, "background runtime install should reach Ready");
}

#[tokio::test]
#[ignore]
async fn provision_and_launch_real_managed_browser() {
    use crate::LaunchManager;
    use mimic_core::{
        AppDirs, EnginePreference, FingerprintSpec, Profile, ProfileId, ProfilePaths, ProxyConfig,
        TargetBrowser, TargetOs,
    };

    let data_root = AppDirs::default_data_root();
    let runtime = RuntimeManager::new(data_root.clone());
    let mut last_pct: Option<u8> = None;

    let binary = runtime
        .install_with_progress(|p| match &p.status {
            RuntimeStatus::Downloading { percent, .. } => {
                if last_pct.is_none_or(|prev| *percent >= prev.saturating_add(10) || *percent == 100) {
                    eprintln!("[runtime] {}", p.message);
                    last_pct = Some(*percent);
                }
            }
            _ => eprintln!("[runtime] {}", p.message),
        })
        .await
        .unwrap();

    assert!(binary.binary_path.is_file());
    assert!(binary.binary_path.starts_with(runtime.managed_runtime_dir()));
    eprintln!("[runtime] installed version={} binary={}", binary.version, binary.binary_path.display());

    let tmp_profiles = TempDir::new().unwrap();
    let profile = Profile {
        id: ProfileId::from("live-managed-check"),
        name: "Live Managed Check".to_string(),
        folder: None,
        tags: Vec::new(),
        notes: String::new(),
        engine: EnginePreference::Auto,
        proxy: ProxyConfig::direct(),
        fingerprint: FingerprintSpec::preset(TargetBrowser::Chrome, TargetOs::MacOs, 7),
        created_at: 1_700_000_000,
        updated_at: 1_700_000_000,
        last_launched_at: None,
    };
    let paths = ProfilePaths::for_profile(tmp_profiles.path(), &profile.id).unwrap();
    let launcher = LaunchManager::with_runtime(runtime);

    for pass in ["first", "relaunch"] {
        let session = launcher.launch_profile(&profile, &paths, Some("about:blank")).await.unwrap();
        assert_eq!(session.binary_path, binary.binary_path);
        tokio::time::sleep(std::time::Duration::from_millis(2000)).await;
        assert!(launcher.is_running(&profile.id), "managed browser exited unexpectedly ({pass})");
        assert!(launcher.stop_profile(&profile.id).await.unwrap());

        let prefs: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(paths.browser_data_dir.join("Default/Preferences")).unwrap(),
        )
        .unwrap();
        assert_eq!(prefs["profile"]["exit_type"], "Normal");
        assert_eq!(prefs["profile"]["exited_cleanly"], true);
    }
}
