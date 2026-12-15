use bytes::Bytes;
use http::header::CONNECTION;
use http::{Request, Response, StatusCode};
use http_body_util::{BodyExt, Empty, Full};
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper_util::rt::TokioIo;
use mimic_core::{FingerprintSpec, ProxyConfig, ProxyProtocol, TargetBrowser, TargetOs};
use mimic_fingerprint::HeaderProfile;
use mimic_proxy::{ProfileProxyBridge, ProxyBridgeOptions, check_proxy_with_options};
use mimic_tests::mock_proxies::{spawn_http_auth_server, spawn_https_auth_server};
use mimic_tests::net_helpers::{
    build_tls_client_config, fetch_mitm_ca_cert, read_http_head, send_plain_http_via_bridge,
    spawn_http_echo_server,
};
use rcgen::{CertificateParams, KeyPair};
use rustls::ServerConfig;
use rustls_pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName};
use std::convert::Infallible;
use std::net::IpAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::{TlsAcceptor, TlsConnector};

#[allow(deprecated)]
async fn spawn_closing_https_server() -> (u16, CertificateDer<'static>, Arc<AtomicUsize>) {
    let key = KeyPair::generate().unwrap();
    let params = CertificateParams::new(vec!["127.0.0.1".to_string()]).unwrap();
    let cert = params.self_signed(&key).unwrap();
    let cert_der = cert.der().clone();
    let key_der = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key.serialize_der()));
    let mut tls_cfg = ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .unwrap()
    .with_no_client_auth()
    .with_single_cert(vec![cert_der.clone()], key_der)
    .unwrap();
    tls_cfg.alpn_protocols = vec![b"http/1.1".to_vec()];
    let acceptor = TlsAcceptor::from(Arc::new(tls_cfg));

    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_bg = Arc::clone(&hits);

    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let acceptor = acceptor.clone();
            let h = Arc::clone(&hits_bg);
            tokio::spawn(async move {
                if let Ok(tls) = acceptor.accept(stream).await {
                    let svc = service_fn(move |_req: Request<Incoming>| {
                        let n = h.fetch_add(1, Ordering::SeqCst) + 1;
                        async move {
                            let mut resp = Response::new(Full::new(Bytes::from(format!("ok-{n}"))));
                            if n == 1 {
                                resp.headers_mut()
                                    .insert(CONNECTION, "close".parse().unwrap());
                            }
                            Ok::<_, Infallible>(resp)
                        }
                    });
                    let _ = hyper::server::conn::http1::Builder::new()
                        .serve_connection(TokioIo::new(tls), svc)
                        .await;
                }
            });
        }
    });

    (port, cert_der, hits)
}

async fn spawn_multi_echo_tcp_server() -> u16 {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut buf = [0u8; 64];
                loop {
                    match stream.read(&mut buf).await {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            if stream.write_all(&buf[..n]).await.is_err() {
                                break;
                            }
                        }
                    }
                }
            });
        }
    });
    port
}

