use bytes::Bytes;
use http::{HeaderValue, Request, Response, StatusCode, header::CONTENT_TYPE};
use http_body_util::Full;
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper_util::rt::TokioIo;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::convert::Infallible;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::process::{Child, ChildStdin, ChildStdout};

pub const SMM_PAGE_HTML: &str = r#"<!doctype html>
<html><head><meta charset="utf-8"><title>Mimic Shared SMM</title></head><body>
  <h1>Mimic Shared Window</h1>
  <input id="file-input" type="file" />
  <div id="shadow-host"></div>
  <iframe id="inner-frame" src="/iframe" style="width:260px;height:80px;border:1px solid #ccc"></iframe>
  <textarea id="key-box">stale text</textarea>
  <button id="dialog-btn" type="button">Ask</button>
  <script>
    window.__shadowClicks = 0; window.__dialogResult = null;
    const sh = document.getElementById('shadow-host').attachShadow({ mode: 'open' });
    sh.innerHTML = '<button id="shadow-btn" type="button">Shadow Action</button>';
    sh.getElementById('shadow-btn').addEventListener('click', () => { window.__shadowClicks += 1; });
    document.getElementById('dialog-btn').addEventListener('click', () => {
      setTimeout(() => { window.__dialogResult = window.prompt('Code?'); }, 60);
    });
  </script>
</body></html>"#;

pub const IFRAME_HTML: &str = r#"<!doctype html>
<html><body>
  <button id="iframe-btn" type="button" onclick="window.parent.__iframeClicks = (window.parent.__iframeClicks || 0) + 1;">Iframe Action</button>
</body></html>"#;

pub const LOGIN_HTML: &str = r#"<!doctype html>
<html><head><meta charset="utf-8"><title>Mimic Vault Login</title></head><body>
  <form id="login-form" onsubmit="return false;">
    <input id="user" name="user" type="text" placeholder="Username" />
    <input id="pass" name="pass" type="password" placeholder="Password" />
    <button type="submit">Sign In</button>
  </form>
</body></html>"#;

pub fn resolve_mcp_binary() -> PathBuf {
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

pub fn pid_alive(pid: u32) -> bool {
    Command::new("ps")
        .args(["-p", &pid.to_string(), "-o", "pid="])
        .output()
        .map(|o| !String::from_utf8_lossy(&o.stdout).trim().is_empty())
        .unwrap_or(false)
}

pub fn assert_no_orphans(data_dir: &Path) {
    let mut last = String::new();
    for _ in 0..20 {
        let orphans = Command::new("pgrep")
            .args(["-f", data_dir.to_str().unwrap()])
            .output()
            .unwrap();
        last = String::from_utf8_lossy(&orphans.stdout).trim().to_string();
        if last.is_empty() {
            return;
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    panic!("orphaned browser processes found: {last}");
}

pub async fn spawn_html_router(routes: Vec<(&'static str, &'static str)>) -> String {
    let table: Arc<HashMap<&'static str, &'static str>> = Arc::new(routes.into_iter().collect());
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let table = Arc::clone(&table);
            tokio::spawn(async move {
                let svc = service_fn(move |req: Request<Incoming>| {
                    let table = Arc::clone(&table);
                    async move {
                        let path = req.uri().path();
                        let (status, body) = match table.get(path) {
                            Some(html) => (StatusCode::OK, *html),
                            None => (StatusCode::NOT_FOUND, "not found"),
                        };
                        let mut resp = Response::new(Full::new(Bytes::from_static(body.as_bytes())));
                        *resp.status_mut() = status;
                        resp.headers_mut().insert(
                            CONTENT_TYPE,
                            HeaderValue::from_static("text/html; charset=utf-8"),
                        );
                        Ok::<_, Infallible>(resp)
                    }
                });
                let _ = hyper::server::conn::http1::Builder::new()
                    .serve_connection(TokioIo::new(stream), svc)
                    .await;
            });
        }
    });
    format!("http://127.0.0.1:{port}")
}

