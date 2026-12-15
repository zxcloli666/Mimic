use chrono::Utc;
use mimic_core::{
    AppDirs, Profile, ProfilePaths, ProxyConfig, ProxyProtocol, TargetBrowser, TargetOs,
};
use mimic_launcher::{LaunchManager, LaunchOptions, RuntimeManager, VaultBridgeEndpoint};
use mimic_store::ProfileStore;
use mimic_tests::mcp_harness::{
    McpClient, assert_no_orphans, pid_alive, resolve_mcp_binary, spawn_html_router,
};
use mimic_tests::vault_e2e_fixtures::{
    CLICK_KEY_BTN_JS, LOGIN_UPDATE_HTML, PROBE_DROPDOWN_JS, PROBE_SAVE_BAR_JS, poll_eval,
};
use mimic_tests::vault_popup_harness::{
    CLICK_DROPDOWN_RETRY_JS, CLICK_POPUP_REFRESH_JS, CLICK_POPUP_RETRY_JS, CLICK_SAVE_BAR_RETRY_JS,
    PROBE_POPUP_JS, closed_local_port, seed_legacy_v1_cached_service_worker, wait_extension_id,
};
use mimic_ui::{UiController, UiRequest};
use mimic_vault::{VaultBridgeServer, VaultEntry, VaultManager, sync_vault_bridge_to_extensions};
use serde_json::json;
use std::time::Duration;
use tempfile::TempDir;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires compiled mimic-mcp binary and installed Mimic Browser.app"]
async fn vault_bridge_reconnects_across_port_rotation_and_proxied_profile() {
    let runtime = RuntimeManager::new(AppDirs::default_data_root());
    let browser = runtime
        .managed_binary()
        .expect("Mimic Browser.app must be installed");
    let mcp_bin = resolve_mcp_binary();
    let temp = TempDir::new().unwrap();
    let origin = spawn_html_router(vec![("/login", LOGIN_UPDATE_HTML)]).await;

    let vault_path = AppDirs::default_vault_path(temp.path());
    let vault = VaultManager::new(vault_path);
    vault.create_vault("ReconnectMaster!2026").unwrap();
    vault
        .save_entry(VaultEntry {
            id: String::new(),
            title: "Reconnect Demo".into(),
            url: format!("{origin}/login"),
            username: "reconnect@example.test".into(),
            password: "ReconnectPass!1".into(),
            notes: String::new(),
            profile_id: None,
            updated_at: Utc::now(),
        })
        .unwrap();

    let mut bridge1 = VaultBridgeServer::start(vault.clone()).await.unwrap();
    let port1 = bridge1.port();
    let token1 = bridge1.token().to_string();

    let store = ProfileStore::open(&temp.path().join("mimic.db")).unwrap();
    let mut profile = Profile::new("Proxied Reconnect", TargetBrowser::Chrome, TargetOs::MacOs);
    profile.proxy = ProxyConfig {
        protocol: ProxyProtocol::Http,
        host: "127.0.0.1".to_string(),
        port: closed_local_port(),
        username: Some("proxy_user".to_string()),
        password: Some("proxy_pass".to_string()),
        tls_mitm: false,
    };
    store.create_profile(&profile).unwrap();
    let paths = ProfilePaths::for_profile(temp.path(), &profile.id).unwrap();

    let launcher = LaunchManager::new(temp.path().to_path_buf());
    let session = launcher
        .attach_or_launch_profile_with_binary_options(
            &profile,
            &paths,
            None,
            &browser,
            LaunchOptions {
                enable_cdp: true,
                vault_bridge: Some(VaultBridgeEndpoint {
                    base_url: bridge1.base_url().to_string(),
                    token: token1.clone(),
                }),
            },
        )
        .await
        .expect("launch proxied profile with vault bridge");

    let mut mcp = McpClient::spawn(&mcp_bin, temp.path(), &browser.binary_path);
    mcp.init().await;
    mcp.call_tool_json("launch_profile", json!({ "profile_id": profile.id }))
        .await;
    let pid = profile.id.as_str();

    mcp.call_tool_json(
        "browser_navigate",
        json!({ "profile_id": pid, "url": format!("{origin}/login") }),
    )
    .await;

    let key_ok = poll_eval(&mut mcp, pid, CLICK_KEY_BTN_JS, 25, |v| v.as_bool() == Some(true)).await;
    assert_eq!(key_ok.as_bool(), Some(true), "inline key button missing");
    let live_drop = poll_eval(&mut mcp, pid, PROBE_DROPDOWN_JS, 25, |v| {
        v.as_str().unwrap_or("").contains("reconnect@example.test")
    }).await;
    assert!(live_drop.as_str().unwrap_or("").contains("reconnect@example.test"), "proxied profile failed: {live_drop}");

    bridge1.shutdown();
    tokio::time::sleep(Duration::from_millis(200)).await;
    let _ = poll_eval(&mut mcp, pid, CLICK_KEY_BTN_JS, 15, |v| v.as_bool() == Some(true)).await;
    let offline_drop = poll_eval(&mut mcp, pid, PROBE_DROPDOWN_JS, 25, |v| {
        let s = v.as_str().unwrap_or("");
        s.contains("Хранилище недоступно") && s.contains("Повторить")
    }).await;
    let offline_txt = offline_drop.as_str().unwrap_or("");
    assert!(offline_txt.contains("Хранилище недоступно") && offline_txt.contains("Повторить"), "offline dropdown: {offline_txt}");

    let mut bridge2 = VaultBridgeServer::start(vault.clone()).await.unwrap();
    let (port2, token2) = (bridge2.port(), bridge2.token().to_string());
    assert_ne!(port2, port1);
    assert_ne!(token2, token1);
    assert!(sync_vault_bridge_to_extensions(temp.path(), bridge2.base_url(), &token2).unwrap() >= 1);

    let retried = mcp.call_tool_json("browser_eval", json!({ "profile_id": pid, "expression": CLICK_DROPDOWN_RETRY_JS })).await;
    assert_eq!(retried["value"].as_bool(), Some(true));
    let recovered = poll_eval(&mut mcp, pid, PROBE_DROPDOWN_JS, 25, |v| {
        v.as_str().unwrap_or("").contains("reconnect@example.test")
    }).await;
    assert!(recovered.as_str().unwrap_or("").contains("reconnect@example.test"), "dropdown retry failed: {recovered}");

    bridge2.shutdown();
    tokio::time::sleep(Duration::from_millis(150)).await;
    mcp.call_tool_json("browser_type", json!({ "profile_id": pid, "selector": "#user", "text": "offline@example.test", "clear": true })).await;
    mcp.call_tool_json("browser_type", json!({ "profile_id": pid, "selector": "#pass", "text": "OfflineSave!9", "clear": true })).await;
    mcp.call_tool_json("browser_click", json!({ "profile_id": pid, "selector": "#login-submit" })).await;
    let offline_bar = poll_eval(&mut mcp, pid, PROBE_SAVE_BAR_JS, 25, |v| {
        v["button"].as_str().unwrap_or("").contains("Повторить")
    }).await;
    assert!(offline_bar["button"].as_str().unwrap_or("").contains("Повторить"), "offline save bar: {offline_bar}");

    let mut bridge3 = VaultBridgeServer::start(vault.clone()).await.unwrap();
    let port3 = bridge3.port();
    assert_ne!(port3, port2);
    let _ = sync_vault_bridge_to_extensions(temp.path(), bridge3.base_url(), bridge3.token());
    let bar_retry = mcp.call_tool_json("browser_eval", json!({ "profile_id": pid, "expression": CLICK_SAVE_BAR_RETRY_JS })).await;
    assert_eq!(bar_retry["value"].as_bool(), Some(true));
    let live_bar = poll_eval(&mut mcp, pid, PROBE_SAVE_BAR_JS, 25, |v| {
        v["button"].as_str().unwrap_or("").contains("Сохранить")
    }).await;
    assert!(live_bar["button"].as_str().unwrap_or("").contains("Сохранить"), "save bar retry failed: {live_bar}");

    mcp.close_and_wait().await;
    assert!(launcher.stop_profile(&profile.id).await.unwrap());
    bridge3.shutdown();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!pid_alive(session.pid));
    assert_no_orphans(temp.path());
    println!(
        "VAULT_RECONNECT_E2E_PASS pid={} port1={} port2={} port3={}",
        session.pid, port1, port2, port3
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires compiled mimic-mcp binary and installed Mimic Browser.app"]
async fn vault_popup_connects_via_ui_controller_after_legacy_sw_upgrade() {
    let browser = RuntimeManager::new(AppDirs::default_data_root())
        .managed_binary()
        .expect("Mimic Browser.app must be installed");
    let mcp_bin = resolve_mcp_binary();
    let temp = TempDir::new().unwrap();

    let store = ProfileStore::open(&temp.path().join("mimic.db")).unwrap();
    let mut profile = Profile::new("Popup Legacy Upgrade", TargetBrowser::Chrome, TargetOs::MacOs);
    profile.proxy = ProxyConfig {
        protocol: ProxyProtocol::Http,
        host: "127.0.0.1".to_string(),
        port: closed_local_port(),
        username: Some("px_user".to_string()),
        password: Some("px_pass".to_string()),
        tls_mitm: false,
    };
    store.create_profile(&profile).unwrap();
    let paths = ProfilePaths::for_profile(temp.path(), &profile.id).unwrap();
    seed_legacy_v1_cached_service_worker(&profile, &paths, &browser).await;

    let ctrl = UiController::new(
        store,
        LaunchManager::new(temp.path().to_path_buf()),
        temp.path().to_path_buf(),
    );
    let ep1 = ctrl.start_vault_bridge().await.unwrap();
    ctrl.vault_create("PopupMaster!2026").unwrap();
    ctrl.vault_lock();
    ctrl.handle_request(UiRequest::VaultUnlock {
        master_password: "PopupMaster!2026".to_string(),
    })
    .await
    .unwrap();
    ctrl.vault_save(
        None,
        "Proton Mail".into(),
        "https://mail.proton.me/login".into(),
        "popup@example.test".into(),
        "PopupSecret!9".into(),
        String::new(),
        None,
    )
    .unwrap();

    let session = ctrl
        .launch_profile_with_binary(&profile.id, None, &browser)
        .await
        .expect("launch profile via UiController");
    let manifest_raw = std::fs::read_to_string(paths.extension_dir.join("manifest.json")).unwrap();
    assert!(manifest_raw.contains("\"version\": \"2.1."), "manifest not upgraded: {manifest_raw}");

    let ext_id = wait_extension_id(session.cdp_port.unwrap(), &paths).await;
    let popup_url = format!("chrome-extension://{ext_id}/vault_popup.html");

    let mut mcp = McpClient::spawn(&mcp_bin, temp.path(), &browser.binary_path);
    mcp.init().await;
    mcp.call_tool_json("launch_profile", json!({ "profile_id": profile.id })).await;
    let pid = profile.id.as_str();
    mcp.call_tool_json("browser_navigate", json!({ "profile_id": pid, "url": popup_url })).await;

    let unlocked = poll_eval(&mut mcp, pid, PROBE_POPUP_JS, 30, |v| {
        v["mainVisible"].as_bool() == Some(true)
            && v["allText"].as_str().unwrap_or("").contains("popup@example.test")
    })
    .await;
    assert_eq!(unlocked["mainVisible"].as_bool(), Some(true), "popup did not unlock: {unlocked}");
    assert_eq!(unlocked["offlineVisible"].as_bool(), Some(false), "popup stayed offline: {unlocked}");
    assert!(unlocked["allText"].as_str().unwrap_or("").contains("popup@example.test"));

    ctrl.shutdown_vault_bridge();
    tokio::time::sleep(Duration::from_millis(200)).await;
    mcp.call_tool_json("browser_eval", json!({ "profile_id": pid, "expression": CLICK_POPUP_REFRESH_JS })).await;
    let offline = poll_eval(&mut mcp, pid, PROBE_POPUP_JS, 25, |v| {
        v["offlineVisible"].as_bool() == Some(true)
    })
    .await;
    assert_eq!(offline["offlineVisible"].as_bool(), Some(true), "expected offline view: {offline}");
    assert!(
        offline["offlineReason"].as_str().unwrap_or("").contains("Нет связи с 127.0.0.1:"),
        "expected diagnostic reason in popup: {offline}"
    );

    let ep2 = ctrl.start_vault_bridge().await.unwrap();
    assert_ne!(ep2.base_url, ep1.base_url);
    mcp.call_tool_json("browser_eval", json!({ "profile_id": pid, "expression": CLICK_POPUP_RETRY_JS })).await;
    let recovered = poll_eval(&mut mcp, pid, PROBE_POPUP_JS, 25, |v| {
        v["mainVisible"].as_bool() == Some(true)
            && v["allText"].as_str().unwrap_or("").contains("popup@example.test")
    })
    .await;
    assert_eq!(recovered["mainVisible"].as_bool(), Some(true), "retry failed: {recovered}");

    mcp.close_and_wait().await;
    assert!(ctrl.launch_manager().stop_profile(&profile.id).await.unwrap());
    ctrl.shutdown_vault_bridge();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!pid_alive(session.pid));
    assert_no_orphans(temp.path());
    println!("VAULT_POPUP_E2E_PASS ext_id={ext_id} ep1={} ep2={}", ep1.base_url, ep2.base_url);
}
