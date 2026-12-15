use crate::tests_helpers::{
    fetch_ca_from_mitm, read_http_head, spawn_http_echo_server, spawn_https_close_server,
    spawn_https_echo_server, spawn_raw_tcp_echo_server,
};
use crate::tls::{build_client_config, server_name_from_host};
use crate::{ProfileProxyBridge, ProxyBridgeOptions};
use bytes::Bytes;
use http::{Request, StatusCode};
use http_body_util::{BodyExt, Empty};
use hyper_util::rt::TokioIo;
use mimic_core::{FingerprintSpec, HeaderPolicy, ProxyConfig, TargetBrowser, TargetOs};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;

#[tokio::test]
async fn bridge_plain_http_rewrites_uri_and_normalizes_headers() {
    let echo_port = spawn_http_echo_server().await;
    let fp = FingerprintSpec::preset(TargetBrowser::Safari, TargetOs::MacOs, 42);
    let policy = Arc::new(HeaderPolicy::from_fingerprint(&fp));

    let bridge = ProfileProxyBridge::spawn(
        ProxyConfig::direct(),
        policy,
        ProxyBridgeOptions::default(),
    )
    .await
    .expect("spawn bridge");

    let mut stream = TcpStream::connect(("127.0.0.1", bridge.local_port()))
        .await
        .expect("connect bridge");
    let raw_req = format!(
        "GET http://127.0.0.1:{echo_port}/hello?a=1 HTTP/1.1\r\n\
         Host: 127.0.0.1:{echo_port}\r\n\
         User-Agent: FakeBrowser/1.0\r\n\
         Sec-CH-UA: \"Chromium\";v=\"999\"\r\n\
         Proxy-Connection: keep-alive\r\n\
         Proxy-Authorization: Basic dXNlcjpwYXNz\r\n\
         Connection: close\r\n\r\n"
    );
    stream.write_all(raw_req.as_bytes()).await.unwrap();
    let mut resp = String::new();
    stream.read_to_string(&mut resp).await.unwrap();

    assert!(resp.contains("200 OK"), "unexpected response: {resp}");
    assert!(resp.contains("uri=/hello?a=1"), "resp: {resp}");
    assert!(resp.contains("Safari/605.1.15"), "resp: {resp}");
    assert!(!resp.contains("sec-ch-ua"), "resp: {resp}");
    assert!(!resp.contains("proxy-connection"), "resp: {resp}");
    assert!(!resp.contains("proxy-authorization"), "resp: {resp}");

    bridge.shutdown().await;
}