#[tokio::test]
async fn mitm_keep_alive_survives_upstream_connection_close() {
    let (https_port, server_cert, hits) = spawn_closing_https_server().await;
    let fp = FingerprintSpec::preset(TargetBrowser::Chrome, TargetOs::Windows, 77);
    let mut cfg = ProxyConfig::direct();
    cfg.tls_mitm = true;
    let bridge = ProfileProxyBridge::spawn(
        cfg,
        Arc::new(HeaderProfile::from_fingerprint(&fp)),
        ProxyBridgeOptions {
            extra_root_certs: vec![server_cert],
        },
    )
    .await
    .unwrap();

    let ca = fetch_mitm_ca_cert(bridge.local_port(), https_port).await;
    let client_tls = build_tls_client_config(ca);

    let mut conn = TcpStream::connect(("127.0.0.1", bridge.local_port()))
        .await
        .unwrap();
    let connect = format!(
        "CONNECT 127.0.0.1:{https_port} HTTP/1.1\r\nHost: 127.0.0.1:{https_port}\r\n\r\n"
    );
    conn.write_all(connect.as_bytes()).await.unwrap();
    let head = read_http_head(&mut conn).await;
    assert!(head.starts_with("HTTP/1.1 200"));

    let name = ServerName::IpAddress(IpAddr::V4(std::net::Ipv4Addr::LOCALHOST).into());
    let tls = TlsConnector::from(client_tls).connect(name, conn).await.unwrap();
    let (mut sender, h1) = hyper::client::conn::http1::handshake(TokioIo::new(tls))
        .await
        .unwrap();
    tokio::spawn(async move {
        let _ = h1.await;
    });

    for expected in ["ok-1", "ok-2"] {
        let req = Request::builder()
            .uri("/keep-alive")
            .header("host", format!("127.0.0.1:{https_port}"))
            .body(Empty::<Bytes>::new())
            .unwrap();
        let resp = sender.send_request(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body = resp.into_body().collect().await.unwrap().to_bytes();
        assert_eq!(std::str::from_utf8(&body).unwrap(), expected);
    }
    assert_eq!(hits.load(Ordering::SeqCst), 2);
    bridge.shutdown().await;
}

#[tokio::test]
async fn bridge_shutdown_terminates_active_connect_tunnels() {
    let tcp_port = spawn_multi_echo_tcp_server().await;
    let fp = FingerprintSpec::preset(TargetBrowser::Firefox, TargetOs::Linux, 9);
    let mut cfg = ProxyConfig::direct();
    cfg.tls_mitm = false;

    let bridge = ProfileProxyBridge::spawn(
        cfg,
        Arc::new(HeaderProfile::from_fingerprint(&fp)),
        ProxyBridgeOptions::default(),
    )
    .await
    .unwrap();

    let mut tunnel = TcpStream::connect(("127.0.0.1", bridge.local_port()))
        .await
        .unwrap();
    let connect = format!(
        "CONNECT 127.0.0.1:{tcp_port} HTTP/1.1\r\nHost: 127.0.0.1:{tcp_port}\r\n\r\n"
    );
    tunnel.write_all(connect.as_bytes()).await.unwrap();
    let head = read_http_head(&mut tunnel).await;
    assert!(head.starts_with("HTTP/1.1 200"));

    tunnel.write_all(b"PING").await.unwrap();
    let mut pong = [0u8; 4];
    tunnel.read_exact(&mut pong).await.unwrap();
    assert_eq!(&pong, b"PING");

    bridge.shutdown().await;

    let mut buf = [0u8; 16];
    let read_res = tokio::time::timeout(Duration::from_secs(2), tunnel.read(&mut buf))
        .await
        .expect("active tunnel must close promptly after bridge.shutdown()");
    assert!(
        matches!(read_res, Ok(0) | Err(_)),
        "expected closed/EOF tunnel after shutdown, got {read_res:?}"
    );
}

#[tokio::test]
async fn check_proxy_without_probe_rejects_http_and_https_407_without_secret_leak() {
    let http_proxy = spawn_http_auth_server("user_http", "pass_http").await;
    let (https_proxy, https_cert) = spawn_https_auth_server("user_https", "pass_https").await;

    let secret_http = "SECRET_HTTP_PW_NONE_407";
    let bad_http = ProxyConfig {
        protocol: ProxyProtocol::Http,
        host: "127.0.0.1".to_string(),
        port: http_proxy.port,
        username: Some("user_http".to_string()),
        password: Some(secret_http.to_string()),
        tls_mitm: true,
    };
    let res_http = check_proxy_with_options(&bad_http, None, &ProxyBridgeOptions::default()).await;
    assert!(!res_http.ok, "expected HTTP 407 failure: {}", res_http.message);
    assert!(res_http.message.contains("407"), "message: {}", res_http.message);
    assert!(!res_http.message.contains(secret_http));

    let secret_https = "SECRET_HTTPS_PW_NONE_407";
    let bad_https = ProxyConfig {
        protocol: ProxyProtocol::Https,
        host: "127.0.0.1".to_string(),
        port: https_proxy.port,
        username: Some("user_https".to_string()),
        password: Some(secret_https.to_string()),
        tls_mitm: true,
    };
    let opts = ProxyBridgeOptions {
        extra_root_certs: vec![https_cert],
    };
    let res_https = check_proxy_with_options(&bad_https, None, &opts).await;
    assert!(!res_https.ok, "expected HTTPS 407 failure: {}", res_https.message);
    assert!(res_https.message.contains("407"), "message: {}", res_https.message);
    assert!(!res_https.message.contains(secret_https));
}

#[tokio::test]
async fn proxy_bridge_bypasses_upstream_for_loopback_vault_token_requests() {
    let http_proxy = spawn_http_auth_server("user_http", "pass_http").await;
    let echo_port = spawn_http_echo_server().await;
    let fp = FingerprintSpec::preset(TargetBrowser::Chrome, TargetOs::MacOs, 19);

    let cfg = ProxyConfig {
        protocol: ProxyProtocol::Http,
        host: "127.0.0.1".to_string(),
        port: http_proxy.port,
        username: Some("user_http".to_string()),
        password: Some("pass_http".to_string()),
        tls_mitm: false,
    };
    let bridge = ProfileProxyBridge::spawn(
        cfg,
        Arc::new(HeaderProfile::from_fingerprint(&fp)),
        ProxyBridgeOptions::default(),
    )
    .await
    .unwrap();

    let (st, body) = send_plain_http_via_bridge(
        bridge.local_port(),
        echo_port,
        "/v1/status",
        &[("x-mimic-vault-token", "local-secret-token")],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(body.contains("x-mimic-vault-token=local-secret-token"));
    assert_eq!(
        http_proxy.hits.load(Ordering::SeqCst),
        0,
        "local vault bridge call must never hit upstream proxy"
    );
    bridge.shutdown().await;
}
