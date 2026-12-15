use crate::protocol::{ERR_METHOD_NOT_FOUND, ERR_PARSE, PROTOCOL_VERSION};
use crate::server::{McpContext, McpServer};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, duplex};

fn make_server() -> (TempDir, McpServer) {
    let dir = TempDir::new().expect("tempdir");
    let ctx = McpContext::open(dir.path().to_path_buf()).expect("open ctx");
    (dir, McpServer::new(ctx))
}

async fn send_rpc(server: &McpServer, req: Value) -> Value {
    let line = serde_json::to_string(&req).expect("serialize");
    let reply = server
        .handle_line(&line)
        .await
        .expect("expected json-rpc response");
    serde_json::from_str(&reply).expect("parse response")
}

fn parse_tool_json(resp: &Value) -> Value {
    assert_eq!(resp["result"]["isError"], false, "unexpected tool error: {resp}");
    let text = resp["result"]["content"][0]["text"]
        .as_str()
        .expect("tool text content");
    serde_json::from_str(text).expect("tool json payload")
}

#[tokio::test]
async fn mcp_protocol_stdio_round_trip() {
    let (_dir, server) = make_server();

    let (mut client_write, server_read) = duplex(16 * 1024);
    let (server_write, client_read) = duplex(16 * 1024);

    let serve_task = tokio::spawn(async move {
        server
            .serve_io(BufReader::new(server_read), server_write)
            .await
            .expect("serve_io");
    });

    let mut reader = BufReader::new(client_read);

    let init = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": { "protocolVersion": PROTOCOL_VERSION }
    });
    client_write
        .write_all(format!("{init}\n").as_bytes())
        .await
        .expect("write init");

    let mut line = String::new();
    reader.read_line(&mut line).await.expect("read init");
    let init_resp: Value = serde_json::from_str(&line).expect("parse init");
    assert_eq!(init_resp["id"], 1);
    assert_eq!(init_resp["result"]["protocolVersion"], PROTOCOL_VERSION);
    assert_eq!(init_resp["result"]["serverInfo"]["name"], "mimic-mcp");

    let notif = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
    let ping = json!({ "jsonrpc": "2.0", "id": 2, "method": "ping" });
    client_write
        .write_all(format!("{notif}\n{ping}\n").as_bytes())
        .await
        .expect("write notif+ping");

    line.clear();
    reader.read_line(&mut line).await.expect("read ping");
    let ping_resp: Value = serde_json::from_str(&line).expect("parse ping");
    assert_eq!(ping_resp["id"], 2);
    assert_eq!(ping_resp["result"], json!({}));

    let list_tools = json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/list" });
    client_write
        .write_all(format!("{list_tools}\n").as_bytes())
        .await
        .expect("write tools/list");

    line.clear();
    reader.read_line(&mut line).await.expect("read tools/list");
    let tools_resp: Value = serde_json::from_str(&line).expect("parse tools/list");
    let tools = tools_resp["result"]["tools"].as_array().expect("tools array");
    let names: Vec<&str> = tools
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    for expected in [
        "runtime_status",
        "list_profiles",
        "get_profile",
        "create_profile",
        "update_profile",
        "delete_profile",
        "launch_profile",
        "stop_profile",
        "list_proxies",
        "save_proxy",
        "check_proxy",
        "browser_tabs",
        "browser_new_tab",
        "browser_switch_tab",
        "browser_close_tab",
        "browser_navigate",
        "browser_history",
        "browser_snapshot",
        "browser_click",
        "browser_hover",
        "browser_type",
        "browser_select",
        "browser_press_key",
        "browser_scroll",
        "browser_wait_for",
        "browser_eval",
        "browser_screenshot",
        "browser_cookies_get",
        "browser_cookies_set",
    ] {
        assert!(names.contains(&expected), "missing tool {expected}");
    }

    drop(client_write);
    serve_task.await.expect("server shutdown cleanly on EOF");
}

