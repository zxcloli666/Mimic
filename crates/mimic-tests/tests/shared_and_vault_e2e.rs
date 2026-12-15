use mimic_core::{AppDirs, Profile, ProfilePaths, TargetBrowser, TargetOs};
use mimic_launcher::{LaunchManager, LaunchOptions, RuntimeManager, VaultBridgeEndpoint};
use mimic_store::ProfileStore;
use mimic_tests::mcp_harness::{
    IFRAME_HTML, McpClient, SMM_PAGE_HTML, assert_no_orphans, http_get_local, pid_alive,
    resolve_mcp_binary, spawn_html_router,
};
use mimic_tests::vault_e2e_fixtures::{
    CLICK_DROPDOWN_ITEM_JS, CLICK_KEY_BTN_JS, CLICK_SAVE_BAR_JS, DASHBOARD_HTML, INLINE_UNLOCK_JS,
    LOGIN_UPDATE_HTML, PROBE_DROPDOWN_JS, PROBE_SAVE_BAR_JS, STEP1_EMAIL_HTML, STEP2_PASS_HTML,
    http_post_json_local, poll_eval, verify_bridge_lock_unlock_and_search, wait_kdbx_entry,
};
use mimic_vault::{KDBX_MAGIC, VAULT_TOKEN_HEADER, VaultBridgeServer, VaultError, VaultManager};
use serde_json::{Value, json};
use std::fs;
use std::time::Duration;
use tempfile::TempDir;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires compiled mimic-mcp binary and installed Mimic Browser.app"]
async fn simultaneous_app_and_mcp_with_smm_tools_and_sigterm() {
    let runtime = RuntimeManager::new(AppDirs::default_data_root());
    let browser = runtime.managed_binary().expect("Mimic Browser.app must be installed");
    let mcp_bin = resolve_mcp_binary();
    let temp = TempDir::new().unwrap();
    let base_url = spawn_html_router(vec![("/", SMM_PAGE_HTML), ("/iframe", IFRAME_HTML)]).await;

    let store = ProfileStore::open(&temp.path().join("mimic.db")).unwrap();
    let app_profile = Profile::new("Shared App Window", TargetBrowser::Chrome, TargetOs::Windows);
    store.create_profile(&app_profile).unwrap();
    let app_paths = ProfilePaths::for_profile(temp.path(), &app_profile.id).unwrap();

    // Process A (Mimic.app simulator) launches with default LaunchOptions (loopback CDP enabled).
    let app_launcher = LaunchManager::new(temp.path().to_path_buf());
    let app_session = app_launcher
        .attach_or_launch_profile_with_binary_options(
            &app_profile, &app_paths, None, &browser, LaunchOptions::default(),
        )
        .await
        .expect("app launch");
    let app_pid = app_session.pid;
    let app_cdp = app_session.cdp_port.expect("default launch must expose loopback CDP");
    assert!(!app_session.attached && app_pid > 0 && app_cdp > 0);

    // Process B1 (mimic-mcp over stdio) attaches without SingletonLock error & runs SMM tools.
    let mut mcp1 = McpClient::spawn(&mcp_bin, temp.path(), &browser.binary_path);
    mcp1.init().await;

    let listed = mcp1.call_tool_json("list_profiles", json!({})).await;
    let found = listed["profiles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"].as_str() == Some(app_profile.id.as_str()))
        .expect("app profile listed");
    assert_eq!(found["running"].as_bool(), Some(true));
    assert_eq!(found["cdp_port"].as_u64(), Some(u64::from(app_cdp)));

    let attached = mcp1
        .call_tool_json("launch_profile", json!({ "profile_id": app_profile.id }))
        .await;
    assert_eq!(attached["attached"].as_bool(), Some(true));
    assert_eq!(attached["pid"].as_u64(), Some(u64::from(app_pid)));
    assert_eq!(attached["cdp_port"].as_u64(), Some(u64::from(app_cdp)));

    mcp1.call_tool_json("browser_navigate", json!({ "profile_id": app_profile.id, "url": format!("{base_url}/") })).await;
    tokio::time::sleep(Duration::from_millis(250)).await;

    let snap = mcp1.call_tool_json("browser_snapshot", json!({ "profile_id": app_profile.id })).await;
    let btns = snap["buttons"].as_array().expect("snapshot buttons");
    assert!(btns.iter().any(|b| b["text"].as_str().unwrap_or("").contains("Shadow Action")), "shadow button missing: {snap}");
    assert!(btns.iter().any(|b| b["text"].as_str().unwrap_or("").contains("Iframe Action")), "iframe button missing: {snap}");

    let wd = mcp1.call_tool_json("browser_eval", json!({ "profile_id": app_profile.id, "expression": "navigator.webdriver" })).await;
    assert_eq!(wd["value"].as_bool(), Some(false));

    // Upload a real temp file into <input type="file">.
    let upload_file = temp.path().join("mimic-upload-test.txt");
    fs::write(&upload_file, b"mimic upload payload").unwrap();
    mcp1.call_tool_json("browser_upload_file", json!({
        "profile_id": app_profile.id,
        "selector": "#file-input",
        "files": [upload_file.to_str().unwrap()]
    })).await;
    let uploaded = mcp1.call_tool_json("browser_eval", json!({
        "profile_id": app_profile.id,
        "expression": "document.getElementById('file-input').files[0]?.name || null"
    })).await;
    assert_eq!(uploaded["value"].as_str(), Some("mimic-upload-test.txt"));

    // Click inside open Shadow DOM & same-origin iframe.
    mcp1.call_tool_json("browser_click", json!({ "profile_id": app_profile.id, "selector": "#shadow-host >>> #shadow-btn" })).await;
    mcp1.call_tool_json("browser_click", json!({ "profile_id": app_profile.id, "selector": "#iframe-btn" })).await;
    let clicks = mcp1.call_tool_json("browser_eval", json!({
        "profile_id": app_profile.id,
        "expression": "({ s: window.__shadowClicks, f: window.__iframeClicks || 0 })"
    })).await;
    assert_eq!(clicks["value"]["s"].as_u64(), Some(1));
    assert_eq!(clicks["value"]["f"].as_u64(), Some(1));

    // Modifier key combos (Cmd+A / Ctrl+A + Backspace + Shift+Enter).
    mcp1.call_tool_json("browser_click", json!({ "profile_id": app_profile.id, "selector": "#key-box" })).await;
    let select_all = if cfg!(target_os = "macos") { "Cmd+A" } else { "Ctrl+A" };
    mcp1.call_tool_json("browser_press_key", json!({ "profile_id": app_profile.id, "key": select_all })).await;
    mcp1.call_tool_json("browser_press_key", json!({ "profile_id": app_profile.id, "key": "Backspace" })).await;
    mcp1.call_tool_json("browser_type", json!({ "profile_id": app_profile.id, "selector": "#key-box", "text": "line1", "clear": false })).await;
    mcp1.call_tool_json("browser_press_key", json!({ "profile_id": app_profile.id, "key": "Shift+Enter" })).await;
    mcp1.call_tool_json("browser_type", json!({ "profile_id": app_profile.id, "selector": "#key-box", "text": "line2", "clear": false })).await;
    let box_val = mcp1.call_tool_json("browser_eval", json!({
        "profile_id": app_profile.id,
        "expression": "document.getElementById('key-box').value"
    })).await;
    assert_eq!(box_val["value"].as_str(), Some("line1\nline2"));

    // JS prompt dialog handling.
    mcp1.call_tool_json("browser_click", json!({ "profile_id": app_profile.id, "selector": "#dialog-btn" })).await;
    tokio::time::sleep(Duration::from_millis(250)).await;
    mcp1.call_tool_json("browser_handle_dialog", json!({
        "profile_id": app_profile.id, "accept": true, "prompt_text": "MIMIC-OK"
    })).await;
    let dlg = mcp1.call_tool_json("browser_eval", json!({
        "profile_id": app_profile.id, "expression": "window.__dialogResult"
    })).await;
    assert_eq!(dlg["value"].as_str(), Some("MIMIC-OK"));

    // Closing MCP stdin EOF must exit cleanly while keeping Process A's window alive!
    mcp1.close_and_wait().await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(pid_alive(app_pid), "Process A browser died when MCP client closed stdin EOF");

    // Process B2 tests custom fingerprint create_profile + SIGTERM clean shutdown.
    let mut mcp2 = McpClient::spawn(&mcp_bin, temp.path(), &browser.binary_path);
    mcp2.init().await;
    let custom = mcp2.call_tool_json("create_profile", json!({
        "name": "MCP Custom FP", "browser": "Chrome", "os": "Linux",
        "timezone": "Europe/Berlin", "locale": "de-DE", "webrtc": "Disabled"
    })).await;
    assert_eq!(custom["fingerprint"]["timezone"].as_str(), Some("Europe/Berlin"));
    assert_eq!(custom["fingerprint"]["locale"].as_str(), Some("de-DE"));
    assert_eq!(custom["fingerprint"]["webrtc"].as_str(), Some("Disabled"));
    let mcp_prof_id = custom["id"].as_str().unwrap().to_string();

    let mcp_launched = mcp2.call_tool_json("launch_profile", json!({ "profile_id": mcp_prof_id })).await;
    let mcp_pid = mcp_launched["pid"].as_u64().unwrap() as u32;
    assert_eq!(mcp_launched["attached"].as_bool(), Some(false));
    assert_ne!(mcp_pid, app_pid);

    let reattach = mcp2.call_tool_json("launch_profile", json!({ "profile_id": app_profile.id })).await;
    assert_eq!(reattach["attached"].as_bool(), Some(true));

    // SIGTERM stops MCP-owned browser window, NEVER touches Process A's window!
    mcp2.send_sigterm_and_wait().await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(!pid_alive(mcp_pid), "MCP-owned browser pid {mcp_pid} still alive after SIGTERM");
    assert!(pid_alive(app_pid), "Process A browser pid {app_pid} was killed by MCP SIGTERM");

    // Process A stops its own window cleanly.
    assert!(app_launcher.stop_profile(&app_profile.id).await.unwrap());
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!pid_alive(app_pid), "Process A browser pid {app_pid} still alive after stop_profile");
    assert_no_orphans(temp.path());
    println!("SHARED_AND_SMM_E2E_PASS app_pid={app_pid} mcp_pid={mcp_pid} cdp_port={app_cdp}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires compiled mimic-mcp binary and installed Mimic Browser.app"]
