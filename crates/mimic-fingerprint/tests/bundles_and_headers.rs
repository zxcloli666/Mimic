use http::HeaderMap;
use http::header::{ACCEPT, ACCEPT_LANGUAGE, HeaderName, HeaderValue, USER_AGENT};
use mimic_core::{
    FingerprintSpec, HttpHeaderNormalizer, ProfileId, ProfilePaths, TargetBrowser, TargetOs,
    WebRtcMode,
};
use mimic_fingerprint::{
    HeaderProfile, generate_fingerprint_script, write_chromium_bundle, write_firefox_bundle,
};
use serde_json::Value;
use std::fs;
use tempfile::TempDir;

#[test]
fn header_profile_coherence_all_browsers_and_oses() {
    for os in [TargetOs::MacOs, TargetOs::Windows, TargetOs::Linux] {
        for browser in [
            TargetBrowser::Chrome,
            TargetBrowser::Edge,
            TargetBrowser::Safari,
            TargetBrowser::Firefox,
        ] {
            let mut spec = FingerprintSpec::preset(browser, os, 42);
            spec.locale = "ru-RU".to_string();
            spec.accept_language = "ru-RU,ru;q=0.9,en-US;q=0.8,en;q=0.7".to_string();

            let profile = HeaderProfile::from_fingerprint(&spec);
            let mut headers = HeaderMap::new();
            headers.insert(
                HeaderName::from_static("sec-ch-ua"),
                HeaderValue::from_static("\"Stale\";v=\"1\""),
            );
            headers.insert(
                HeaderName::from_static("sec-ch-ua-arch"),
                HeaderValue::from_static("\"x86\""),
            );
            headers.insert(
                HeaderName::from_static("x-client-data"),
                HeaderValue::from_static("CIu2yQE="),
            );

            profile.normalize(&mut headers);

            assert_eq!(headers[USER_AGENT].to_str().unwrap(), spec.user_agent);
            assert_eq!(
                headers[ACCEPT_LANGUAGE].to_str().unwrap(),
                spec.accept_language
            );
            assert!(headers.contains_key(ACCEPT));

            match browser {
                TargetBrowser::Chrome | TargetBrowser::Edge => {
                    assert!(headers.contains_key("sec-ch-ua"));
                    assert!(headers.contains_key("sec-ch-ua-mobile"));
                    assert!(headers.contains_key("sec-ch-ua-platform"));
                }
                TargetBrowser::Safari | TargetBrowser::Firefox => {
                    assert!(!headers.contains_key("sec-ch-ua"));
                    assert!(!headers.contains_key("sec-ch-ua-arch"));
                    assert!(!headers.contains_key("x-client-data"));
                }
            }
        }
    }
}

#[test]
fn write_chromium_bundle_creates_valid_mv3_main_world_extension() {
    let dir = TempDir::new().unwrap();
    let paths = ProfilePaths::for_profile(dir.path(), &ProfileId::from("p-chrome-1")).unwrap();
    let mut spec = FingerprintSpec::preset(TargetBrowser::Chrome, TargetOs::Windows, 99);
    spec.timezone = "America/New_York".to_string();
    spec.locale = "en-US".to_string();

    let ext_dir = write_chromium_bundle(&paths, &spec).unwrap();
    assert_eq!(ext_dir, paths.extension_dir);

    let manifest_raw = fs::read_to_string(ext_dir.join("manifest.json")).unwrap();
    let manifest: Value = serde_json::from_str(&manifest_raw).unwrap();
    assert_eq!(manifest["manifest_version"], 3);
    assert_eq!(
        manifest["permissions"],
        serde_json::json!([
            "declarativeNetRequest",
            "declarativeNetRequestWithHostAccess",
            "tabs",
            "activeTab",
            "storage"
        ])
    );
    assert_eq!(manifest["host_permissions"], serde_json::json!(["<all_urls>"]));
    assert_eq!(
        manifest["declarative_net_request"]["rule_resources"][0],
        serde_json::json!({
            "id": "mimic_headers",
            "enabled": true,
            "path": "rules.json"
        })
    );
    assert_eq!(manifest["chrome_url_overrides"]["newtab"], "newtab.html");

    let cs = &manifest["content_scripts"][0];
    assert_eq!(cs["run_at"], "document_start");
    assert_eq!(cs["all_frames"], true);
    assert_eq!(cs["match_about_blank"], true);
    assert_eq!(cs["match_origin_as_fallback"], true);
    assert_eq!(cs["world"], "MAIN");
    assert_eq!(cs["matches"][0], "<all_urls>");
    assert_eq!(cs["js"][0], "fingerprint.js");

    let script = fs::read_to_string(ext_dir.join("fingerprint.js")).unwrap();
    assert_eq!(script, generate_fingerprint_script(&spec));
    assert!(!script.is_empty());

    let newtab_html = fs::read_to_string(ext_dir.join("newtab.html")).unwrap();
    let newtab_css = fs::read_to_string(ext_dir.join("newtab.css")).unwrap();
    let newtab_js = fs::read_to_string(ext_dir.join("newtab.js")).unwrap();
    assert!(newtab_html.contains("Chrome 134"));
    assert!(newtab_html.contains("Windows"));
    assert!(newtab_html.contains("America/New_York"));
    assert!(newtab_html.contains("en-US"));
    assert!(!newtab_html.contains("http://") && !newtab_html.contains("https://"));
    assert!(newtab_css.contains("prefers-color-scheme: dark"));
    assert!(!newtab_css.contains("http://") && !newtab_css.contains("https://"));
    assert!(newtab_js.contains("resolveDestination"));
}

