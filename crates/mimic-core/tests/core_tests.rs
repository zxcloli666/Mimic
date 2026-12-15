use http::HeaderMap;
use http::header::{ACCEPT_LANGUAGE, HeaderName, HeaderValue, USER_AGENT};
use mimic_core::{
    AppDirs, CoreError, FingerprintSpec, HeaderPolicy, HttpHeaderNormalizer, Profile, ProfileId,
    ProfilePaths, ProxyConfig, ProxyProtocol, TargetBrowser, TargetOs, normalize_profile,
    normalize_tags, strip_ipv6_brackets, validate_profile, validate_profile_id,
    validate_proxy_config,
};
use tempfile::TempDir;

#[test]
fn presets_are_coherent_across_browsers_and_oses() {
    let oses = [TargetOs::MacOs, TargetOs::Windows, TargetOs::Linux];
    for os in oses {
        let chrome = FingerprintSpec::preset(TargetBrowser::Chrome, os, 1);
        assert_eq!(chrome.vendor, "Google Inc.");
        assert_eq!(chrome.device_memory, Some(8));
        assert!(chrome.user_agent.contains("Chrome/134.0.0.0"));
        assert!(!chrome.user_agent.contains("Edg/"));

        let edge = FingerprintSpec::preset(TargetBrowser::Edge, os, 2);
        assert_eq!(edge.vendor, "Google Inc.");
        assert_eq!(edge.device_memory, Some(8));
        assert!(edge.user_agent.contains("Edg/134.0.0.0"));

        let safari = FingerprintSpec::preset(TargetBrowser::Safari, os, 3);
        assert_eq!(safari.vendor, "Apple Computer, Inc.");
        assert_eq!(safari.device_memory, None);
        assert_eq!(safari.platform, "MacIntel");
        assert_eq!(safari.webgl.vendor, "Apple Inc.");
        assert_eq!(safari.webgl.renderer, "Apple GPU");
        assert!(safari.user_agent.contains("Safari/605.1.15"));

        let firefox = FingerprintSpec::preset(TargetBrowser::Firefox, os, 4);
        assert_eq!(firefox.vendor, "");
        assert_eq!(firefox.device_memory, None);
        assert!(firefox.user_agent.contains("Firefox/135.0"));
    }
}

#[test]
fn presets_vary_deterministically_by_seed() {
    let a = FingerprintSpec::preset(TargetBrowser::Chrome, TargetOs::Windows, 12345);
    let b = FingerprintSpec::preset(TargetBrowser::Chrome, TargetOs::Windows, 12345);
    assert_eq!(a, b);
    assert!(a.screen.pixel_ratio_f64() > 0.0);
}

#[test]
fn header_policy_normalizes_and_strips_client_hints() {
    let chrome = FingerprintSpec::preset(TargetBrowser::Chrome, TargetOs::Windows, 7);
    let chrome_policy = HeaderPolicy::from_fingerprint(&chrome);
    assert!(!chrome_policy.strip_client_hints);
    assert!(chrome_policy.client_hints.is_some());

    let mut headers = HeaderMap::new();
    chrome_policy.normalize(&mut headers);
    assert_eq!(
        headers.get(USER_AGENT).and_then(|v| v.to_str().ok()),
        Some(chrome.user_agent.as_str())
    );
    assert_eq!(
        headers.get(ACCEPT_LANGUAGE).and_then(|v| v.to_str().ok()),
        Some(chrome.accept_language.as_str())
    );
    assert!(headers.contains_key("sec-ch-ua"));
    assert!(headers.contains_key("sec-ch-ua-platform"));

    let safari = FingerprintSpec::preset(TargetBrowser::Safari, TargetOs::MacOs, 7);
    let safari_policy = HeaderPolicy::from_fingerprint(&safari);
    assert!(safari_policy.strip_client_hints);
    assert!(safari_policy.client_hints.is_none());

    let mut safari_headers = HeaderMap::new();
    safari_headers.insert(
        HeaderName::from_static("sec-ch-ua"),
        HeaderValue::from_static("\"Chromium\";v=\"134\""),
    );
    safari_headers.insert(
        HeaderName::from_static("x-client-data"),
        HeaderValue::from_static("abc"),
    );
    safari_policy.normalize(&mut safari_headers);
    assert!(!safari_headers.contains_key("sec-ch-ua"));
    assert!(!safari_headers.contains_key("x-client-data"));
}

#[test]
fn profile_id_validation_rejects_traversal_and_invalid_chars() {
    assert!(validate_profile_id(&ProfileId::new()).is_ok());
    assert!(validate_profile_id(&ProfileId::from("profile_01-a")).is_ok());

    for bad in ["", ".", "..", "../etc", "a/b", "a\\b", "id with space", "a\0b"] {
        let err = validate_profile_id(&ProfileId::from(bad)).unwrap_err();
        assert!(matches!(err, CoreError::InvalidProfileId(_)));
    }
}

