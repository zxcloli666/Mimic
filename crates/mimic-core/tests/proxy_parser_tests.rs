use mimic_core::{
    FingerprintSpec, ProxyConfig, ProxyProtocol, TargetBrowser, TargetOs, format_proxy_label,
    parse_proxy_list, parse_proxy_str, preset_catalog,
};

#[test]
fn parses_all_single_line_proxy_formats() {
    let cases = [
        (
            "socks5://alice:s3cr3t@10.0.0.1:1080",
            ProxyProtocol::Http,
            ProxyProtocol::Socks5,
            "10.0.0.1",
            1080,
            Some("alice"),
            Some("s3cr3t"),
        ),
        (
            "http://bob:p%40ss@proxy.example.com:8080/",
            ProxyProtocol::Socks5,
            ProxyProtocol::Http,
            "proxy.example.com",
            8080,
            Some("bob"),
            Some("p@ss"),
        ),
        (
            "https://user:pw@secure.proxy.net:443",
            ProxyProtocol::Http,
            ProxyProtocol::Https,
            "secure.proxy.net",
            443,
            Some("user"),
            Some("pw"),
        ),
        (
            "socks5://192.168.1.50:9050",
            ProxyProtocol::Http,
            ProxyProtocol::Socks5,
            "192.168.1.50",
            9050,
            None,
            None,
        ),
        (
            "203.0.113.10:8000:myuser:my:pass:with:colons",
            ProxyProtocol::Socks5,
            ProxyProtocol::Socks5,
            "203.0.113.10",
            8000,
            Some("myuser"),
            Some("my:pass:with:colons"),
        ),
        (
            "login:p@ssword@198.51.100.7:3128",
            ProxyProtocol::Http,
            ProxyProtocol::Http,
            "198.51.100.7",
            3128,
            Some("login"),
            Some("p@ssword"),
        ),
        (
            "198.51.100.8:8888",
            ProxyProtocol::Http,
            ProxyProtocol::Http,
            "198.51.100.8",
            8888,
            None,
            None,
        ),
        (
            "socks5://u:p@[::1]:1080",
            ProxyProtocol::Http,
            ProxyProtocol::Socks5,
            "::1",
            1080,
            Some("u"),
            Some("p"),
        ),
    ];

    for (raw, default_proto, expected_proto, host, port, user, pass) in cases {
        let cfg = parse_proxy_str(raw, default_proto).expect(raw);
        assert_eq!(cfg.protocol, expected_proto, "raw={raw}");
        assert_eq!(cfg.host, host, "raw={raw}");
        assert_eq!(cfg.port, port, "raw={raw}");
        assert_eq!(cfg.username.as_deref(), user, "raw={raw}");
        assert_eq!(cfg.password.as_deref(), pass, "raw={raw}");
        assert!(cfg.tls_mitm);
    }

    let direct = parse_proxy_str("direct", ProxyProtocol::Socks5).unwrap();
    assert_eq!(direct, ProxyConfig::direct());
    assert_eq!(format_proxy_label(&direct), "Прямое");
}

#[test]
fn bulk_parser_skips_comments_and_redacts_secrets_in_errors() {
    let text = "\n# comment line\n// another comment\nsocks5://u1:p1@1.2.3.4:1080\n5.6.7.8:8080:u2:p2\nhttp://user:TOP_SECRET_PW@badhost:99999\n";
    let res = parse_proxy_list(text, ProxyProtocol::Http);
    assert_eq!(res.skipped_empty, 3);
    assert_eq!(res.entries.len(), 2);
    assert_eq!(res.entries[0].line, 4);
    assert_eq!(res.entries[0].label, "SOCKS5 1.2.3.4:1080");
    assert_eq!(res.entries[1].line, 5);
    assert_eq!(res.entries[1].label, "HTTP 5.6.7.8:8080");
    assert_eq!(res.errors.len(), 1);
    assert_eq!(res.errors[0].line, 6);
    assert!(!res.errors[0].input.contains("TOP_SECRET_PW"));
    assert!(!res.errors[0].message.contains("TOP_SECRET_PW"));
}

#[test]
fn catalogs_and_firefox_webgl_presets_are_coherent() {
    let cat = preset_catalog();
    assert_eq!(cat.browsers.len(), 4);
    assert_eq!(cat.operating_systems.len(), 3);
    assert!(cat.screen_presets.len() >= 6);
    assert!(cat.timezone_presets.len() >= 10);
    assert!(cat.locale_presets.len() >= 10);
    assert_eq!(cat.webrtc_modes.len(), 3);

    let ff_mac = FingerprintSpec::preset(TargetBrowser::Firefox, TargetOs::MacOs, 10);
    assert_eq!(ff_mac.webgl.vendor, "Apple");
    assert!(ff_mac.webgl.renderer.contains("Apple M"));

    let ff_linux = FingerprintSpec::preset(TargetBrowser::Firefox, TargetOs::Linux, 10);
    assert_eq!(ff_linux.webgl.vendor, "Mesa");

    let safari_win = FingerprintSpec::preset(TargetBrowser::Safari, TargetOs::Windows, 5);
    assert_eq!(safari_win.target_os, TargetOs::MacOs);
    assert_eq!(safari_win.platform, "MacIntel");
}