#[test]
fn chromium_dnr_rules_match_header_profile_for_all_browsers() {
    let dir = TempDir::new().unwrap();
    let expected_types = [
        "main_frame",
        "sub_frame",
        "xmlhttprequest",
        "script",
        "image",
        "stylesheet",
        "font",
        "media",
        "other",
        "ping",
        "csp_report",
        "websocket",
        "webtransport",
        "webbundle",
        "object",
    ];
    let stripped_ch = [
        "Sec-CH-UA",
        "Sec-CH-UA-Mobile",
        "Sec-CH-UA-Platform",
        "Sec-CH-UA-Platform-Version",
        "Sec-CH-UA-Full-Version",
        "Sec-CH-UA-Full-Version-List",
        "Sec-CH-UA-Arch",
        "Sec-CH-UA-Bitness",
        "Sec-CH-UA-Model",
        "Sec-CH-UA-WoW64",
    ];

    for (idx, (browser, os)) in [
        (TargetBrowser::Chrome, TargetOs::Windows),
        (TargetBrowser::Edge, TargetOs::Linux),
        (TargetBrowser::Safari, TargetOs::MacOs),
        (TargetBrowser::Firefox, TargetOs::Linux),
    ]
    .into_iter()
    .enumerate()
    {
        let paths =
            ProfilePaths::for_profile(dir.path(), &ProfileId::from(format!("dnr-{idx}"))).unwrap();
        let spec = FingerprintSpec::preset(browser, os, idx as u64 + 10);
        let profile = HeaderProfile::from_fingerprint(&spec);
        let ext_dir = write_chromium_bundle(&paths, &spec).unwrap();

        let rules_raw = fs::read_to_string(ext_dir.join("rules.json")).unwrap();
        let rules: Value = serde_json::from_str(&rules_raw).unwrap();
        let rule = &rules[0];
        assert_eq!(rule["id"], 1);
        assert_eq!(rule["action"]["type"], "modifyHeaders");

        let rtypes = rule["condition"]["resourceTypes"].as_array().unwrap();
        assert_eq!(rtypes.len(), expected_types.len());
        for expected in expected_types {
            assert!(rtypes.iter().any(|v| v == expected), "missing {expected}");
        }

        let ops = rule["action"]["requestHeaders"].as_array().unwrap();
        let find_op = |name: &str| ops.iter().find(|o| o["header"] == name);

        for op in ops {
            if op["operation"] == "remove" {
                assert!(op.get("value").is_none(), "remove op must not carry value");
            }
        }

        assert_eq!(find_op("User-Agent").unwrap()["operation"], "set");
        assert_eq!(find_op("User-Agent").unwrap()["value"], profile.user_agent());
        assert_eq!(find_op("Accept-Language").unwrap()["operation"], "set");
        assert_eq!(
            find_op("Accept-Language").unwrap()["value"],
            profile.accept_language()
        );
        assert_eq!(find_op("X-Client-Data").unwrap()["operation"], "remove");

        match browser {
            TargetBrowser::Chrome | TargetBrowser::Edge => {
                let hints = profile.client_hints().unwrap();
                assert_eq!(find_op("Sec-CH-UA").unwrap()["value"], hints.sec_ch_ua);
                assert_eq!(
                    find_op("Sec-CH-UA-Mobile").unwrap()["value"],
                    hints.sec_ch_ua_mobile
                );
                assert_eq!(
                    find_op("Sec-CH-UA-Platform").unwrap()["value"],
                    hints.sec_ch_ua_platform
                );
                assert_eq!(
                    find_op("Sec-CH-UA-Full-Version-List").unwrap()["value"],
                    profile.sec_ch_ua_full_version_list().unwrap()
                );
            }
            TargetBrowser::Safari | TargetBrowser::Firefox => {
                for ch in stripped_ch {
                    assert_eq!(
                        find_op(ch).unwrap()["operation"],
                        "remove",
                        "{browser:?} should strip {ch}"
                    );
                }
            }
        }
    }
}