#[test]
fn proxy_validation_rejects_injection_and_oversized_socks5_creds() {
    assert!(validate_proxy_config(&ProxyConfig::direct()).is_ok());

    let mut cfg = ProxyConfig {
        protocol: ProxyProtocol::Http,
        host: "127.0.0.1".to_string(),
        port: 8080,
        username: Some("user".to_string()),
        password: Some("pass".to_string()),
        tls_mitm: true,
    };
    assert!(validate_proxy_config(&cfg).is_ok());

    cfg.host = "".to_string();
    assert!(matches!(
        validate_proxy_config(&cfg),
        Err(CoreError::InvalidProxyHost(_))
    ));

    cfg.host = "127.0.0.1".to_string();
    cfg.port = 0;
    assert!(matches!(
        validate_proxy_config(&cfg),
        Err(CoreError::InvalidProxyPort)
    ));

    cfg.port = 8080;
    cfg.host = "proxy.local\r\nEvil: 1".to_string();
    assert!(matches!(
        validate_proxy_config(&cfg),
        Err(CoreError::InvalidProxyHost(_))
    ));

    cfg.host = "proxy.local".to_string();
    cfg.username = Some("bad\nuser".to_string());
    assert!(matches!(
        validate_proxy_config(&cfg),
        Err(CoreError::InvalidProxyCredentials(_))
    ));

    cfg.username = Some("user".to_string());
    cfg.password = Some("bad\0pass".to_string());
    assert!(matches!(
        validate_proxy_config(&cfg),
        Err(CoreError::InvalidProxyCredentials(_))
    ));

    cfg.protocol = ProxyProtocol::Socks5;
    cfg.password = Some("x".repeat(255));
    assert!(validate_proxy_config(&cfg).is_ok());

    cfg.password = Some("x".repeat(256));
    assert!(matches!(
        validate_proxy_config(&cfg),
        Err(CoreError::InvalidProxyCredentials(_))
    ));

    cfg.password = Some("ok".to_string());
    cfg.username = Some("y".repeat(256));
    assert!(matches!(
        validate_proxy_config(&cfg),
        Err(CoreError::InvalidProxyCredentials(_))
    ));
}

#[test]
fn ipv6_bracket_stripping_works() {
    assert_eq!(strip_ipv6_brackets("[::1]"), "::1");
    assert_eq!(strip_ipv6_brackets("127.0.0.1"), "127.0.0.1");
}

#[test]
fn profile_validation_and_tag_normalization() {
    let mut profile = Profile::new("  Work Profile  ", TargetBrowser::Chrome, TargetOs::MacOs);
    profile.tags = vec![
        " shop ".to_string(),
        "".to_string(),
        "shop".to_string(),
        "eu".to_string(),
    ];
    profile.folder = Some("  Team A ".to_string());
    normalize_profile(&mut profile);

    assert_eq!(profile.name, "Work Profile");
    assert_eq!(profile.folder.as_deref(), Some("Team A"));
    assert_eq!(profile.tags, vec!["shop".to_string(), "eu".to_string()]);
    assert!(validate_profile(&profile).is_ok());

    profile.name = "   ".to_string();
    assert!(matches!(
        validate_profile(&profile),
        Err(CoreError::EmptyProfileName)
    ));

    profile.name = "Work".to_string();
    profile.fingerprint.user_agent = "".to_string();
    assert!(matches!(
        validate_profile(&profile),
        Err(CoreError::EmptyUserAgent)
    ));

    profile.fingerprint.user_agent = "Mozilla/5.0".to_string();
    profile.fingerprint.timezone = " ".to_string();
    assert!(matches!(
        validate_profile(&profile),
        Err(CoreError::EmptyTimezone)
    ));

    assert_eq!(
        normalize_tags(&[" a ".into(), "b".into(), "a".into(), "   ".into()]),
        vec!["a", "b"]
    );
}

#[test]
fn profile_paths_create_and_remove_isolated_dirs() {
    let tmp = TempDir::new().expect("tempdir");
    let id = ProfileId::from("prof-123");
    let paths = ProfilePaths::for_profile(tmp.path(), &id).expect("valid paths");

    assert_eq!(paths.root_dir, tmp.path().join("profiles").join("prof-123"));
    paths.ensure_dirs().expect("ensure dirs");

    assert!(paths.browser_data_dir.is_dir());
    assert!(paths.cache_dir.is_dir());
    assert!(paths.extension_dir.is_dir());
    assert!(paths.firefox_dir.is_dir());
    assert!(paths.certs_dir.is_dir());

    paths.remove_all().expect("remove dirs");
    assert!(!paths.root_dir.exists());

    let bad = ProfilePaths::for_profile(tmp.path(), &ProfileId::from("../escape"));
    assert!(matches!(bad, Err(CoreError::InvalidProfileId(_))));
    assert!(!AppDirs::default_data_root().as_os_str().is_empty());
}

#[test]
fn profile_validation_rejects_control_chars_in_fingerprint_fields() {
    let base = Profile::new("Clean", TargetBrowser::Chrome, TargetOs::Windows);

    let mut bad_ua = base.clone();
    bad_ua.fingerprint.user_agent.push_str("\r\nX-Injected: 1");
    assert!(matches!(
        validate_profile(&bad_ua),
        Err(CoreError::InvalidConfig(_))
    ));

    let mut bad_lang = base.clone();
    bad_lang.fingerprint.accept_language = "en-US\nEvil: 1".to_string();
    assert!(matches!(
        validate_profile(&bad_lang),
        Err(CoreError::InvalidConfig(_))
    ));

    let mut bad_locale = base.clone();
    bad_locale.fingerprint.locale = "en-US\r".to_string();
    assert!(matches!(
        validate_profile(&bad_locale),
        Err(CoreError::InvalidConfig(_))
    ));

    let mut bad_tz = base;
    bad_tz.fingerprint.timezone = "America/New_York\0".to_string();
    assert!(matches!(
        validate_profile(&bad_tz),
        Err(CoreError::InvalidConfig(_))
    ));
}
