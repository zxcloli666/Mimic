use base64::Engine;
use bytes::Bytes;
use http::{HeaderValue, Request, Response, header::CONTENT_TYPE};
use http_body_util::Full;
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper_util::rt::TokioIo;
use mimic_core::AppDirs;
use mimic_launcher::RuntimeManager;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::convert::Infallible;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;
use tempfile::TempDir;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio::process::{Child, ChildStdin, ChildStdout};

const TEST_HTML: &str = r#"<!doctype html>
<html>
<head><meta charset="utf-8"><title>Mimic MCP Test</title></head>
<body>
  <h1>Mimic MCP Live Page</h1>
  <input id="name-input" type="text" placeholder="Enter name" />
  <button id="apply-btn" type="button">Apply</button>
  <p id="status">idle</p>
  <script>
    document.getElementById('apply-btn').addEventListener('click', () => {
      const val = document.getElementById('name-input').value;
      document.getElementById('status').textContent = 'Hello ' + val;
    });
  </script>
</body>
</html>"#;

const EXPECTED_TOOLS: &[&str] = &[
    "runtime_status", "list_profiles", "get_profile", "create_profile", "update_profile",
    "delete_profile", "launch_profile", "stop_profile", "list_proxies", "save_proxy",
    "check_proxy", "browser_tabs", "browser_new_tab", "browser_switch_tab", "browser_close_tab",
    "browser_navigate", "browser_history", "browser_snapshot", "browser_click", "browser_hover",
    "browser_type", "browser_select", "browser_press_key", "browser_scroll", "browser_wait_for",
    "browser_eval", "browser_screenshot", "browser_cookies_get", "browser_cookies_set",
    "browser_upload_file", "browser_handle_dialog",
    "vault_status", "vault_unlock", "vault_lock", "vault_list_entries", "vault_save_entry",
    "vault_generate_password",
];

async fn spawn_test_page_server() -> String {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            tokio::spawn(async move {
                let svc = service_fn(|_req: Request<Incoming>| async move {
                    let mut resp = Response::new(Full::new(Bytes::from_static(TEST_HTML.as_bytes())));
                    resp.headers_mut()
                        .insert(CONTENT_TYPE, HeaderValue::from_static("text/html; charset=utf-8"));
                    Ok::<_, Infallible>(resp)
                });
                let _ = hyper::server::conn::http1::Builder::new()
                    .serve_connection(TokioIo::new(stream), svc)
                    .await;
            });
        }
    });
    format!("http://127.0.0.1:{port}/")
}

fn resolve_mcp_binary() -> PathBuf {
    if let Ok(explicit) = std::env::var("MIMIC_MCP_BIN") {
        let path = PathBuf::from(explicit);
        assert!(path.exists(), "MIMIC_MCP_BIN does not exist: {}", path.display());
        return path;
    }
    let exe = std::env::current_exe().expect("current_exe");
    let target_profile_dir = exe.parent().and_then(|p| p.parent()).expect("target profile dir");
    let candidate = target_profile_dir.join("mimic-mcp");
    assert!(
        candidate.exists(),
        "compiled mimic-mcp binary not found at {}; run `cargo build --bin mimic-mcp` first",
        candidate.display()
    );
    candidate
}

struct McpClient {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: BufReader<ChildStdout>,
    next_id: u64,
}

impl McpClient {
    fn spawn(mcp_bin: &PathBuf, data_dir: &std::path::Path, browser_bin: &std::path::Path) -> Self {
        let mut cmd = tokio::process::Command::new(mcp_bin);
        cmd.env("MIMIC_DATA_DIR", data_dir)
            .env("MIMIC_MANAGED_BROWSER_BIN", browser_bin)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        let mut child = cmd.spawn().expect("spawn mimic-mcp");
        let stdin = child.stdin.take().expect("mcp stdin");
        let stdout = BufReader::new(child.stdout.take().expect("mcp stdout"));
        Self { child, stdin: Some(stdin), stdout, next_id: 1 }
    }

    async fn send_line(&mut self, msg: &Value) {
        let stdin = self.stdin.as_mut().expect("stdin still open");
        let line = format!("{}\n", serde_json::to_string(msg).unwrap());
        stdin.write_all(line.as_bytes()).await.unwrap();
        stdin.flush().await.unwrap();
    }

    async fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        self.send_line(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })).await;
        let mut line = String::new();
        let n = tokio::time::timeout(Duration::from_secs(30), self.stdout.read_line(&mut line))
            .await
            .expect("timeout waiting for MCP response")
            .expect("read MCP stdout line");
        assert!(n > 0, "unexpected EOF from mimic-mcp on method {method}");
        let resp: Value = serde_json::from_str(line.trim()).expect("valid JSON-RPC response");
        assert_eq!(resp["id"].as_u64(), Some(id), "mismatched JSON-RPC id: {resp}");
        assert!(resp.get("error").is_none(), "JSON-RPC error for {method}: {resp}");
        resp["result"].clone()
    }

    async fn notify(&mut self, method: &str, params: Value) {
        self.send_line(&json!({ "jsonrpc": "2.0", "method": method, "params": params })).await;
    }

    async fn call_tool(&mut self, name: &str, arguments: Value) -> Value {
        let res = self.request("tools/call", json!({ "name": name, "arguments": arguments })).await;
        assert_eq!(res["isError"].as_bool(), Some(false), "tool {name} returned error: {res}");
        res
    }

    async fn call_tool_json(&mut self, name: &str, arguments: Value) -> Value {
        let res = self.call_tool(name, arguments).await;
        let text = res["content"][0]["text"].as_str().expect("tool text content");
        serde_json::from_str(text).expect("tool JSON payload")
    }

    async fn close_and_wait(mut self) {
        drop(self.stdin.take());
        let status = tokio::time::timeout(Duration::from_secs(15), self.child.wait())
            .await
            .expect("timeout waiting for mimic-mcp exit")
            .expect("wait mimic-mcp");
        assert!(status.success(), "mimic-mcp exited non-zero: {status}");
    }
}

