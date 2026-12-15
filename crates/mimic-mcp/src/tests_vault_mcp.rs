use crate::cdp::keys::{MOD_CTRL, MOD_META, MOD_SHIFT, map_key_spec, parse_key_combo, shortcut_command};
use crate::server::{McpContext, McpServer};
use mimic_core::ProfileId;
use mimic_launcher::{SessionRecord, SessionRegistry};
use serde_json::{Value, json};
use tempfile::TempDir;

fn make_server() -> (TempDir, McpServer) {
    let dir = TempDir::new().expect("tempdir");
    let ctx = McpContext::open(dir.path().to_path_buf()).expect("open ctx");
    (dir, McpServer::new(ctx))
}

async fn call_tool(server: &McpServer, id: u64, name: &str, arguments: Value) -> Value {
    let req = json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "tools/call",
        "params": { "name": name, "arguments": arguments }
    });
    let reply = server
        .handle_line(&serde_json::to_string(&req).unwrap())
        .await
        .expect("rpc reply");
    serde_json::from_str(&reply).expect("parse reply")
}

fn ok_json(resp: &Value) -> Value {
    assert_eq!(resp["result"]["isError"], false, "unexpected tool error: {resp}");
    let text = resp["result"]["content"][0]["text"].as_str().expect("text");
    serde_json::from_str(text).expect("tool json")
}