pub async fn http_get_local(port: u16, path_and_query: &str, header: Option<(&str, &str)>) -> (u16, String) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await.expect("connect local server");
    let mut req = format!(
        "GET {path_and_query} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n"
    );
    if let Some((k, v)) = header {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");
    stream.write_all(req.as_bytes()).await.unwrap();
    let mut raw = String::new();
    stream.read_to_string(&mut raw).await.unwrap();
    let status = raw
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    let body = raw.split_once("\r\n\r\n").map(|(_, b)| b.to_string()).unwrap_or_default();
    (status, body)
}

pub struct McpClient {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: BufReader<ChildStdout>,
    next_id: u64,
}

impl McpClient {
    pub fn spawn(mcp_bin: &Path, data_dir: &Path, browser_bin: &Path) -> Self {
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

    pub fn pid(&self) -> u32 {
        self.child.id().expect("mcp child pid")
    }

    pub async fn init(&mut self) {
        let init = self.request("initialize", json!({
            "protocolVersion": "2024-11-05",
            "capabilities": {},
            "clientInfo": { "name": "shared-vault-e2e", "version": "0.1.0" }
        })).await;
        assert_eq!(init["serverInfo"]["name"].as_str(), Some("mimic-mcp"));
        self.send_line(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized", "params": {} })).await;
    }

    async fn send_line(&mut self, msg: &Value) {
        let stdin = self.stdin.as_mut().expect("stdin still open");
        let line = format!("{}\n", serde_json::to_string(msg).unwrap());
        stdin.write_all(line.as_bytes()).await.unwrap();
        stdin.flush().await.unwrap();
    }

    pub async fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        self.send_line(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })).await;
        let mut line = String::new();
        let n = tokio::time::timeout(Duration::from_secs(30), self.stdout.read_line(&mut line))
            .await
            .unwrap_or_else(|_| panic!("timeout waiting for MCP response on {method} {params}"))
            .expect("read MCP stdout line");
        assert!(n > 0, "unexpected EOF from mimic-mcp on method {method}");
        let resp: Value = serde_json::from_str(line.trim()).expect("valid JSON-RPC response");
        assert_eq!(resp["id"].as_u64(), Some(id), "mismatched JSON-RPC id: {resp}");
        assert!(resp.get("error").is_none(), "JSON-RPC error for {method}: {resp}");
        resp["result"].clone()
    }

    pub async fn call_tool_json(&mut self, name: &str, arguments: Value) -> Value {
        let res = self.request("tools/call", json!({ "name": name, "arguments": arguments })).await;
        assert_eq!(res["isError"].as_bool(), Some(false), "tool {name} returned error: {res}");
        let text = res["content"][0]["text"].as_str().expect("tool text content");
        serde_json::from_str(text).expect("tool JSON payload")
    }

    pub async fn close_and_wait(mut self) {
        drop(self.stdin.take());
        let status = tokio::time::timeout(Duration::from_secs(15), self.child.wait())
            .await
            .expect("timeout waiting for mimic-mcp exit")
            .expect("wait mimic-mcp");
        assert!(status.success(), "mimic-mcp exited non-zero: {status}");
    }

    pub async fn send_sigterm_and_wait(mut self) {
        let pid = self.pid();
        let kill_status = Command::new("kill")
            .args(["-TERM", &pid.to_string()])
            .status()
            .expect("send SIGTERM to mimic-mcp");
        assert!(kill_status.success(), "kill -TERM {pid} failed");
        let status = tokio::time::timeout(Duration::from_secs(15), self.child.wait())
            .await
            .expect("timeout waiting for mimic-mcp SIGTERM exit")
            .expect("wait mimic-mcp");
        assert!(status.success(), "mimic-mcp exited non-zero on SIGTERM: {status}");
    }
}