async fn keepass_kdbx_vault_and_browser_autofill_bridge() {
    let runtime = RuntimeManager::new(AppDirs::default_data_root());
    let browser = runtime.managed_binary().expect("Mimic Browser.app must be installed");
    let mcp_bin = resolve_mcp_binary();
    let temp = TempDir::new().unwrap();
    let origin = spawn_html_router(vec![
        ("/step1", STEP1_EMAIL_HTML), ("/step2", STEP2_PASS_HTML),
        ("/dashboard", DASHBOARD_HTML), ("/login", LOGIN_UPDATE_HTML),
    ]).await;

    // Create real .kdbx file and verify KDBX 3.1 magic header + bridge token auth.
    let vault_path = AppDirs::default_vault_path(temp.path());
    let vault = VaultManager::new(vault_path.clone());
    let st = vault.create_vault("MasterPass!2026").unwrap();
    assert!(st.exists && st.unlocked);
    assert!(fs::read(&vault_path).unwrap().starts_with(&KDBX_MAGIC), "missing KDBX 3.1 magic");

    let mut bridge = VaultBridgeServer::start(vault.clone()).await.unwrap();
    let (st_bad, _) = http_get_local(bridge.port(), "/v1/status", Some((VAULT_TOKEN_HEADER, "bad"))).await;
    assert_eq!(st_bad, 401);
    let (st_ok, _) = http_get_local(bridge.port(), "/v1/status", Some((VAULT_TOKEN_HEADER, bridge.token()))).await;
    assert_eq!(st_ok, 200);

    // Launch real Mimic Browser.app wired to VaultBridgeServer.
    let store = ProfileStore::open(&temp.path().join("mimic.db")).unwrap();
    let profile = Profile::new("Vault UX E2E Profile", TargetBrowser::Chrome, TargetOs::MacOs);
    store.create_profile(&profile).unwrap();
    let paths = ProfilePaths::for_profile(temp.path(), &profile.id).unwrap();
    let launcher = LaunchManager::new(temp.path().to_path_buf());
    let session = launcher.attach_or_launch_profile_with_binary_options(
        &profile, &paths, None, &browser,
        LaunchOptions {
            enable_cdp: true,
            vault_bridge: Some(VaultBridgeEndpoint {
                base_url: bridge.base_url().to_string(),
                token: bridge.token().to_string(),
            }),
        },
    ).await.expect("launch with vault bridge");

    let prefs: Value = serde_json::from_str(
        &fs::read_to_string(paths.browser_data_dir.join("Default/Preferences")).unwrap(),
    ).unwrap();
    assert_eq!(prefs["credentials_enable_service"], false);
    assert_eq!(prefs["credentials_enable_autosignin"], false);
    assert_eq!(prefs["profile"]["password_manager_enabled"], false);

    let mut mcp = McpClient::spawn(&mcp_bin, temp.path(), &browser.binary_path);
    mcp.init().await;
    mcp.call_tool_json("launch_profile", json!({ "profile_id": profile.id })).await;

    let pid = profile.id.as_str();

    // (a) 2-step login across redirect -> save bubble on /dashboard -> encrypted .kdbx persistence.
    mcp.call_tool_json("browser_navigate", json!({ "profile_id": pid, "url": format!("{origin}/step1") })).await;
    tokio::time::sleep(Duration::from_millis(250)).await;
    mcp.call_tool_json("browser_type", json!({ "profile_id": pid, "selector": "#email", "text": "smm@example.test", "clear": true })).await;
    tokio::time::sleep(Duration::from_millis(250)).await;
    mcp.call_tool_json("browser_click", json!({ "profile_id": pid, "selector": "#next-btn" })).await;
    let p2 = poll_eval(&mut mcp, pid, "location.pathname", 20, |v| v.as_str() == Some("/step2")).await;
    assert_eq!(p2.as_str(), Some("/step2"));

    mcp.call_tool_json("browser_type", json!({ "profile_id": pid, "selector": "#step2-pass", "text": "SuperPass!2026", "clear": true })).await;
    mcp.call_tool_json("browser_click", json!({ "profile_id": pid, "selector": "#signin-btn" })).await;
    let dash = poll_eval(&mut mcp, pid, "location.pathname", 20, |v| v.as_str() == Some("/dashboard")).await;
    assert_eq!(dash.as_str(), Some("/dashboard"));

    let save_bar = poll_eval(&mut mcp, pid, PROBE_SAVE_BAR_JS, 25, |v| !v.is_null()).await;
    assert!(save_bar["title"].as_str().unwrap_or("").contains("Сохранить пароль"), "save bar missing on /dashboard: {save_bar}");
    assert_eq!(save_bar["username"].as_str(), Some("smm@example.test"));
    assert_eq!(save_bar["password"].as_str(), Some("SuperPass!2026"));
    let clicked = mcp.call_tool_json("browser_eval", json!({ "profile_id": pid, "expression": CLICK_SAVE_BAR_JS })).await;
    assert_eq!(clicked["value"].as_bool(), Some(true));
    let saved = wait_kdbx_entry(&vault_path, "MasterPass!2026", "smm@example.test", "SuperPass!2026").await;
    assert_eq!(saved.len(), 1);

    // (b) On-demand autofill via inline key badge + picker on /login.
    mcp.call_tool_json("browser_navigate", json!({ "profile_id": pid, "url": format!("{origin}/login") })).await;
    let key_clicked = poll_eval(&mut mcp, pid, CLICK_KEY_BTN_JS, 25, |v| v.as_bool() == Some(true)).await;
    assert_eq!(key_clicked.as_bool(), Some(true), "inline key button did not render");
    let picker = poll_eval(&mut mcp, pid, PROBE_DROPDOWN_JS, 20, |v| v.as_str().unwrap_or("").contains("smm@example.test")).await;
    let picker_txt = picker.as_str().unwrap_or("");
    assert!(picker_txt.contains("Mimic Пароли") && picker_txt.contains("smm@example.test"), "picker missing entry: {picker_txt}");
    let filled = mcp.call_tool_json("browser_eval", json!({ "profile_id": pid, "expression": CLICK_DROPDOWN_ITEM_JS })).await;
    assert_eq!(filled["value"]["user"].as_str(), Some("smm@example.test"));
    assert_eq!(filled["value"]["pass"].as_str(), Some("SuperPass!2026"));

    // (c) Password update detection -> updates existing .kdbx entry without duplicating.
    mcp.call_tool_json("browser_type", json!({ "profile_id": pid, "selector": "#pass", "text": "NewPass!2027", "clear": true })).await;
    mcp.call_tool_json("browser_click", json!({ "profile_id": pid, "selector": "#login-submit" })).await;
    let upd_bar = poll_eval(&mut mcp, pid, PROBE_SAVE_BAR_JS, 25, |v| v["title"].as_str().unwrap_or("").contains("Обновить пароль")).await;
    assert!(upd_bar["title"].as_str().unwrap_or("").contains("Обновить пароль"), "update bar missing: {upd_bar}");
    assert_eq!(upd_bar["username"].as_str(), Some("smm@example.test"));
    assert_eq!(upd_bar["password"].as_str(), Some("NewPass!2027"));
    let upd_click = mcp.call_tool_json("browser_eval", json!({ "profile_id": pid, "expression": CLICK_SAVE_BAR_JS })).await;
    assert_eq!(upd_click["value"].as_bool(), Some(true));
    let updated = wait_kdbx_entry(&vault_path, "MasterPass!2026", "smm@example.test", "NewPass!2027").await;
    assert_eq!(updated.len(), 1, "expected in-place update without duplicate entry");

    // (d) Lock/unlock bridge endpoints (403/200), /v1/entries search, and inline Shadow DOM unlock.
    verify_bridge_lock_unlock_and_search(bridge.port(), bridge.token(), "MasterPass!2026", "smm@example.test", "NewPass!2027").await;
    let (st_lk, _) = http_post_json_local(bridge.port(), "/v1/lock", Some((VAULT_TOKEN_HEADER, bridge.token())), &json!({})).await;
    assert_eq!(st_lk, 200);
    let _ = poll_eval(&mut mcp, pid, CLICK_KEY_BTN_JS, 20, |v| v.as_bool() == Some(true)).await;
    let locked_ui = poll_eval(&mut mcp, pid, PROBE_DROPDOWN_JS, 20, |v| v.as_str().unwrap_or("").contains("Разблокировать")).await;
    assert!(locked_ui.as_str().unwrap_or("").contains("Разблокировать"), "locked picker missing unlock form: {locked_ui}");
    let unlock_click = mcp.call_tool_json("browser_eval", json!({ "profile_id": pid, "expression": INLINE_UNLOCK_JS })).await;
    assert_eq!(unlock_click["value"].as_bool(), Some(true));
    let unlocked_ui = poll_eval(&mut mcp, pid, PROBE_DROPDOWN_JS, 25, |v| v.as_str().unwrap_or("").contains("smm@example.test")).await;
    assert!(unlocked_ui.as_str().unwrap_or("").contains("smm@example.test"), "inline unlock did not load entries: {unlocked_ui}");

    mcp.close_and_wait().await;
    assert!(launcher.stop_profile(&profile.id).await.unwrap());
    bridge.shutdown();
    vault.lock();
    assert!(matches!(vault.list_entries(None, None), Err(VaultError::Locked)));
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!pid_alive(session.pid));
    assert_no_orphans(temp.path());
    println!("VAULT_KDBX_AUTOFILL_E2E_PASS pid={} bridge_port={}", session.pid, bridge.port());
}
