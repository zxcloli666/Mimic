use mimic_core::{
    Profile, ProfileFilter, ProfileSort, ProxyConfig, ProxyProtocol, TargetBrowser, TargetOs,
};
use mimic_store::ProfileStore;
use std::time::Instant;
use tempfile::TempDir;

#[test]
fn persists_1200_profiles_filters_sorts_and_queries_under_50ms() {
    let dir = TempDir::new().unwrap();
    let db_path = dir.path().join("mimic_scale.sqlite");
    let store = ProfileStore::open(&db_path).unwrap();

    let browsers = [
        TargetBrowser::Chrome,
        TargetBrowser::Safari,
        TargetBrowser::Edge,
        TargetBrowser::Firefox,
    ];
    let oses = [TargetOs::MacOs, TargetOs::Windows, TargetOs::Linux];
    let protocols = [
        ProxyProtocol::Direct,
        ProxyProtocol::Http,
        ProxyProtocol::Https,
        ProxyProtocol::Socks5,
    ];

    for i in 0..1200usize {
        let browser = browsers[i % browsers.len()];
        let os = oses[i % oses.len()];
        let proto = protocols[i % protocols.len()];

        let mut profile = Profile::new(format!("Acc-{i:04}"), browser, os);
        profile.folder = Some(format!("Group-{}", i % 8));
        profile.tags = vec![format!("tier-{}", i % 10), "prod".to_string()];
        profile.notes = format!("Worker batch {:02}", i % 20);
        profile.created_at = 1_700_000_000 + i as i64;
        profile.updated_at = 1_700_000_000 + i as i64;
        profile.proxy = if proto == ProxyProtocol::Direct {
            ProxyConfig::direct()
        } else {
            ProxyConfig {
                protocol: proto,
                host: format!("node-{}.proxy.local", i % 30),
                port: 8000 + (i % 100) as u16,
                username: Some(format!("u{}", i % 5)),
                password: Some("pw".to_string()),
                tls_mitm: true,
            }
        };
        store.create_profile(&profile).unwrap();
    }
    drop(store);

    let reopened = ProfileStore::open(&db_path).unwrap();
    assert_eq!(reopened.total_profiles_count().unwrap(), 1200);

    let t0 = Instant::now();
    let all = reopened.list_profiles(&ProfileFilter::default()).unwrap();
    let all_ms = t0.elapsed();
    assert_eq!(all.len(), 1200);
    assert!(all_ms.as_millis() < 50, "list all 1200 took {all_ms:?}");

    // Recent sort: highest updated_at first
    assert_eq!(all[0].name, "Acc-1199");
    assert_eq!(all[1199].name, "Acc-0000");

    // NameAsc and NameDesc
    let asc = reopened
        .list_profiles(&ProfileFilter {
            sort: ProfileSort::NameAsc,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(asc[0].name, "Acc-0000");
    assert_eq!(asc[1199].name, "Acc-1199");

    let desc = reopened
        .list_profiles(&ProfileFilter {
            sort: ProfileSort::NameDesc,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(desc[0].name, "Acc-1199");
    assert_eq!(desc[1199].name, "Acc-0000");

    // Combined folder + tag + browser + os + proxy + text query
    let t1 = Instant::now();
    let combined = ProfileFilter {
        query: "node-12".to_string(),
        folder: Some("Group-4".to_string()),
        tag: Some("tier-2".to_string()),
        browser: Some(TargetBrowser::Chrome),
        os: Some(TargetOs::MacOs),
        proxy_protocol: Some(ProxyProtocol::Direct),
        ..Default::default()
    };
    assert_eq!(reopened.list_profiles(&combined).unwrap().len(), 0);

    let active_filter = ProfileFilter {
        query: "node-10".to_string(),
        folder: Some("Group-2".to_string()),
        tag: Some("tier-0".to_string()),
        browser: Some(TargetBrowser::Edge),
        os: Some(TargetOs::Windows),
        proxy_protocol: Some(ProxyProtocol::Https),
        ..Default::default()
    };
    let matched = reopened.list_profiles(&active_filter).unwrap();
    let matched_count = reopened.count_profiles(&active_filter).unwrap();
    let filter_ms = t1.elapsed();
    assert_eq!(matched.len(), matched_count);
    assert!(!matched.is_empty());
    assert!(
        matched.iter().all(|p| {
            p.folder.as_deref() == Some("Group-2")
                && p.tags.iter().any(|t| t == "tier-0")
                && p.fingerprint.target_browser == TargetBrowser::Edge
                && p.fingerprint.target_os == TargetOs::Windows
                && p.proxy.protocol == ProxyProtocol::Https
                && p.proxy.host.contains("node-10")
        }),
        "filtered result violated predicate"
    );
    assert!(filter_ms.as_millis() < 50, "filtered query took {filter_ms:?}");

    assert_eq!(reopened.list_folders().unwrap().len(), 8);
    assert_eq!(reopened.list_tags().unwrap().len(), 11);
}
