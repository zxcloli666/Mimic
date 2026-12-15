use mimic_core::{
    Profile, ProfileFilter, ProfileId, ProfilePaths, ProfileSort, ProxyConfig, ProxyProtocol,
    TargetBrowser, TargetOs,
};
use mimic_launcher::{LaunchManager, ManagedBinary};
use mimic_store::ProfileStore;
use mimic_ui::{UiController, UiPayload, UiRequest, UiRequestEnvelope};
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

fn make_controller(dir: &TempDir) -> UiController {
    let store = ProfileStore::open(&dir.path().join("mimic.db")).unwrap();
    let launcher = LaunchManager::new(dir.path().to_path_buf());
    UiController::new(store, launcher, dir.path().to_path_buf())
}

#[cfg(unix)]
fn create_stub_executable(dir: &Path, name: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let path = dir.join(name);
    fs::write(&path, "#!/bin/sh\nsleep 30\n").unwrap();
    let mut perms = fs::metadata(&path).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&path, perms).unwrap();
    path
}

#[cfg(windows)]
fn create_stub_executable(dir: &Path, name: &str) -> PathBuf {
    let path = dir.join(format!("{name}.bat"));
    fs::write(&path, "@echo off\r\nping -n 30 127.0.0.1 > nul\r\n").unwrap();
    path
}

