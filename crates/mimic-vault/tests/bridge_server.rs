use bytes::Bytes;
use chrono::Utc;
use http::{Method, Request, StatusCode};
use http_body_util::{BodyExt, Full};
use hyper::client::conn::http1;
use hyper_util::rt::TokioIo;
use mimic_vault::{VAULT_TOKEN_HEADER, VaultBridgeServer, VaultEntry, VaultManager};
use serde_json::Value;
use tempfile::TempDir;
use tokio::net::TcpStream;

async fn send_http(
    port: u16,
    method: Method,
    path_and_query: &str,
    token: Option<&str>,
    body: Option<String>,
) -> (StatusCode, Value) {
    let stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let io = TokioIo::new(stream);
    let (mut sender, conn) = http1::handshake(io).await.unwrap();
    tokio::spawn(async move {
        let _ = conn.await;
    });

    let mut builder = Request::builder()
        .method(method)
        .uri(path_and_query)
        .header("host", format!("127.0.0.1:{port}"));
    if let Some(tok) = token {
        builder = builder.header(VAULT_TOKEN_HEADER, tok);
    }
    let payload = if let Some(b) = body {
        builder = builder.header("content-type", "application/json");
        Bytes::from(b)
    } else {
        Bytes::new()
    };

    let req = builder.body(Full::new(payload)).unwrap();
    let resp = sender.send_request(req).await.unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let json: Value = serde_json::from_slice(&bytes).unwrap();
    (status, json)
}

#[tokio::test]
async fn vault_bridge_enforces_token_and_serves_endpoints() {
    let dir = TempDir::new().unwrap();
    let mgr = VaultManager::new(dir.path().join("mimic.kdbx"));
    mgr.create_vault("BridgeMaster!77").unwrap();
    mgr.save_entry(VaultEntry {
        id: String::new(),
        title: "Local App".into(),
        url: "http://127.0.0.1:9000/login".into(),
        username: "admin".into(),
        password: "bridge-secret-password".into(),
        notes: String::new(),
        profile_id: Some("p-bridge".into()),
        updated_at: Utc::now(),
    })
    .unwrap();

    let mut server = VaultBridgeServer::start(mgr.clone()).await.unwrap();
    let port = server.port();
    let token = server.token().to_string();
    assert_eq!(token.len(), 64);
    assert!(server.base_url().starts_with("http://127.0.0.1:"));

    let (st_no_tok, _) = send_http(port, Method::GET, "/v1/status", None, None).await;
    assert_eq!(st_no_tok, StatusCode::UNAUTHORIZED);

    let (st_bad_tok, _) =
        send_http(port, Method::GET, "/v1/status", Some("wrong-token"), None).await;
    assert_eq!(st_bad_tok, StatusCode::UNAUTHORIZED);

    let (st_ok, body_status) = send_http(port, Method::GET, "/v1/status", Some(&token), None).await;
    assert_eq!(st_ok, StatusCode::OK);
    assert_eq!(body_status["unlocked"], true);
    assert_eq!(body_status["entry_count"], 1);

    let (st_match, body_match) = send_http(
        port,
        Method::GET,
        "/v1/match?url=http%3A%2F%2F127.0.0.1%3A9000%2Fsignin&profile_id=p-bridge",
        Some(&token),
        None,
    )
    .await;
    assert_eq!(st_match, StatusCode::OK);
    assert_eq!(body_match["unlocked"], true);
    assert_eq!(body_match["entries"].as_array().unwrap().len(), 1);
    assert_eq!(body_match["entries"][0]["username"], "admin");
    assert_eq!(body_match["entries"][0]["password"], "bridge-secret-password");

    let save_body = serde_json::json!({
        "title": "Example Site",
        "url": "https://app.example.com/login",
        "username": "user@example.com",
        "password": "SavedViaBridge!99",
        "profile_id": "p-bridge"
    })
    .to_string();
    let (st_save, body_save) =
        send_http(port, Method::POST, "/v1/save", Some(&token), Some(save_body)).await;
    assert_eq!(st_save, StatusCode::OK);
    assert_eq!(body_save["ok"], true);
    assert!(!body_save["id"].as_str().unwrap().is_empty());

    let (st_gen, body_gen) = send_http(
        port,
        Method::GET,
        "/v1/generate?length=24&symbols=false",
        Some(&token),
        None,
    )
    .await;
    assert_eq!(st_gen, StatusCode::OK);
    let generated = body_gen["password"].as_str().unwrap();
    assert_eq!(generated.len(), 24);
    assert!(generated.chars().all(|c| c.is_ascii_alphanumeric()));

    mgr.lock();
    let (st_locked_match, body_locked) = send_http(
        port,
        Method::GET,
        "/v1/match?url=https%3A%2F%2Fexample.com",
        Some(&token),
        None,
    )
    .await;
    assert_eq!(st_locked_match, StatusCode::OK);
    assert_eq!(body_locked["unlocked"], false);
    assert!(body_locked["entries"].as_array().unwrap().is_empty());

    let (st_locked_save, _) = send_http(
        port,
        Method::POST,
        "/v1/save",
        Some(&token),
        Some(r#"{"url":"https://a.com","username":"u","password":"p"}"#.into()),
    )
    .await;
    assert_eq!(st_locked_save, StatusCode::LOCKED);

    mgr.unlock("BridgeMaster!77").unwrap();
    let persisted = mgr.match_url("https://example.com", Some("p-bridge")).unwrap();
    assert_eq!(persisted.len(), 1);
    assert_eq!(persisted[0].password, "SavedViaBridge!99");

    server.shutdown();
}

#[tokio::test]
async fn bridge_start_and_restart_syncs_vault_bridge_json_across_profile_extensions() {
    let dir = TempDir::new().unwrap();
    let ext1 = dir.path().join("profiles/prof-a/extension");
    let ext2 = dir.path().join("profiles/prof-b/extension");
    std::fs::create_dir_all(&ext1).unwrap();
    std::fs::create_dir_all(&ext2).unwrap();

    let vault_dir = dir.path().join("vault");
    let mgr = VaultManager::new(vault_dir.join("mimic.kdbx"));

    let mut srv1 = VaultBridgeServer::start(mgr.clone()).await.unwrap();
    let url1 = srv1.base_url().to_string();
    let tok1 = srv1.token().to_string();

    for ext in [&ext1, &ext2] {
        let cfg: Value = serde_json::from_str(
            &std::fs::read_to_string(ext.join("vault_bridge.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(cfg["base_url"], url1);
        assert_eq!(cfg["token"], tok1);
    }

    srv1.shutdown();
    let mut srv2 = VaultBridgeServer::start(mgr.clone()).await.unwrap();
    assert_ne!(srv2.token(), tok1);
    let url2 = srv2.base_url().to_string();
    let tok2 = srv2.token().to_string();

    for ext in [&ext1, &ext2] {
        let cfg: Value = serde_json::from_str(
            &std::fs::read_to_string(ext.join("vault_bridge.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(cfg["base_url"], url2);
        assert_eq!(cfg["token"], tok2);
    }
    srv2.shutdown();
}