fn pid_alive(pid: u32) -> bool {
    Command::new("ps")
        .args(["-p", &pid.to_string(), "-o", "pid="])
        .output()
        .map(|o| !String::from_utf8_lossy(&o.stdout).trim().is_empty())
        .unwrap_or(false)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires compiled mimic-mcp binary and installed Mimic Browser.app"]
async fn mcp_live_e2e_profile_cdp_browser_and_cleanup() {
    let runtime = RuntimeManager::new(AppDirs::default_data_root());
    let browser = runtime.managed_binary().expect("Mimic Browser.app must be installed");
    let mcp_bin = resolve_mcp_binary();
    let temp_dir = TempDir::new().unwrap();
    let page_url = spawn_test_page_server().await;

    let mut client = McpClient::spawn(&mcp_bin, temp_dir.path(), &browser.binary_path);

    let init = client.request("initialize", json!({
        "protocolVersion": "2024-11-05",
        "capabilities": {},
        "clientInfo": { "name": "mcp-live-e2e", "version": "0.1.0" }
    })).await;
    assert_eq!(init["serverInfo"]["name"].as_str(), Some("mimic-mcp"));
    client.notify("notifications/initialized", json!({})).await;

    let tools_res = client.request("tools/list", json!({})).await;
    let tool_names: HashSet<String> = tools_res["tools"]
        .as_array()
        .expect("tools array")
        .iter()
        .filter_map(|t| t["name"].as_str().map(str::to_string))
        .collect();
    for expected in EXPECTED_TOOLS {
        assert!(tool_names.contains(*expected), "missing MCP tool: {expected}");
    }

    let created = client.call_tool_json("create_profile", json!({
        "name": "MCP Live E2E", "browser": "Chrome", "os": "Windows"
    })).await;
    let profile_id = created["id"].as_str().expect("profile id").to_string();

    let launched = client.call_tool_json("launch_profile", json!({ "profile_id": profile_id })).await;
    let pid = launched["pid"].as_u64().expect("browser pid") as u32;
    let cdp_port = launched["cdp_port"].as_u64().expect("cdp_port") as u16;
    assert!(pid > 0 && cdp_port > 0);

    client.call_tool_json("browser_navigate", json!({ "profile_id": profile_id, "url": page_url })).await;

    let snap = client.call_tool_json("browser_snapshot", json!({ "profile_id": profile_id })).await;
    assert!(snap["text"].as_str().unwrap_or("").contains("Mimic MCP Live Page"), "snapshot text: {snap}");
    let has_input = snap["inputs"].as_array().unwrap().iter().any(|i| i["selector"] == "#name-input");
    let has_btn = snap["buttons"].as_array().unwrap().iter().any(|b| b["selector"] == "#apply-btn");
    assert!(has_input && has_btn, "missing expected selectors in snapshot: {snap}");

    client.call_tool_json("browser_type", json!({
        "profile_id": profile_id, "selector": "#name-input", "text": "Mimic Agent", "clear": true
    })).await;
    client.call_tool_json("browser_click", json!({ "profile_id": profile_id, "selector": "#apply-btn" })).await;

    let eval = client.call_tool_json("browser_eval", json!({
        "profile_id": profile_id,
        "expression": "({ status: document.getElementById('status').textContent, webdriver: navigator.webdriver, platform: navigator.platform })"
    })).await;
    assert_eq!(eval["value"]["status"].as_str(), Some("Hello Mimic Agent"));
    assert_eq!(eval["value"]["webdriver"].as_bool(), Some(false));
    assert_eq!(eval["value"]["platform"].as_str(), Some("Win32"));

    let shot = client.call_tool("browser_screenshot", json!({ "profile_id": profile_id })).await;
    let img = &shot["content"][0];
    assert_eq!(img["type"].as_str(), Some("image"));
    assert_eq!(img["mimeType"].as_str(), Some("image/png"));
    let png = base64::engine::general_purpose::STANDARD
        .decode(img["data"].as_str().expect("base64 png"))
        .expect("decode png base64");
    assert!(png.len() > 100 && png.starts_with(b"\x89PNG\r\n\x1a\n"), "invalid PNG payload");

    let stopped = client.call_tool_json("stop_profile", json!({ "profile_id": profile_id })).await;
    assert_eq!(stopped["stopped"].as_bool(), Some(true));
    let deleted = client.call_tool_json("delete_profile", json!({ "profile_id": profile_id })).await;
    assert_eq!(deleted["deleted"].as_bool(), Some(true));

    client.close_and_wait().await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!pid_alive(pid), "browser pid {pid} still alive after MCP exit");
    let orphans = Command::new("pgrep").args(["-f", temp_dir.path().to_str().unwrap()]).output().unwrap();
    assert!(
        String::from_utf8_lossy(&orphans.stdout).trim().is_empty(),
        "orphaned browser processes found: {}",
        String::from_utf8_lossy(&orphans.stdout)
    );
    println!("MCP_LIVE_E2E_PASS tools={} pid={} cdp_port={} png_bytes={}", tool_names.len(), pid, cdp_port, png.len());
}