#[tokio::test]
async fn new_tools_are_registered_and_vault_round_trip_works() {
    let (_dir, server) = make_server();

    let list_reply = server
        .handle_line(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#)
        .await
        .unwrap();
    let list_val: Value = serde_json::from_str(&list_reply).unwrap();
    let names: Vec<&str> = list_val["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    for expected in [
        "browser_upload_file",
        "browser_handle_dialog",
        "vault_status",
        "vault_unlock",
        "vault_lock",
        "vault_list_entries",
        "vault_save_entry",
        "vault_generate_password",
    ] {
        assert!(names.contains(&expected), "missing tool {expected}");
    }

    let st0 = ok_json(&call_tool(&server, 2, "vault_status", json!({})).await);
    assert_eq!(st0["exists"], false);
    assert_eq!(st0["unlocked"], false);

    let st1 = ok_json(
        &call_tool(
            &server,
            3,
            "vault_unlock",
            json!({ "master_password": "master-secret-42", "create_if_missing": true }),
        )
        .await,
    );
    assert_eq!(st1["exists"], true);
    assert_eq!(st1["unlocked"], true);

    let generated = ok_json(
        &call_tool(
            &server,
            4,
            "vault_generate_password",
            json!({ "length": 24, "include_symbols": true }),
        )
        .await,
    );
    assert_eq!(generated["password"].as_str().unwrap().len(), 24);

    let saved = ok_json(
        &call_tool(
            &server,
            5,
            "vault_save_entry",
            json!({
                "title": "GitHub",
                "url": "https://github.com/login",
                "username": "octocat",
                "password": generated["password"].as_str().unwrap(),
                "notes": "primary account",
                "profile_id": "prof-1"
            }),
        )
        .await,
    );
    assert!(!saved["id"].as_str().unwrap().is_empty());

    let listed = ok_json(
        &call_tool(
            &server,
            6,
            "vault_list_entries",
            json!({ "query": "github", "profile_id": "prof-1" }),
        )
        .await,
    );
    assert_eq!(listed["count"], 1);
    assert_eq!(listed["entries"][0]["username"], "octocat");

    let locked = ok_json(&call_tool(&server, 7, "vault_lock", json!({})).await);
    assert_eq!(locked["unlocked"], false);

    let locked_err = call_tool(&server, 8, "vault_list_entries", json!({})).await;
    assert_eq!(locked_err["result"]["isError"], true);

    let bad_pw = call_tool(
        &server,
        9,
        "vault_unlock",
        json!({ "master_password": "wrong" }),
    )
    .await;
    assert_eq!(bad_pw["result"]["isError"], true);

    let re_unlocked = ok_json(
        &call_tool(
            &server,
            10,
            "vault_unlock",
            json!({ "master_password": "master-secret-42" }),
        )
        .await,
    );
    assert_eq!(re_unlocked["unlocked"], true);
    assert_eq!(re_unlocked["entry_count"], 1);
}

#[tokio::test]
async fn create_and_update_profile_support_fine_grained_fingerprint() {
    let (_dir, server) = make_server();

    let created = ok_json(
        &call_tool(
            &server,
            1,
            "create_profile",
            json!({
                "name": "SMM Berlin",
                "browser": "Chrome",
                "os": "MacOs",
                "timezone": "Europe/Berlin",
                "locale": "de-DE",
                "screen_width": 1440,
                "screen_height": 900,
                "pixel_ratio": 2,
                "webrtc": "Disabled",
                "canvas_noise": "Off",
                "audio_noise": "Deterministic"
            }),
        )
        .await,
    );
    let pid = created["id"].as_str().unwrap().to_string();
    assert_eq!(created["fingerprint"]["timezone"], "Europe/Berlin");
    assert_eq!(created["fingerprint"]["locale"], "de-DE");
    assert!(
        created["fingerprint"]["accept_language"]
            .as_str()
            .unwrap()
            .starts_with("de-DE")
    );
    assert_eq!(created["fingerprint"]["screen"]["width"], 1440);
    assert_eq!(created["fingerprint"]["screen"]["height"], 900);
    assert_eq!(created["fingerprint"]["screen"]["pixel_ratio"], "2");
    assert_eq!(created["fingerprint"]["webrtc"], "Disabled");
    assert_eq!(created["fingerprint"]["canvas_noise"], "Off");
    assert_eq!(created["fingerprint"]["audio_noise"], "Deterministic");

    let updated = ok_json(
        &call_tool(
            &server,
            2,
            "update_profile",
            json!({
                "profile_id": pid,
                "timezone": "America/New_York",
                "accept_language": "en-US,en;q=0.9",
                "webrtc": "ProxyOnly"
            }),
        )
        .await,
    );
    assert_eq!(updated["fingerprint"]["timezone"], "America/New_York");
    assert_eq!(updated["fingerprint"]["accept_language"], "en-US,en;q=0.9");
    assert_eq!(updated["fingerprint"]["webrtc"], "ProxyOnly");
}

#[tokio::test]
async fn cross_process_session_attaches_and_survives_mcp_shutdown() {
    let (dir, server) = make_server();
    let created = ok_json(
        &call_tool(&server, 1, "create_profile", json!({ "name": "Shared" })).await,
    );
    let pid = created["id"].as_str().unwrap().to_string();

    let registry = SessionRegistry::new(dir.path().to_path_buf());
    let record = SessionRecord {
        profile_id: ProfileId::from(pid.as_str()),
        pid: std::process::id(),
        owner_pid: std::process::id().wrapping_add(1),
        proxy_port: 19991,
        cdp_port: Some(19222),
        runtime: mimic_launcher::RuntimeKind::ManagedChromium,
        binary_path: dir.path().join("fake-browser"),
        started_at: 1_700_000_000,
    };
    registry.write(&record).expect("write session record");

    let listed = ok_json(&call_tool(&server, 2, "list_profiles", json!({})).await);
    assert_eq!(listed["profiles"][0]["running"], true);
    assert_eq!(listed["profiles"][0]["cdp_port"], 19222);

    let launched = ok_json(
        &call_tool(&server, 3, "launch_profile", json!({ "profile_id": pid })).await,
    );
    assert_eq!(launched["attached"], true);
    assert_eq!(launched["cdp_port"], 19222);
    assert_eq!(launched["pid"], std::process::id());

    server.shutdown().await;
    assert!(
        registry.get_live(&ProfileId::from(pid.as_str())).is_some(),
        "external session must survive mcp shutdown"
    );
}

#[test]
fn key_combo_and_modifier_mapping() {
    let combo = parse_key_combo("Cmd+A", &[]).unwrap();
    assert_eq!(combo.base_key, "A");
    assert_eq!(combo.modifiers_mask, MOD_META);
    let (key, code, vk, text) = map_key_spec(&combo.base_key, combo.modifiers_mask);
    assert_eq!(key, "a");
    assert_eq!(code, "KeyA");
    assert_eq!(vk, 65);
    assert_eq!(text, None);
    assert_eq!(shortcut_command(&key, combo.modifiers_mask), Some("selectAll"));

    let combo2 = parse_key_combo("Ctrl+Shift+z", &[]).unwrap();
    assert_eq!(combo2.modifiers_mask, MOD_CTRL | MOD_SHIFT);
    assert_eq!(shortcut_command("Z", combo2.modifiers_mask), Some("redo"));

    let combo3 = parse_key_combo("Enter", &["Shift".to_string()]).unwrap();
    assert_eq!(combo3.modifiers_mask, MOD_SHIFT);
    let (k3, _, _, t3) = map_key_spec(&combo3.base_key, combo3.modifiers_mask);
    assert_eq!(k3, "Enter");
    assert_eq!(t3.as_deref(), Some("\r"));
}

#[tokio::test]
async fn ensure_vault_bridge_starts_and_syncs_extensions() {
    let (dir, server) = make_server();
    let ext_dir = dir.path().join("profiles/p-mcp/extension");
    std::fs::create_dir_all(&ext_dir).unwrap();

    let ep = server.context().ensure_vault_bridge().await.expect("bridge started");
    assert!(ep.base_url.starts_with("http://127.0.0.1:"));
    let cfg: Value = serde_json::from_str(
        &std::fs::read_to_string(ext_dir.join("vault_bridge.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(cfg["base_url"], ep.base_url);
    assert_eq!(cfg["token"], ep.token);

    let ep2 = server.context().ensure_vault_bridge().await.expect("bridge reused");
    assert_eq!(ep2, ep);

    server.shutdown().await;
    assert!(mimic_vault::VaultBridgeServer::read_live_endpoint(&dir.path().join("vault")).is_none());
}
