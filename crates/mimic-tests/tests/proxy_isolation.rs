use http::StatusCode;
use mimic_core::{FingerprintSpec, ProxyConfig, ProxyProtocol, TargetBrowser, TargetOs};
use mimic_fingerprint::HeaderProfile;
use mimic_proxy::{
    ProfileProxyBridge, ProxyBridgeOptions, check_proxy, check_proxy_with_options,
};
use mimic_tests::mock_proxies::{
    spawn_http_auth_server, spawn_https_auth_server, spawn_socks5_auth_server,
};
use mimic_tests::net_helpers::{
    build_tls_client_config, fetch_mitm_ca_cert, read_http_head, send_https_via_bridge,
    send_plain_http_via_bridge, spawn_http_echo_server, spawn_https_echo_server,
    spawn_raw_tcp_echo_server,
};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

fn make_proxy(
    protocol: ProxyProtocol,
    port: u16,
    user: Option<&str>,
    pass: Option<&str>,
    tls_mitm: bool,
) -> ProxyConfig {
    ProxyConfig {
        protocol,
        host: if protocol == ProxyProtocol::Direct {
            String::new()
        } else {
            "127.0.0.1".to_string()
        },
        port,
        username: user.map(str::to_string),
        password: pass.map(str::to_string),
        tls_mitm,
    }
}

fn norm(browser: TargetBrowser, os: TargetOs) -> Arc<HeaderProfile> {
    Arc::new(HeaderProfile::from_fingerprint(&FingerprintSpec::preset(
        browser, os, 42,
    )))
}

