use crate::error::sanitize_secret;
use crate::plain_http::parse_authority;
use crate::tests_helpers::{spawn_mock_http_auth_proxy, spawn_raw_tcp_echo_server};
use crate::upstream::{PrefixedStream, format_authority, validate_target_host};
use crate::{ProfileCa, ProxyBridgeOptions, check_proxy, probe_ip_from_endpoint};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use bytes::Bytes;
use mimic_core::{ProxyConfig, ProxyProtocol};
use std::sync::Arc;
use tokio::io::AsyncReadExt;

#[test]
fn profile_ca_generates_spki_and_caches_leaf_certs() {
    let ca = ProfileCa::generate().expect("ca generation");
    let spki = ca.spki_sha256_base64();
    let decoded = BASE64.decode(&spki).expect("valid base64 spki");
    assert_eq!(decoded.len(), 32);

    let cfg_dns_1 = ca.server_config_for_host("Example.COM").expect("dns cert");
    assert_eq!(cfg_dns_1.alpn_protocols, vec![b"http/1.1".to_vec()]);

    let leaf_a = ca.get_or_issue_leaf("example.com").expect("leaf a");
    let leaf_b = ca.get_or_issue_leaf("EXAMPLE.COM").expect("leaf b");
    assert!(Arc::ptr_eq(&leaf_a, &leaf_b));

    let cfg_v4 = ca.server_config_for_host("127.0.0.1").expect("ipv4 cert");
    assert_eq!(cfg_v4.alpn_protocols, vec![b"http/1.1".to_vec()]);

    let cfg_v6 = ca.server_config_for_host("[::1]").expect("ipv6 cert");
    assert_eq!(cfg_v6.alpn_protocols, vec![b"http/1.1".to_vec()]);

    assert!(ca.server_config_for_host("bad\r\nhost").is_err());
    assert!(ca.server_config_for_host("").is_err());
}

#[test]
fn host_and_credential_sanitization() {
    assert!(validate_target_host("example.com").is_ok());
    assert_eq!(validate_target_host("[::1]").unwrap(), "::1");
    assert!(validate_target_host("bad\r\nhost").is_err());
    assert!(validate_target_host("bad\0host").is_err());
    assert_eq!(format_authority("::1", 443), "[::1]:443");
    assert_eq!(format_authority("example.com", 8443), "example.com:8443");
    assert_eq!(
        parse_authority("[::1]:8443", None).unwrap(),
        ("::1".to_string(), 8443)
    );
    assert_eq!(
        sanitize_secret("auth failed for secret_123!", Some("secret_123!")),
        "auth failed for ***"
    );
}

#[tokio::test]
async fn prefixed_stream_preserves_leftover_bytes() {
    let (mut writer, reader) = tokio::io::duplex(64);
    tokio::spawn(async move {
        use tokio::io::AsyncWriteExt;
        let _ = writer.write_all(b"world").await;
    });
    let mut prefixed = PrefixedStream::new(reader, Bytes::from_static(b"hello "));
    let mut out = String::new();
    prefixed.read_to_string(&mut out).await.unwrap();
    assert_eq!(out, "hello world");
}

#[tokio::test]
async fn check_proxy_rejects_bad_config_without_leaking_password() {
    let overlong = ProxyConfig {
        protocol: ProxyProtocol::Socks5,
        host: "127.0.0.1".to_string(),
        port: 1080,
        username: Some("u".repeat(256)),
        password: Some("secret_pw".to_string()),
        tls_mitm: true,
    };
    let res = check_proxy(&overlong, None).await;
    assert!(!res.ok);
    assert!(!res.message.contains("secret_pw"));

    let bad_ctrl = ProxyConfig {
        protocol: ProxyProtocol::Http,
        host: "127.0.0.1".to_string(),
        port: 8080,
        username: Some("alice".to_string()),
        password: Some("p@\rss".to_string()),
        tls_mitm: true,
    };
    let res2 = check_proxy(&bad_ctrl, None).await;
    assert!(!res2.ok);
    assert!(!res2.message.contains("p@\rss"));

    let direct = check_proxy(&ProxyConfig::direct(), None).await;
    assert!(direct.ok);
}

#[tokio::test]
async fn check_proxy_live_probe_and_unreachable_sanitization() {
    let tcp_port = spawn_raw_tcp_echo_server().await;
    let probe = format!("127.0.0.1:{tcp_port}");
    let ok_res = check_proxy(&ProxyConfig::direct(), Some(&probe)).await;
    assert!(ok_res.ok, "expected ok probe: {}", ok_res.message);

    let bad = ProxyConfig {
        protocol: ProxyProtocol::Socks5,
        host: "127.0.0.1".to_string(),
        port: 9,
        username: Some("alice".to_string()),
        password: Some("s3cr3t_pass_value".to_string()),
        tls_mitm: true,
    };
    let res = check_proxy(&bad, None).await;
    assert!(!res.ok);
    assert!(!res.message.contains("s3cr3t_pass_value"));
}

#[tokio::test]
async fn check_proxy_http_none_rejects_407_and_sanitizes_password() {
    let expected_b64 = BASE64.encode(b"alice:good_pw");
    let proxy_port = spawn_mock_http_auth_proxy(expected_b64).await;

    let wrong = ProxyConfig {
        protocol: ProxyProtocol::Http,
        host: "127.0.0.1".to_string(),
        port: proxy_port,
        username: Some("alice".to_string()),
        password: Some("wrong_secret_pw".to_string()),
        tls_mitm: true,
    };
    let bad_res = check_proxy(&wrong, None).await;
    assert!(!bad_res.ok);
    assert!(bad_res.message.contains("407"), "msg: {}", bad_res.message);
    assert!(!bad_res.message.contains("wrong_secret_pw"));

    let right = ProxyConfig {
        password: Some("good_pw".to_string()),
        ..wrong
    };
    let ok_res = check_proxy(&right, None).await;
    assert!(ok_res.ok, "expected ok: {}", ok_res.message);
}

#[tokio::test]
async fn probe_ip_from_endpoint_extracts_external_ip_from_plain_and_chunked() {
    use tokio::io::AsyncWriteExt;
    use tokio::net::TcpListener;

    for response in [
        "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nConnection: close\r\n\r\n203.0.113.42\n",
        "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\nc\r\n203.0.113.42\r\n0\r\n\r\n",
    ] {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let payload = response.as_bytes().to_vec();
        tokio::spawn(async move {
            if let Ok((mut s, _)) = listener.accept().await {
                let mut req = [0u8; 512];
                let _ = s.read(&mut req).await;
                let _ = s.write_all(&payload).await;
                let _ = s.shutdown().await;
            }
        });

        let ip = probe_ip_from_endpoint(
            &ProxyConfig::direct(),
            "127.0.0.1",
            port,
            false,
            &ProxyBridgeOptions::default(),
        )
        .await;
        assert_eq!(ip.as_deref(), Some("203.0.113.42"));
    }
}
