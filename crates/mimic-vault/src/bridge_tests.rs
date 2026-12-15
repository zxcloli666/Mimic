use crate::{LiveBridgeEndpoint, VAULT_TOKEN_HEADER, VaultBridgeServer, VaultManager};
use bytes::Bytes;
use http::{Method, Request, StatusCode};
use http_body_util::{BodyExt, Full};
use hyper::client::conn::http1;
use hyper_util::rt::TokioIo;
use serde_json::{Value, json};
use std::fs;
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
async fn bridge_lifecycle_create_unlock_lock_entries_and_smart_upsert() {
    let dir = TempDir::new().unwrap();
    let vault_dir = dir.path().join("vault");
    let mgr = VaultManager::new(vault_dir.join("mimic.kdbx"));

    let mut server = VaultBridgeServer::start(mgr.clone()).await.unwrap();
    let port = server.port();
    let token = server.token().to_string();

    let live = VaultBridgeServer::read_live_endpoint(&vault_dir).expect("live bridge.json");
    assert_eq!(live.base_url, server.base_url());
    assert_eq!(live.token, token);
    assert_eq!(live.pid, std::process::id());

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(vault_dir.join("bridge.json"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
    }

    let (st0, body0) = send_http(port, Method::GET, "/v1/status", Some(&token), None).await;
    assert_eq!(st0, StatusCode::OK);
    assert_eq!(body0["exists"], false);
    assert_eq!(body0["unlocked"], false);

    let (st_empty, _) = send_http(
        port,
        Method::POST,
        "/v1/create",
        Some(&token),
        Some(json!({ "master_password": "" }).to_string()),
    )
    .await;
    assert_eq!(st_empty, StatusCode::BAD_REQUEST);

    let (st_create, body_create) = send_http(
        port,
        Method::POST,
        "/v1/create",
        Some(&token),
        Some(json!({ "master_password": "MasterSecret!42" }).to_string()),
    )
    .await;
    assert_eq!(st_create, StatusCode::OK);
    assert_eq!(body_create["exists"], true);
    assert_eq!(body_create["unlocked"], true);
    assert_eq!(body_create["entry_count"], 0);

    let (st_dup, _) = send_http(
        port,
        Method::POST,
        "/v1/create",
        Some(&token),
        Some(json!({ "master_password": "Another!42" }).to_string()),
    )
    .await;
    assert_eq!(st_dup, StatusCode::CONFLICT);

    let (st_s1, b_s1) = send_http(
        port,
        Method::POST,
        "/v1/save",
        Some(&token),
        Some(
            json!({
                "title": "App One",
                "url": "https://app.example.com/login",
                "username": "alice@example.com",
                "password": "OldPassword!1",
                "profile_id": "p-1"
            })
            .to_string(),
        ),
    )
    .await;
    assert_eq!(st_s1, StatusCode::OK);
    assert_eq!(b_s1["updated"], false);
    let first_id = b_s1["id"].as_str().unwrap().to_string();

    let (st_s2, b_s2) = send_http(
        port,
        Method::POST,
        "/v1/save",
        Some(&token),
        Some(
            json!({
                "title": "App One",
                "url": "https://app.example.com/signin",
                "username": "alice@example.com",
                "password": "NewPassword!2",
                "profile_id": "p-1"
            })
            .to_string(),
        ),
    )
    .await;
    assert_eq!(st_s2, StatusCode::OK);
    assert_eq!(b_s2["updated"], true);
    assert_eq!(b_s2["id"], first_id);

    let (st_s3, b_s3) = send_http(
        port,
        Method::POST,
        "/v1/save",
        Some(&token),
        Some(
            json!({
                "title": "Global Account",
                "url": "https://other.org/auth",
                "username": "bob@other.org",
                "password": "GlobalPassword!3",
                "profile_id": "p-1",
                "scope": "global"
            })
            .to_string(),
        ),
    )
    .await;
    assert_eq!(st_s3, StatusCode::OK);
    assert_eq!(b_s3["updated"], false);

    let (st_other, _) = send_http(
        port,
        Method::POST,
        "/v1/save",
        Some(&token),
        Some(
            json!({
                "title": "Isolated Profile",
                "url": "https://secret.net/login",
                "username": "charlie@secret.net",
                "password": "OtherProfile!4",
                "profile_id": "p-2"
            })
            .to_string(),
        ),
    )
    .await;
    assert_eq!(st_other, StatusCode::OK);

    let (st_entries, b_entries) = send_http(
        port,
        Method::GET,
        "/v1/entries?profile_id=p-1",
        Some(&token),
        None,
    )
    .await;
    assert_eq!(st_entries, StatusCode::OK);
    assert_eq!(b_entries["exists"], true);
    assert_eq!(b_entries["unlocked"], true);
    let list = b_entries["entries"].as_array().unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0]["username"], "alice@example.com");
    assert_eq!(list[0]["password"], "NewPassword!2");
    assert_eq!(list[1]["username"], "bob@other.org");

    let (st_q, b_q) = send_http(
        port,
        Method::GET,
        "/v1/entries?query=other.org&profile_id=p-1",
        Some(&token),
        None,
    )
    .await;
    assert_eq!(st_q, StatusCode::OK);
    assert_eq!(b_q["entries"].as_array().unwrap().len(), 1);
    assert_eq!(b_q["entries"][0]["username"], "bob@other.org");

    let (st_lock, b_lock) = send_http(port, Method::POST, "/v1/lock", Some(&token), None).await;
    assert_eq!(st_lock, StatusCode::OK);
    assert_eq!(b_lock["unlocked"], false);

    let (st_bad_pw, _) = send_http(
        port,
        Method::POST,
        "/v1/unlock",
        Some(&token),
        Some(json!({ "master_password": "wrong" }).to_string()),
    )
    .await;
    assert_eq!(st_bad_pw, StatusCode::FORBIDDEN);

    let (st_unlock, b_unlock) = send_http(
        port,
        Method::POST,
        "/v1/unlock",
        Some(&token),
        Some(json!({ "master_password": "MasterSecret!42" }).to_string()),
    )
    .await;
    assert_eq!(st_unlock, StatusCode::OK);
    assert_eq!(b_unlock["unlocked"], true);
    assert_eq!(b_unlock["entry_count"], 3);

    server.shutdown();
    assert!(VaultBridgeServer::read_live_endpoint(&vault_dir).is_none());

    let dead = LiveBridgeEndpoint {
        base_url: "http://127.0.0.1:49999".to_string(),
        token: "deadtoken".to_string(),
        pid: 999_999,
    };
    fs::write(
        vault_dir.join("bridge.json"),
        serde_json::to_vec(&dead).unwrap(),
    )
    .unwrap();
    assert!(VaultBridgeServer::read_live_endpoint(&vault_dir).is_none());
}
