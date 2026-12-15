use chrono::Utc;
use mimic_core::{AppDirs, Profile, ProfilePaths, TargetBrowser, TargetOs};
use mimic_launcher::{LaunchManager, LaunchOptions, RuntimeManager, VaultBridgeEndpoint};
use mimic_store::ProfileStore;
use mimic_tests::mcp_harness::{
    IFRAME_HTML, LOGIN_HTML, McpClient, SMM_PAGE_HTML, assert_no_orphans, http_get_local,
    pid_alive, resolve_mcp_binary, spawn_html_router,
};
use mimic_vault::{KDBX_MAGIC, VAULT_TOKEN_HEADER, VaultBridgeServer, VaultEntry, VaultError, VaultManager};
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
    let login_origin = spawn_html_router(vec![("/login", LOGIN_HTML)]).await;
    let login_url = format!("{login_origin}/login");

    // Create real .kdbx file and verify KDBX 3.1 magic header + encryption.
    let vault_path = AppDirs::default_vault_path(temp.path());
    let vault = VaultManager::new(vault_path.clone());
    let st = vault.create_vault("MasterPass!2026").unwrap();
    assert!(st.exists && st.unlocked);
    let raw_bytes = fs::read(&vault_path).unwrap();
    assert!(raw_bytes.starts_with(&KDBX_MAGIC), "missing KDBX 3.1 magic bytes");

    let secret_pw = "SuperSecretPass!99";
    vault.save_entry(VaultEntry {
        id: String::new(),
        title: "Local Login".into(),
        url: login_url.clone(),
        username: "alice@mimic.test".into(),
        password: secret_pw.into(),
        notes: "e2e".into(),
        profile_id: None,
        updated_at: Utc::now(),
    }).unwrap();
    let raw_after = fs::read(&vault_path).unwrap();
    assert!(!raw_after.windows(secret_pw.len()).any(|w| w == secret_pw.as_bytes()), "plaintext password leaked in .kdbx");

    // Start VaultBridgeServer and verify token auth (401 on wrong token, 200 on valid).
    let mut bridge = VaultBridgeServer::start(vault.clone()).await.unwrap();
    let (status_bad, _) = http_get_local(bridge.port(), "/v1/status", Some((VAULT_TOKEN_HEADER, "wrong-token"))).await;
    assert_eq!(status_bad, 401, "expected 401 for wrong bridge token");
    let (status_ok, body_ok) = http_get_local(bridge.port(), "/v1/status", Some((VAULT_TOKEN_HEADER, bridge.token()))).await;
    assert_eq!(status_ok, 200, "expected 200 for valid bridge token: {body_ok}");

    // Launch real Mimic Browser.app wired to VaultBridgeServer.
    let store = ProfileStore::open(&temp.path().join("mimic.db")).unwrap();
    let profile = Profile::new("Vault Autofill Profile", TargetBrowser::Chrome, TargetOs::MacOs);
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
                    base_url: bridge.base_url().to_string(),
                    token: bridge.token().to_string(),
                }),
            },
        )
        .await
        .expect("launch with vault bridge");

    // Verify Chromium built-in password manager & macOS Keychain prompts are disabled.
    let prefs: Value = serde_json::from_str(
        &fs::read_to_string(paths.browser_data_dir.join("Default/Preferences")).unwrap(),
    ).unwrap();
    assert_eq!(prefs["credentials_enable_service"], false);
    assert_eq!(prefs["credentials_enable_autosignin"], false);
    assert_eq!(prefs["profile"]["password_manager_enabled"], false);

    // Attach mimic-mcp, navigate to login form, trigger Shadow DOM dropdown & autofill.
    let mut mcp = McpClient::spawn(&mcp_bin, temp.path(), &browser.binary_path);
    mcp.init().await;
    mcp.call_tool_json("launch_profile", json!({ "profile_id": profile.id })).await;
    mcp.call_tool_json("browser_navigate", json!({ "profile_id": profile.id, "url": login_url })).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    mcp.call_tool_json("browser_click", json!({ "profile_id": profile.id, "selector": "#pass" })).await;

    let mut dropdown_text = String::new();
    for _ in 0..20 {
        let probe = mcp.call_tool_json("browser_eval", json!({
            "profile_id": profile.id,
            "expression": "(() => { const h = document.querySelector('[data-mimic-vault-ui=\"dropdown\"]'); return h && h.shadowRoot ? h.shadowRoot.textContent : ''; })()"
        })).await;
        dropdown_text = probe["value"].as_str().unwrap_or("").to_string();
        if dropdown_text.contains("alice@mimic.test") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
    assert!(dropdown_text.contains("Mimic Пароли"), "Shadow DOM header missing: {dropdown_text}");
    assert!(dropdown_text.contains("alice@mimic.test"), "Shadow DOM entry missing: {dropdown_text}");

    let filled = mcp.call_tool_json("browser_eval", json!({
        "profile_id": profile.id,
        "expression": "(() => { const h = document.querySelector('[data-mimic-vault-ui=\"dropdown\"]'); const item = h.shadowRoot.querySelector('.item'); item.dispatchEvent(new MouseEvent('mousedown', { bubbles: true, cancelable: true })); return { user: document.getElementById('user').value, pass: document.getElementById('pass').value }; })()"
    })).await;
    assert_eq!(filled["value"]["user"].as_str(), Some("alice@mimic.test"));
    assert_eq!(filled["value"]["pass"].as_str(), Some(secret_pw));

    mcp.close_and_wait().await;
    assert!(launcher.stop_profile(&profile.id).await.unwrap());
    bridge.shutdown();

    // Verify lock, wrong-password rejection, and re-unlock persistence across VaultManager instances.
    vault.lock();
    assert!(matches!(vault.list_entries(None, None), Err(VaultError::Locked)));
    let reloaded = VaultManager::new(vault_path);
    assert!(matches!(reloaded.unlock("wrong-pass"), Err(VaultError::InvalidPassword)));
    let unlocked = reloaded.unlock("MasterPass!2026").unwrap();
    assert_eq!(unlocked.entry_count, 1);
    let entries = reloaded.list_entries(None, None).unwrap();
    assert_eq!(entries[0].username, "alice@mimic.test");
    assert_eq!(entries[0].password, secret_pw);

    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!pid_alive(session.pid));
    assert_no_orphans(temp.path());
    println!("VAULT_KDBX_AUTOFILL_E2E_PASS pid={} bridge_port={}", session.pid, bridge.port());
}