#[test]
fn write_firefox_bundle_creates_user_js_and_mv2_extension() {
    for (mode, expected_enabled, expected_no_host) in [
        (WebRtcMode::Disabled, "false", None),
        (WebRtcMode::ProxyOnly, "true", Some("true")),
        (WebRtcMode::PublicOnly, "true", Some("false")),
    ] {
        let dir = TempDir::new().unwrap();
        let paths = ProfilePaths::for_profile(dir.path(), &ProfileId::from("p-ff-1")).unwrap();
        let mut spec = FingerprintSpec::preset(TargetBrowser::Firefox, TargetOs::Linux, 123);
        spec.locale = "ru-RU".to_string();
        spec.accept_language = "ru-RU,ru;q=0.9".to_string();
        spec.webrtc = mode;

        write_firefox_bundle(&paths, &spec, 44123).unwrap();

        let user_js = fs::read_to_string(paths.firefox_dir.join("user.js")).unwrap();
        assert!(user_js.contains("user_pref(\"network.proxy.type\", 1);"));
        assert!(user_js.contains("user_pref(\"network.proxy.http\", \"127.0.0.1\");"));
        assert!(user_js.contains("user_pref(\"network.proxy.http_port\", 44123);"));
        assert!(user_js.contains("user_pref(\"network.proxy.ssl\", \"127.0.0.1\");"));
        assert!(user_js.contains("user_pref(\"network.proxy.ssl_port\", 44123);"));
        assert!(user_js.contains("user_pref(\"network.proxy.no_proxies_on\", \"\");"));
        assert!(user_js.contains("user_pref(\"network.proxy.allow_hijacking_localhost\", true);"));
        assert!(user_js.contains("user_pref(\"network.proxy.socks_remote_dns\", true);"));
        assert!(user_js.contains(&format!(
            "user_pref(\"media.peerconnection.enabled\", {expected_enabled});"
        )));
        if let Some(no_host) = expected_no_host {
            assert!(user_js.contains(&format!(
                "user_pref(\"media.peerconnection.ice.no_host\", {no_host});"
            )));
        }

        let ext_dir = paths
            .firefox_dir
            .join("extensions")
            .join("mimic-fp@mimic.local");
        let manifest_raw = fs::read_to_string(ext_dir.join("manifest.json")).unwrap();
        let manifest: Value = serde_json::from_str(&manifest_raw).unwrap();
        assert_eq!(manifest["manifest_version"], 2);
        assert_eq!(
            manifest["browser_specific_settings"]["gecko"]["id"],
            "mimic-fp@mimic.local"
        );
        let cs = &manifest["content_scripts"][0];
        assert_eq!(cs["run_at"], "document_start");
        assert_eq!(cs["all_frames"], true);
        assert_eq!(cs["match_about_blank"], true);
        assert_eq!(cs["matches"][0], "<all_urls>");

        let ff_script = fs::read_to_string(ext_dir.join("fingerprint.js")).unwrap();
        assert!(ff_script.contains("wrappedJSObject"));
        assert!(ff_script.contains("createElement('script')"));
    }
}
