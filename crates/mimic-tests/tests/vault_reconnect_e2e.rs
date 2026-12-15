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
use mimic_vault::{VaultBridgeServer, VaultEntry, VaultManager, sync_vault_bridge_to_extensions};
use serde_json::json;
use std::net::TcpListener;
use std::time::Duration;
use tempfile::TempDir;

const CLICK_DROPDOWN_RETRY_JS: &str = r#"(() => {
  const h = document.querySelector('[data-mimic-vault-ui="dropdown"]');
  const btn = h && h.shadowRoot ? h.shadowRoot.querySelector('.btn-primary') : null;
  if (!btn || !btn.textContent.includes('Повторить')) return false;
  btn.click();
  return true;
})()"#;

const CLICK_SAVE_BAR_RETRY_JS: &str = r#"(() => {
  const h = document.querySelector('[data-mimic-vault-ui="save-bar"]');
  if (!h || !h.shadowRoot) return false;
  const btns = Array.from(h.shadowRoot.querySelectorAll('button.btn-primary'));
  const retry = btns.find((b) => b.style.display !== 'none' && b.textContent.includes('Повторить'));
  if (!retry) return false;
  retry.click();
  return true;
})()"#;

fn closed_local_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.local_addr().unwrap().port()
}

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

    let key_ok = poll_eval(&mut mcp, pid, CLICK_KEY_BTN_JS, 25, |v| {
        v.as_bool() == Some(true)
    })
    .await;
    assert_eq!(key_ok.as_bool(), Some(true), "inline key button missing");
    let live_drop = poll_eval(&mut mcp, pid, PROBE_DROPDOWN_JS, 25, |v| {
        v.as_str().unwrap_or("").contains("reconnect@example.test")
    })
    .await;
    assert!(
        live_drop.as_str().unwrap_or("").contains("reconnect@example.test"),
        "proxied profile failed to reach loopback vault bridge: {live_drop}"
    );

    bridge1.shutdown();
    tokio::time::sleep(Duration::from_millis(200)).await;

    let _ = poll_eval(&mut mcp, pid, CLICK_KEY_BTN_JS, 15, |v| {
        v.as_bool() == Some(true)
    })
    .await;
    let offline_drop = poll_eval(&mut mcp, pid, PROBE_DROPDOWN_JS, 25, |v| {
        let s = v.as_str().unwrap_or("");
        s.contains("Хранилище недоступно") && s.contains("Повторить")
    })
    .await;
    let offline_txt = offline_drop.as_str().unwrap_or("");
    assert!(
        offline_txt.contains("Хранилище недоступно") && offline_txt.contains("Повторить"),
        "offline dropdown missing retry button: {offline_txt}"
    );

    let mut bridge2 = VaultBridgeServer::start(vault.clone()).await.unwrap();
    let port2 = bridge2.port();
    let token2 = bridge2.token().to_string();
    assert_ne!(port2, port1);
    assert_ne!(token2, token1);
    let synced = sync_vault_bridge_to_extensions(temp.path(), bridge2.base_url(), &token2).unwrap();
    assert!(synced >= 1);

    let retried = mcp
        .call_tool_json(
            "browser_eval",
            json!({ "profile_id": pid, "expression": CLICK_DROPDOWN_RETRY_JS }),
        )
        .await;
    assert_eq!(retried["value"].as_bool(), Some(true));

    let recovered = poll_eval(&mut mcp, pid, PROBE_DROPDOWN_JS, 25, |v| {
        v.as_str().unwrap_or("").contains("reconnect@example.test")
    })
    .await;
    assert!(
        recovered.as_str().unwrap_or("").contains("reconnect@example.test"),
        "clicking Повторить did not reconnect to rotated bridge: {recovered}"
    );

    bridge2.shutdown();
    tokio::time::sleep(Duration::from_millis(150)).await;
    mcp.call_tool_json(
        "browser_type",
        json!({ "profile_id": pid, "selector": "#user", "text": "offline@example.test", "clear": true }),
    )
    .await;
    mcp.call_tool_json(
        "browser_type",
        json!({ "profile_id": pid, "selector": "#pass", "text": "OfflineSave!9", "clear": true }),
    )
    .await;
    mcp.call_tool_json(
        "browser_click",
        json!({ "profile_id": pid, "selector": "#login-submit" }),
    )
    .await;
    let offline_bar = poll_eval(&mut mcp, pid, PROBE_SAVE_BAR_JS, 25, |v| {
        v["button"].as_str().unwrap_or("").contains("Повторить")
    })
    .await;
    assert!(
        offline_bar["button"].as_str().unwrap_or("").contains("Повторить"),
        "offline save bar missing Повторить: {offline_bar}"
    );

    let mut bridge3 = VaultBridgeServer::start(vault.clone()).await.unwrap();
    let port3 = bridge3.port();
    assert_ne!(port3, port2);
    let _ = sync_vault_bridge_to_extensions(temp.path(), bridge3.base_url(), bridge3.token());
    let bar_retry = mcp
        .call_tool_json(
            "browser_eval",
            json!({ "profile_id": pid, "expression": CLICK_SAVE_BAR_RETRY_JS }),
        )
        .await;
    assert_eq!(bar_retry["value"].as_bool(), Some(true));
    let live_bar = poll_eval(&mut mcp, pid, PROBE_SAVE_BAR_JS, 25, |v| {
        let btn = v["button"].as_str().unwrap_or("");
        btn.contains("Сохранить")
    })
    .await;
    assert!(
        live_bar["button"].as_str().unwrap_or("").contains("Сохранить"),
        "save bar did not recover after Повторить: {live_bar}"
    );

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