#[tokio::test]
async fn bridge_connect_mitm_and_non_tls_fallback() {
    let (tls_port, server_cert) = spawn_https_echo_server().await;
    let tcp_port = spawn_raw_tcp_echo_server().await;

    let fp = FingerprintSpec::preset(TargetBrowser::Chrome, TargetOs::Windows, 7);
    let policy = Arc::new(HeaderPolicy::from_fingerprint(&fp));
    let mut cfg = ProxyConfig::direct();
    cfg.tls_mitm = true;
    let bridge = ProfileProxyBridge::spawn(
        cfg,
        policy,
        ProxyBridgeOptions {
            extra_root_certs: vec![server_cert],
        },
    )
    .await
    .expect("spawn mitm bridge");

    let ca_cert = fetch_ca_from_mitm(bridge.local_port(), tls_port).await;
    let mitm_cfg = build_client_config(&[ca_cert], vec![b"http/1.1".to_vec()]).unwrap();

    let mut conn = TcpStream::connect(("127.0.0.1", bridge.local_port()))
        .await
        .expect("connect bridge");
    let connect_req =
        format!("CONNECT 127.0.0.1:{tls_port} HTTP/1.1\r\nHost: 127.0.0.1:{tls_port}\r\n\r\n");
    conn.write_all(connect_req.as_bytes()).await.unwrap();
    let head = read_http_head(&mut conn).await;
    assert!(head.starts_with("HTTP/1.1 200"), "head: {head}");

    let tls = TlsConnector::from(mitm_cfg)
        .connect(server_name_from_host("127.0.0.1").unwrap(), conn)
        .await
        .expect("client tls handshake");

    let (mut sender, h1_conn) = hyper::client::conn::http1::handshake(TokioIo::new(tls))
        .await
        .expect("http1 handshake");
    tokio::spawn(async move {
        let _ = h1_conn.await;
    });

    let req = Request::builder()
        .uri("/mitm-test")
        .header("host", format!("127.0.0.1:{tls_port}"))
        .header("user-agent", "WrongAgent")
        .body(Empty::<Bytes>::new())
        .unwrap();
    let resp = sender.send_request(req).await.expect("send https req");
    assert_eq!(resp.status(), StatusCode::OK);
    let body_bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let body = String::from_utf8(body_bytes.to_vec()).unwrap();
    assert!(body.contains("Chrome/134.0.0.0"), "body: {body}");
    assert!(body.contains("sec-ch-ua="), "body: {body}");

    let mut raw_conn = TcpStream::connect(("127.0.0.1", bridge.local_port()))
        .await
        .expect("connect bridge raw");
    let raw_connect =
        format!("CONNECT 127.0.0.1:{tcp_port} HTTP/1.1\r\nHost: 127.0.0.1:{tcp_port}\r\n\r\n");
    raw_conn.write_all(raw_connect.as_bytes()).await.unwrap();
    let raw_head = read_http_head(&mut raw_conn).await;
    assert!(raw_head.starts_with("HTTP/1.1 200"));
    raw_conn.write_all(b"PING").await.unwrap();
    let mut pong = [0u8; 4];
    raw_conn.read_exact(&mut pong).await.unwrap();
    assert_eq!(&pong, b"PING");

    bridge.shutdown().await;
}