#[tokio::test]
async fn profile_and_proxy_tools_crud_round_trip() {
    let (_dir, server) = make_server();

    let status_resp = send_rpc(
        &server,
        json!({
            "jsonrpc": "2.0",
            "id": 10,
            "method": "tools/call",
            "params": { "name": "runtime_status", "arguments": {} }
        }),
    )
    .await;
    let status = parse_tool_json(&status_resp);
    assert!(status.get("ready").and_then(Value::as_bool).is_some());

    let create_resp = send_rpc(
        &server,
        json!({
            "jsonrpc": "2.0",
            "id": 11,
            "method": "tools/call",
            "params": {
                "name": "create_profile",
                "arguments": {
                    "name": "QA Agent",
                    "browser": "Chrome",
                    "os": "Windows",
                    "proxy": "socks5://alice:secret@127.0.0.1:1080",
                    "folder": "Work",
                    "tags": ["qa", "automation"],
                    "notes": "mcp test profile"
                }
            }
        }),
    )
    .await;
    let created = parse_tool_json(&create_resp);
    let profile_id = created["id"].as_str().expect("profile id").to_string();
    assert_eq!(created["name"], "QA Agent");
    assert_eq!(created["proxy"]["protocol"], "Socks5");
    assert_eq!(created["proxy"]["port"], 1080);

    let list_resp = send_rpc(
        &server,
        json!({
            "jsonrpc": "2.0",
            "id": 12,
            "method": "tools/call",
            "params": {
                "name": "list_profiles",
                "arguments": { "query": "QA", "folder": "Work", "tag": "qa" }
            }
        }),
    )
    .await;
    let listed = parse_tool_json(&list_resp);
    assert_eq!(listed["total_matched"], 1);
    assert_eq!(listed["profiles"][0]["id"], profile_id);

    let update_resp = send_rpc(
        &server,
        json!({
            "jsonrpc": "2.0",
            "id": 13,
            "method": "tools/call",
            "params": {
                "name": "update_profile",
                "arguments": {
                    "profile_id": profile_id,
                    "name": "QA Agent Renamed",
                    "proxy": "direct",
                    "folder": null
                }
            }
        }),
    )
    .await;
    let updated = parse_tool_json(&update_resp);
    assert_eq!(updated["name"], "QA Agent Renamed");
    assert_eq!(updated["proxy"]["protocol"], "Direct");
    assert!(updated["folder"].is_null());

    let save_proxy_resp = send_rpc(
        &server,
        json!({
            "jsonrpc": "2.0",
            "id": 14,
            "method": "tools/call",
            "params": {
                "name": "save_proxy",
                "arguments": {
                    "proxy": "127.0.0.1:8080:user1:pass1",
                    "name": "Local HTTP"
                }
            }
        }),
    )
    .await;
    let saved_proxy = parse_tool_json(&save_proxy_resp);
    assert_eq!(saved_proxy["name"], "Local HTTP");
    assert_eq!(saved_proxy["config"]["port"], 8080);

    let list_proxies_resp = send_rpc(
        &server,
        json!({
            "jsonrpc": "2.0",
            "id": 15,
            "method": "tools/call",
            "params": { "name": "list_proxies", "arguments": {} }
        }),
    )
    .await;
    let proxies = parse_tool_json(&list_proxies_resp);
    assert_eq!(proxies["proxies"].as_array().expect("proxies").len(), 1);

    let del_resp = send_rpc(
        &server,
        json!({
            "jsonrpc": "2.0",
            "id": 16,
            "method": "tools/call",
            "params": {
                "name": "delete_profile",
                "arguments": { "profile_id": profile_id }
            }
        }),
    )
    .await;
    let deleted = parse_tool_json(&del_resp);
    assert_eq!(deleted["deleted"], true);
}

#[tokio::test]
async fn protocol_and_tool_errors_are_structured() {
    let (_dir, server) = make_server();

    let parse_err: Value = serde_json::from_str(
        &server.handle_line("{bad json").await.expect("parse err"),
    )
    .expect("json");
    assert_eq!(parse_err["error"]["code"], ERR_PARSE);

    let method_err = send_rpc(
        &server,
        json!({ "jsonrpc": "2.0", "id": 1, "method": "unknown/method" }),
    )
    .await;
    assert_eq!(method_err["error"]["code"], ERR_METHOD_NOT_FOUND);

    let not_running = send_rpc(
        &server,
        json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "browser_snapshot",
                "arguments": { "profile_id": "non-existent" }
            }
        }),
    )
    .await;
    assert_eq!(not_running["result"]["isError"], true);
}