#[tokio::test]
async fn simultaneous_bridges_isolate_routes_auth_and_headers() {
    let socks = spawn_socks5_auth_server("user_socks", "pass_socks").await;
    let http_proxy = spawn_http_auth_server("user_http", "pass_http").await;
    let (https_proxy, https_proxy_cert) = spawn_https_auth_server("user_https", "pass_https").await;
    let http_echo = spawn_http_echo_server().await;
    let (https_echo, https_echo_cert) = spawn_https_echo_server().await;

    let bridge_a = ProfileProxyBridge::spawn(
        make_proxy(ProxyProtocol::Socks5, socks.port, Some("user_socks"), Some("pass_socks"), true),
        norm(TargetBrowser::Safari, TargetOs::MacOs),
        ProxyBridgeOptions { extra_root_certs: vec![https_echo_cert.clone()] },
    )
    .await
    .unwrap();

    let bridge_b = ProfileProxyBridge::spawn(
        make_proxy(ProxyProtocol::Http, http_proxy.port, Some("user_http"), Some("pass_http"), true),
        norm(TargetBrowser::Chrome, TargetOs::Windows),
        ProxyBridgeOptions { extra_root_certs: vec![https_echo_cert.clone()] },
    )
    .await
    .unwrap();

    let bridge_c = ProfileProxyBridge::spawn(
        make_proxy(ProxyProtocol::Https, https_proxy.port, Some("user_https"), Some("pass_https"), true),
        norm(TargetBrowser::Edge, TargetOs::Windows),
        ProxyBridgeOptions {
            extra_root_certs: vec![https_proxy_cert.clone(), https_echo_cert.clone()],
        },
    )
    .await
    .unwrap();

    let bridge_d = ProfileProxyBridge::spawn(
        make_proxy(ProxyProtocol::Direct, 0, None, None, true),
        norm(TargetBrowser::Firefox, TargetOs::Linux),
        ProxyBridgeOptions { extra_root_certs: vec![https_echo_cert.clone()] },
    )
    .await
    .unwrap();

    let spoofing_headers = [
        ("user-agent", "RogueAgent/9.9"),
        ("sec-ch-ua", "\"Rogue\";v=\"999\""),
        ("sec-ch-ua-platform", "\"Solaris\""),
        ("x-client-data", "LEAK"),
        ("proxy-connection", "keep-alive"),
        ("proxy-authorization", "Basic bGVhaw=="),
    ];

    // Profile A: Safari/MacOs -> SOCKS5 auth
    let (st_a, body_a) = send_plain_http_via_bridge(
        bridge_a.local_port(), http_echo, "/route-a?k=1", &spoofing_headers,
    ).await;
    assert_eq!(st_a, StatusCode::OK);
    assert_eq!(socks.hits.load(Ordering::SeqCst), 1);
    assert_eq!(http_proxy.hits.load(Ordering::SeqCst), 0);
    assert_eq!(https_proxy.hits.load(Ordering::SeqCst), 0);
    assert!(body_a.contains("uri=/route-a?k=1\n"), "Socks5 must rewrite to origin-form: {body_a}");
    assert!(body_a.contains("Safari/605.1.15"));
    assert!(!body_a.contains("sec-ch-ua"));
    assert!(!body_a.contains("proxy-authorization"));

    // Profile B: Chrome/Windows -> HTTP auth
    let (st_b, body_b) = send_plain_http_via_bridge(
        bridge_b.local_port(), http_echo, "/route-b?k=2", &spoofing_headers,
    ).await;
    assert_eq!(st_b, StatusCode::OK);
    assert_eq!(socks.hits.load(Ordering::SeqCst), 1);
    assert_eq!(http_proxy.hits.load(Ordering::SeqCst), 1);
    assert_eq!(https_proxy.hits.load(Ordering::SeqCst), 0);
    assert!(body_b.contains("Chrome/134.0.0.0"));
    assert!(body_b.contains("sec-ch-ua="));
    assert!(body_b.contains("Google Chrome"));
    let seen_http_uris = http_proxy.plain_uris.lock().unwrap().clone();
    assert_eq!(seen_http_uris, vec![format!("http://127.0.0.1:{http_echo}/route-b?k=2")]);

    // Profile C: Edge/Windows -> HTTPS auth
    let (st_c, body_c) = send_plain_http_via_bridge(
        bridge_c.local_port(), http_echo, "/route-c?k=3", &spoofing_headers,
    ).await;
    assert_eq!(st_c, StatusCode::OK);
    assert_eq!(socks.hits.load(Ordering::SeqCst), 1);
    assert_eq!(http_proxy.hits.load(Ordering::SeqCst), 1);
    assert_eq!(https_proxy.hits.load(Ordering::SeqCst), 1);
    assert!(body_c.contains("Edg/134.0.0.0"));
    assert!(body_c.contains("Microsoft Edge"));
    let seen_https_uris = https_proxy.plain_uris.lock().unwrap().clone();
    assert_eq!(seen_https_uris, vec![format!("http://127.0.0.1:{http_echo}/route-c?k=3")]);

    // Profile D: Firefox/Linux -> Direct
    let (st_d, body_d) = send_plain_http_via_bridge(
        bridge_d.local_port(), http_echo, "/route-d?k=4", &spoofing_headers,
    ).await;
    assert_eq!(st_d, StatusCode::OK);
    assert_eq!(socks.hits.load(Ordering::SeqCst), 1);
    assert_eq!(http_proxy.hits.load(Ordering::SeqCst), 1);
    assert_eq!(https_proxy.hits.load(Ordering::SeqCst), 1);
    assert!(body_d.contains("uri=/route-d?k=4\n"), "Direct must rewrite to origin-form: {body_d}");
    assert!(body_d.contains("Firefox/135.0"));
    assert!(!body_d.contains("sec-ch-ua"));
    assert!(!body_d.contains("x-client-data"));

    // HTTPS MITM across all 4 simultaneous bridges (ephemeral non-443 port)
    let snapshot = || {
        [
            socks.hits.load(Ordering::SeqCst),
            http_proxy.hits.load(Ordering::SeqCst),
            https_proxy.hits.load(Ordering::SeqCst),
        ]
    };
    let cases: [(&ProfileProxyBridge, TargetBrowser, Option<usize>); 4] = [
        (&bridge_a, TargetBrowser::Safari, Some(0)),
        (&bridge_b, TargetBrowser::Chrome, Some(1)),
        (&bridge_c, TargetBrowser::Edge, Some(2)),
        (&bridge_d, TargetBrowser::Firefox, None),
    ];
    for (bridge, browser, active_idx) in cases {
        let before = snapshot();
        let ca = fetch_mitm_ca_cert(bridge.local_port(), https_echo).await;
        let tls_cfg = build_tls_client_config(ca);
        let (st, body) = send_https_via_bridge(
            bridge.local_port(), https_echo, tls_cfg, "/mitm", &spoofing_headers,
        )
        .await
        .unwrap();
        assert_eq!(st, StatusCode::OK);
        let after = snapshot();
        for idx in 0..3 {
            if Some(idx) == active_idx {
                assert!(after[idx] > before[idx], "{browser:?} must route via upstream {idx}");
            } else {
                assert_eq!(after[idx], before[idx], "{browser:?} leaked to upstream {idx}");
            }
        }
        match browser {
            TargetBrowser::Chrome | TargetBrowser::Edge => {
                assert!(body.contains("sec-ch-ua="), "{browser:?} missing sec-ch-ua: {body}");
            }
            TargetBrowser::Safari | TargetBrowser::Firefox => {
                assert!(!body.contains("sec-ch-ua"), "{browser:?} leaked sec-ch-ua: {body}");
            }
        }
    }

    bridge_a.shutdown().await;
    bridge_b.shutdown().await;
    bridge_c.shutdown().await;
    bridge_d.shutdown().await;
}