#[tokio::test]
async fn bridge_connect_passthrough_without_mitm() {
    let (tls_port, server_cert) = spawn_https_echo_server().await;
    let fp = FingerprintSpec::preset(TargetBrowser::Firefox, TargetOs::Linux, 11);
    let policy = Arc::new(HeaderPolicy::from_fingerprint(&fp));
    let mut cfg = ProxyConfig::direct();
    cfg.tls_mitm = false;

    let bridge = ProfileProxyBridge::spawn(cfg, policy, ProxyBridgeOptions::default())
        .await
        .expect("spawn passthrough bridge");

    let mut conn = TcpStream::connect(("127.0.0.1", bridge.local_port()))
        .await
        .expect("connect bridge");
    let connect_req =
        format!("CONNECT 127.0.0.1:{tls_port} HTTP/1.1\r\nHost: 127.0.0.1:{tls_port}\r\n\r\n");
    conn.write_all(connect_req.as_bytes()).await.unwrap();
    let head = read_http_head(&mut conn).await;
    assert!(head.starts_with("HTTP/1.1 200"));

    let client_cfg = build_client_config(&[server_cert], vec![b"http/1.1".to_vec()]).unwrap();
    let tls = TlsConnector::from(client_cfg)
        .connect(server_name_from_host("127.0.0.1").unwrap(), conn)
        .await
        .expect("direct tls through passthrough");

    let (mut sender, h1_conn) = hyper::client::conn::http1::handshake(TokioIo::new(tls))
        .await
        .expect("http1 handshake");
    tokio::spawn(async move {
        let _ = h1_conn.await;
    });

    let req = Request::builder()
        .uri("/passthrough")
        .header("host", format!("127.0.0.1:{tls_port}"))
        .header("user-agent", "ClientNativeUA")
        .body(Empty::<Bytes>::new())
        .unwrap();
    let resp = sender.send_request(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let body_bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let body = String::from_utf8(body_bytes.to_vec()).unwrap();
    assert!(body.contains("ClientNativeUA"), "body: {body}");

    bridge.shutdown().await;
}

#[tokio::test]
async fn mitm_keeps_client_alive_when_upstream_sends_connection_close() {
    let (tls_port, server_cert) = spawn_https_close_server().await;
    let fp = FingerprintSpec::preset(TargetBrowser::Chrome, TargetOs::MacOs, 21);
    let policy = Arc::new(HeaderPolicy::from_fingerprint(&fp));
    let mut cfg = ProxyConfig::direct();
    cfg.tls_mitm = true;
    let bridge = ProfileProxyBridge::spawn(
        cfg,
        policy,
        ProxyBridgeOptions {
            extra_root_certs: vec![server_cert],
        },
    )
    .await
    .unwrap();

    let ca_cert = fetch_ca_from_mitm(bridge.local_port(), tls_port).await;
    let mitm_cfg = build_client_config(&[ca_cert], vec![b"http/1.1".to_vec()]).unwrap();
    let mut conn = TcpStream::connect(("127.0.0.1", bridge.local_port()))
        .await
        .unwrap();
    let req = format!("CONNECT 127.0.0.1:{tls_port} HTTP/1.1\r\nHost: 127.0.0.1:{tls_port}\r\n\r\n");
    conn.write_all(req.as_bytes()).await.unwrap();
    assert!(read_http_head(&mut conn).await.starts_with("HTTP/1.1 200"));

    let tls = TlsConnector::from(mitm_cfg)
        .connect(server_name_from_host("127.0.0.1").unwrap(), conn)
        .await
        .unwrap();
    let (mut sender, h1_conn) = hyper::client::conn::http1::handshake(TokioIo::new(tls))
        .await
        .unwrap();
    tokio::spawn(async move {
        let _ = h1_conn.await;
    });

    for path in ["/first", "/second"] {
        let r = Request::builder()
            .uri(path)
            .header("host", format!("127.0.0.1:{tls_port}"))
            .body(Empty::<Bytes>::new())
            .unwrap();
        let resp = sender.send_request(r).await.expect("persistent request");
        assert_eq!(resp.status(), StatusCode::OK);
        let body = resp.into_body().collect().await.unwrap().to_bytes();
        assert_eq!(body.as_ref(), format!("ok:{path}").as_bytes());
    }
    bridge.shutdown().await;
}

#[tokio::test]
async fn bridge_shutdown_terminates_active_tunnel() {
    let tcp_port = spawn_raw_tcp_echo_server().await;
    let fp = FingerprintSpec::preset(TargetBrowser::Firefox, TargetOs::Linux, 3);
    let policy = Arc::new(HeaderPolicy::from_fingerprint(&fp));
    let mut cfg = ProxyConfig::direct();
    cfg.tls_mitm = false;

    let bridge = ProfileProxyBridge::spawn(cfg, policy, ProxyBridgeOptions::default())
        .await
        .unwrap();
    let mut conn = TcpStream::connect(("127.0.0.1", bridge.local_port()))
        .await
        .unwrap();
    let connect_req =
        format!("CONNECT 127.0.0.1:{tcp_port} HTTP/1.1\r\nHost: 127.0.0.1:{tcp_port}\r\n\r\n");
    conn.write_all(connect_req.as_bytes()).await.unwrap();
    assert!(read_http_head(&mut conn).await.starts_with("HTTP/1.1 200"));

    conn.write_all(b"PING").await.unwrap();
    let mut buf = [0u8; 4];
    conn.read_exact(&mut buf).await.unwrap();
    assert_eq!(&buf, b"PING");

    bridge.shutdown().await;

    let mut after = [0u8; 4];
    let closed = tokio::time::timeout(Duration::from_millis(500), conn.read(&mut after))
        .await
        .expect("tunnel should close promptly after shutdown");
    assert!(matches!(closed, Ok(0) | Err(_)));
}
