use mimic_core::{
    Profile, ProfileFilter, ProfilePaths, ProfileSort, ProxyConfig, ProxyProtocol, TargetBrowser,
    TargetOs, validate_profile,
};
use mimic_launcher::{LaunchManager, ManagedBinary};
use mimic_store::ProfileStore;
use mimic_tests::mock_proxies::spawn_socks5_auth_server;
use mimic_ui::{UiController, UiPayload, UiRequest, UiRequestEnvelope};
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

fn make_controller(dir: &TempDir) -> UiController {
    let store = ProfileStore::open(&dir.path().join("ui.db")).unwrap();
    UiController::new(
        store,
        LaunchManager::new(dir.path().to_path_buf()),
        dir.path().to_path_buf(),
    )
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
async fn ui_controller_pagination_crud_fingerprint_proxy_and_running_delete() {
    let dir = TempDir::new().unwrap();
    let ctrl = make_controller(&dir);

    for i in 0..1050usize {
        let browser = match i % 4 {
            0 => TargetBrowser::Chrome,
            1 => TargetBrowser::Safari,
            2 => TargetBrowser::Edge,
            _ => TargetBrowser::Firefox,
        };
        let os = match i % 3 {
            0 => TargetOs::MacOs,
            1 => TargetOs::Windows,
            _ => TargetOs::Linux,
        };
        let mut p = Profile::new(format!("User-{i:04}"), browser, os);
        p.folder = Some(if i % 2 == 0 { "Main" } else { "Team" }.to_string());
        p.tags = vec![format!("t{}", i % 5)];
        p.updated_at = 1_700_000_000 + i as i64;
        let UiPayload::Profile(saved) = ctrl
            .handle_request(UiRequest::SaveProfile { profile: p })
            .await
            .unwrap()
        else {
            panic!("expected Profile payload");
        };
        if i == 0 {
            let UiPayload::Profile(fetched) = ctrl
                .handle_request(UiRequest::GetProfile { id: saved.id.clone() })
                .await
                .unwrap()
            else {
                panic!("expected Profile payload");
            };
            assert_eq!(fetched.name, "User-0000");

            let UiPayload::Profile(copy) = ctrl
                .handle_request(UiRequest::DuplicateProfile { id: saved.id.clone() })
                .await
                .unwrap()
            else {
                panic!("expected duplicated Profile");
            };
            assert_ne!(copy.id, saved.id);
            assert_eq!(copy.name, "User-0000 (копия)");
            assert_ne!(copy.fingerprint.noise_seed, saved.fingerprint.noise_seed);
        }
    }

    // 100-row pagination + ProfileSort via JSON IPC envelope
    let req = UiRequestEnvelope {
        id: Some("page-11".to_string()),
        request: UiRequest::ListProfiles {
            filter: ProfileFilter {
                sort: ProfileSort::NameAsc,
                limit: Some(100),
                offset: 1000,
                ..Default::default()
            },
            only_running: false,
        },
    };
    let resp = ctrl.handle_json(&serde_json::to_string(&req).unwrap()).await;
    assert!(resp.ok);
    assert_eq!(resp.id.as_deref(), Some("page-11"));
    let Some(UiPayload::Profiles(page)) = resp.data else {
        panic!("expected Profiles payload");
    };
    assert_eq!(page.total_all, 1051);
    assert_eq!(page.total_matched, 1051);
    assert_eq!(page.profiles.len(), 51);
    assert_eq!(page.folders, vec!["Main", "Team"]);

    let desc = ctrl
        .list_profiles(
            ProfileFilter {
                sort: ProfileSort::NameDesc,
                limit: Some(100),
                offset: 0,
                ..Default::default()
            },
            false,
        )
        .unwrap();
    assert_eq!(desc.profiles.len(), 100);
    assert_eq!(desc.profiles[0].name, "User-1049");

    // GenerateFingerprint
    let UiPayload::Fingerprint(fp_saf) = ctrl
        .handle_request(UiRequest::GenerateFingerprint {
            browser: TargetBrowser::Safari,
            os: TargetOs::MacOs,
        })
        .await
        .unwrap()
    else {
        panic!("expected Fingerprint");
    };
    assert!(fp_saf.user_agent.contains("Safari/605.1.15"));
    assert_eq!(fp_saf.device_memory, None);

    // CheckProxy (ok + wrong password non-leakage)
    let socks = spawn_socks5_auth_server("ui_user", "ui_pass").await;
    let UiPayload::ProxyCheck(ok_check) = ctrl
        .handle_request(UiRequest::CheckProxy {
            config: ProxyConfig {
                protocol: ProxyProtocol::Socks5,
                host: "127.0.0.1".to_string(),
                port: socks.port,
                username: Some("ui_user".to_string()),
                password: Some("ui_pass".to_string()),
                tls_mitm: true,
            },
        })
        .await
        .unwrap()
    else {
        panic!("expected ProxyCheck");
    };
    assert!(ok_check.ok, "unexpected check failure: {}", ok_check.message);

    let secret = "SUPER_SECRET_UI_PASS";
    let UiPayload::ProxyCheck(bad_check) = ctrl
        .handle_request(UiRequest::CheckProxy {
            config: ProxyConfig {
                protocol: ProxyProtocol::Socks5,
                host: "127.0.0.1".to_string(),
                port: socks.port,
                username: Some("ui_user".to_string()),
                password: Some(secret.to_string()),
                tls_mitm: true,
            },
        })
        .await
        .unwrap()
    else {
        panic!("expected ProxyCheck");
    };
    assert!(!bad_check.ok);
    assert!(!bad_check.message.contains(secret));

    let stub = write_stub_bin(dir.path(), "stub-ui-browser");
    let binary = ManagedBinary {
        version: "stub-ui".to_string(),
        binary_path: stub,
        bundled: false,
    };
    let p_a = ctrl
        .save_profile(Profile::new("LaunchA", TargetBrowser::Chrome, TargetOs::Windows))
        .unwrap();
    let p_b = ctrl
        .save_profile(Profile::new("LaunchB", TargetBrowser::Edge, TargetOs::Linux))
        .unwrap();

    let sess_a = ctrl
        .launch_profile_with_binary(&p_a.id, Some("about:blank"), &binary)
        .await
        .unwrap();
    assert!(ctrl.launch_manager().is_running(&sess_a.profile_id));
    let UiPayload::Bool(stopped) = ctrl
        .handle_request(UiRequest::StopProfile { id: p_a.id.clone() })
        .await
        .unwrap()
    else {
        panic!("expected Bool");
    };
    assert!(stopped);
    assert!(!ctrl.launch_manager().is_running(&p_a.id));

    let sess_b = ctrl
        .launch_profile_with_binary(&p_b.id, None, &binary)
        .await
        .unwrap();
    let paths_b = ProfilePaths::for_profile(ctrl.data_root(), &p_b.id).unwrap();
    assert!(paths_b.root_dir.exists());
    assert!(ctrl.launch_manager().is_running(&sess_b.profile_id));

    let UiPayload::Bool(deleted) = ctrl
        .handle_request(UiRequest::DeleteProfile { id: p_b.id.clone() })
        .await
        .unwrap()
    else {
        panic!("expected Bool");
    };
    assert!(deleted);
    assert!(!ctrl.launch_manager().is_running(&p_b.id));
    assert!(!paths_b.root_dir.exists());
    assert!(ctrl.get_profile(&p_b.id).is_err());
}

#[tokio::test]
async fn save_profile_and_validate_reject_crlf_in_user_agent_and_timezone() {
    let dir = TempDir::new().unwrap();
    let ctrl = make_controller(&dir);

    for bad_ua in ["Mozilla/5.0\r\nX-Injected: 1", "Mozilla/5.0\nBad"] {
        let mut p = Profile::new("BadUA", TargetBrowser::Chrome, TargetOs::Windows);
        p.fingerprint.user_agent = bad_ua.to_string();
        assert!(validate_profile(&p).is_err(), "expected validate_profile to reject UA");
        let res = ctrl.handle_request(UiRequest::SaveProfile { profile: p }).await;
        assert!(res.is_err(), "expected SaveProfile to reject CRLF in user_agent");
    }

    for bad_tz in ["America/New_York\r\nTZ2", "Europe/Moscow\n"] {
        let mut p = Profile::new("BadTZ", TargetBrowser::Safari, TargetOs::MacOs);
        p.fingerprint.timezone = bad_tz.to_string();
        assert!(validate_profile(&p).is_err(), "expected validate_profile to reject TZ");
        let res = ctrl.handle_request(UiRequest::SaveProfile { profile: p }).await;
        assert!(res.is_err(), "expected SaveProfile to reject CRLF in timezone");
    }
}