#[tokio::test]
async fn wrong_proxy_passwords_fail_cleanly_without_leaking_secrets() {
    let socks = spawn_socks5_auth_server("user_socks", "pass_socks").await;
    let http_proxy = spawn_http_auth_server("user_http", "pass_http").await;
    let (https_proxy, https_proxy_cert) = spawn_https_auth_server("user_https", "pass_https").await;
    let http_echo = spawn_http_echo_server().await;
    let probe = format!("127.0.0.1:{http_echo}");

    let secret_socks = "WRONG_SOCKS_SECRET_987";
    let bad_socks = make_proxy(
        ProxyProtocol::Socks5, socks.port, Some("user_socks"), Some(secret_socks), true,
    );
    let res_socks = check_proxy(&bad_socks, Some(&probe)).await;
    assert!(!res_socks.ok);
    assert!(!res_socks.message.contains(secret_socks));

    let secret_http = "WRONG_HTTP_SECRET_654";
    let bad_http = make_proxy(
        ProxyProtocol::Http, http_proxy.port, Some("user_http"), Some(secret_http), true,
    );
    let res_http = check_proxy(&bad_http, Some(&probe)).await;
    assert!(!res_http.ok);
    assert!(!res_http.message.contains(secret_http));

    let secret_https = "WRONG_HTTPS_SECRET_321";
    let bad_https = make_proxy(
        ProxyProtocol::Https, https_proxy.port, Some("user_https"), Some(secret_https), true,
    );
    let opts = ProxyBridgeOptions { extra_root_certs: vec![https_proxy_cert.clone()] };
    let res_https = check_proxy_with_options(&bad_https, Some(&probe), &opts).await;
    assert!(!res_https.ok);
    assert!(!res_https.message.contains(secret_https));

    // Bridge plain HTTP returns 407 without leaking password when upstream rejects auth
    let bridge = ProfileProxyBridge::spawn(
        bad_https,
        norm(TargetBrowser::Chrome, TargetOs::Windows),
        opts,
    )
    .await
    .unwrap();
    let (st, body) = send_plain_http_via_bridge(bridge.local_port(), http_echo, "/", &[]).await;
    assert_eq!(st, StatusCode::PROXY_AUTHENTICATION_REQUIRED);
    assert!(!body.contains(secret_https));
    bridge.shutdown().await;
}

#[tokio::test]
async fn connect_non_443_tls_peek_fallback_and_raw_passthrough() {
    let (https_echo, https_echo_cert) = spawn_https_echo_server().await;
    let raw_tcp_port = spawn_raw_tcp_echo_server().await;
    assert_ne!(https_echo, 443);
    assert_ne!(raw_tcp_port, 443);

    // 1. Non-443 CONNECT non-TLS raw tunnel fallback when tls_mitm = true
    let mitm_bridge = ProfileProxyBridge::spawn(
        make_proxy(ProxyProtocol::Direct, 0, None, None, true),
        norm(TargetBrowser::Chrome, TargetOs::MacOs),
        ProxyBridgeOptions { extra_root_certs: vec![https_echo_cert.clone()] },
    )
    .await
    .unwrap();

    let mut raw_conn = TcpStream::connect(("127.0.0.1", mitm_bridge.local_port())).await.unwrap();
    let req = format!("CONNECT 127.0.0.1:{raw_tcp_port} HTTP/1.1\r\nHost: 127.0.0.1:{raw_tcp_port}\r\n\r\n");
    raw_conn.write_all(req.as_bytes()).await.unwrap();
    let head = read_http_head(&mut raw_conn).await;
    assert!(head.starts_with("HTTP/1.1 200"));
    raw_conn.write_all(b"RAW-NON-TLS").await.unwrap();
    let mut echoed = [0u8; 11];
    raw_conn.read_exact(&mut echoed).await.unwrap();
    assert_eq!(&echoed, b"RAW-NON-TLS");
    mitm_bridge.shutdown().await;

    // 2. Raw tls_mitm = false passthrough tunneling preserves client TLS + native headers
    let mut cfg = ProxyConfig::direct();
    cfg.tls_mitm = false;
    let pass_bridge = ProfileProxyBridge::spawn(
        cfg,
        norm(TargetBrowser::Safari, TargetOs::MacOs),
        ProxyBridgeOptions::default(),
    )
    .await
    .unwrap();
    let client_tls = build_tls_client_config(https_echo_cert);
    let (st, body) = send_https_via_bridge(
        pass_bridge.local_port(),
        https_echo,
        client_tls,
        "/passthrough",
        &[("user-agent", "NativeClientUA/1.0"), ("sec-ch-ua", "\"Untouched\"")],
    )
    .await
    .unwrap();
    assert_eq!(st, StatusCode::OK);
    assert!(body.contains("user-agent=NativeClientUA/1.0"));
    assert!(body.contains("sec-ch-ua=\"Untouched\""));
    pass_bridge.shutdown().await;
}