#[tokio::test]
async fn crud_quick_create_catalogs_runtime_and_proxy_pool_ipc() {
    let dir = TempDir::new().unwrap();
    let ctrl = make_controller(&dir);

    let rt_resp = ctrl
        .handle_json(r#"{"id":"rt-1","type":"runtime_status"}"#)
        .await;
    assert!(rt_resp.ok);
    let Some(UiPayload::RuntimeStatus(rt)) = rt_resp.data else {
        panic!("expected runtime status");
    };
    assert!(matches!(rt.state.as_str(), "not_installed" | "ready"));

    let cat_resp = ctrl
        .handle_json(r#"{"id":"cat-1","type":"get_catalogs"}"#)
        .await;
    assert!(cat_resp.ok);
    let Some(UiPayload::Catalogs(cat)) = cat_resp.data else {
        panic!("expected catalogs");
    };
    assert_eq!(cat.browsers.len(), 4);
    assert!(!cat.screen_presets.is_empty());
    assert!(!cat.timezone_presets.is_empty());
    assert!(!cat.locale_presets.is_empty());

    let qc_resp = ctrl
        .handle_json(r#"{"id":"qc-1","type":"quick_create_profile"}"#)
        .await;
    assert!(qc_resp.ok, "quick create failed: {:?}", qc_resp.error);
    let Some(UiPayload::Profile(quick)) = qc_resp.data else {
        panic!("expected profile");
    };
    assert_eq!(quick.name, "Профиль 1");

    let parse_resp = ctrl
        .handle_json(
            r#"{"id":"p-1","type":"parse_proxy","payload":{"input":"socks5://u:p@1.2.3.4:1080"}}"#,
        )
        .await;
    assert!(parse_resp.ok);
    let Some(UiPayload::ProxyParse(parsed)) = parse_resp.data else {
        panic!("expected proxy parse");
    };
    assert!(parsed.ok);
    assert_eq!(parsed.config.as_ref().unwrap().port, 1080);

    let import_resp = ctrl
        .handle_json(
            r#"{"id":"imp-1","type":"import_proxies","payload":{"text":"1.2.3.4:8080:u1:p1\nsocks5://5.6.7.8:1080\nbad-line","default_protocol":"Http"}}"#,
        )
        .await;
    assert!(import_resp.ok);
    let Some(UiPayload::ImportProxies(imported)) = import_resp.data else {
        panic!("expected import result");
    };
    assert_eq!(imported.imported.len(), 2);
    assert_eq!(imported.errors.len(), 1);

    let list_px = ctrl
        .handle_json(r#"{"id":"lp-1","type":"list_proxies"}"#)
        .await;
    assert!(list_px.ok);
    let Some(UiPayload::ProxyPresets(presets)) = list_px.data else {
        panic!("expected proxy presets");
    };
    assert_eq!(presets.len(), 2);

    let save_px = ctrl
        .handle_json(
            r#"{"id":"sp-1","type":"save_proxy","payload":{"config":{"protocol":"Socks5","host":"9.9.9.9","port":1080}}}"#,
        )
        .await;
    assert!(save_px.ok, "save_proxy failed: {:?}", save_px.error);
    let Some(UiPayload::ProxyPreset(saved_px)) = save_px.data else {
        panic!("expected saved proxy");
    };
    assert_eq!(saved_px.name, "SOCKS5 9.9.9.9:1080");

    let del_px = ctrl
        .handle_json(&format!(
            r#"{{"id":"dp-1","type":"delete_proxy","payload":{{"id":"{}"}}}}"#,
            saved_px.id
        ))
        .await;
    assert!(del_px.ok);
    assert_eq!(del_px.data, Some(UiPayload::Bool(true)));
}

#[tokio::test]
async fn pagination_over_1100_profiles_and_json_envelope_correlation() {
    let dir = TempDir::new().unwrap();
    let ctrl = make_controller(&dir);

    for idx in 0..1105 {
        let mut profile = Profile::new(
            format!("Профиль {idx:04}"),
            if idx % 2 == 0 {
                TargetBrowser::Chrome
            } else {
                TargetBrowser::Safari
            },
            TargetOs::MacOs,
        );
        profile.folder = Some(if idx % 3 == 0 { "Группа А" } else { "Группа Б" }.to_string());
        ctrl.save_profile(profile).unwrap();
    }

    let req = UiRequestEnvelope {
        id: Some("corr-42".to_string()),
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
    let raw = serde_json::to_string(&req).unwrap();
    let resp = ctrl.handle_json(&raw).await;
    assert!(resp.ok);
    assert_eq!(resp.id.as_deref(), Some("corr-42"));
    let Some(UiPayload::Profiles(list)) = resp.data else {
        panic!("expected list payload");
    };
    assert_eq!(list.total_all, 1105);
    assert_eq!(list.total_matched, 1105);
    assert_eq!(list.profiles.len(), 100);
    assert_eq!(list.profiles[0].name, "Профиль 1000");
    assert_eq!(list.folders, vec!["Группа А", "Группа Б"]);
}

#[tokio::test]
async fn generate_fingerprint_and_check_proxy_against_local_socket() {
    let dir = TempDir::new().unwrap();
    let ctrl = make_controller(&dir);

    let UiPayload::Fingerprint(spec) = ctrl
        .handle_request(UiRequest::GenerateFingerprint {
            browser: TargetBrowser::Safari,
            os: TargetOs::MacOs,
        })
        .await
        .unwrap()
    else {
        panic!("expected fingerprint");
    };
    assert!(spec.user_agent.contains("Safari/605.1.15"));
    assert_eq!(spec.device_memory, None);

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(async move {
        if let Ok((mut stream, _)) = listener.accept().await {
            let mut buf = [0u8; 2048];
            let mut filled = 0;
            loop {
                let n = match stream.read(&mut buf[filled..]).await {
                    Ok(0) => break,
                    Ok(n) => n,
                    Err(_) => break,
                };
                filled += n;
                if buf[..filled].windows(4).any(|w| w == b"\r\n\r\n") || filled == buf.len() {
                    let _ = stream
                        .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
                        .await;
                    let _ = stream.flush().await;
                    break;
                }
            }
        }
    });

    let UiPayload::ProxyCheck(ok_res) = ctrl
        .handle_request(UiRequest::CheckProxy {
            config: ProxyConfig {
                protocol: ProxyProtocol::Http,
                host: "127.0.0.1".to_string(),
                port,
                username: None,
                password: None,
                tls_mitm: true,
            },
        })
        .await
        .unwrap()
    else {
        panic!("expected proxy check");
    };
    server.abort();
    assert!(ok_res.ok, "unexpected proxy failure: {}", ok_res.message);
}

#[tokio::test]
async fn running_profile_launch_filter_stop_and_safe_delete() {
    let dir = TempDir::new().unwrap();
    let ctrl = make_controller(&dir);
    let stub = create_stub_executable(dir.path(), "stub-browser");
    let binary = ManagedBinary {
        version: "134.0.0.0".to_string(),
        binary_path: stub,
        bundled: false,
    };

    let p1 = ctrl
        .save_profile(Profile::new("Alpha", TargetBrowser::Chrome, TargetOs::MacOs))
        .unwrap();
    let p2 = ctrl
        .save_profile(Profile::new("Beta", TargetBrowser::Chrome, TargetOs::MacOs))
        .unwrap();

    let session = ctrl
        .launch_profile_with_binary(&p1.id, Some("about:blank"), &binary)
        .await
        .unwrap();
    assert_eq!(session.profile_id, p1.id);
    assert!(ctrl.launch_manager().is_running(&p1.id));

    let refreshed = ctrl.get_profile(&p1.id).unwrap();
    assert_eq!(refreshed.last_launched_at, Some(session.started_at));

    let only_running = ctrl.list_profiles(ProfileFilter::default(), true).unwrap();
    assert_eq!(only_running.total_matched, 1);
    assert_eq!(only_running.total_all, 2);
    assert_eq!(only_running.profiles.len(), 1);
    assert_eq!(only_running.profiles[0].id, p1.id);
    assert!(only_running.profiles[0].running);

    let paths_p1 = ProfilePaths::for_profile(ctrl.data_root(), &p1.id).unwrap();
    assert!(paths_p1.root_dir.exists());

    let UiPayload::Bool(deleted) = ctrl
        .handle_request(UiRequest::DeleteProfile { id: p1.id.clone() })
        .await
        .unwrap()
    else {
        panic!("expected bool");
    };
    assert!(deleted);
    assert!(!ctrl.launch_manager().is_running(&p1.id));
    assert!(!paths_p1.root_dir.exists());
    assert!(ctrl.get_profile(&ProfileId::from(p1.id.as_str())).is_err());
    assert!(ctrl.get_profile(&p2.id).is_ok());
}
