use mimic_core::{
    Profile, ProfileFilter, ProxyConfig, ProxyProtocol, TargetBrowser, TargetOs,
};
use mimic_store::ProfileStore;
use std::time::Instant;
use tempfile::TempDir;

#[test]
fn scale_1250_profiles_under_50ms() {
    let dir = TempDir::new().expect("temp dir");
    let db_path = dir.path().join("scale.db");
    let store = ProfileStore::open(&db_path).expect("open store");

    let browsers = [
        TargetBrowser::Chrome,
        TargetBrowser::Safari,
        TargetBrowser::Edge,
        TargetBrowser::Firefox,
    ];
    let oses = [TargetOs::MacOs, TargetOs::Windows, TargetOs::Linux];

    for i in 0..1250usize {
        let browser = browsers[i % browsers.len()];
        let os = oses[i % oses.len()];
        let mut profile = Profile::new(format!("Profile {i:04}"), browser, os);
        profile.folder = Some(format!("Folder {}", i % 10));
        profile.tags = vec![format!("tag-{}", i % 15), "shared".to_string()];
        profile.notes = format!("Account batch {}", i % 25);
        profile.created_at = 1_700_000_000 + i as i64;
        profile.updated_at = 1_700_000_000 + i as i64;
        if i % 3 == 0 {
            profile.proxy = ProxyConfig {
                protocol: ProxyProtocol::Socks5,
                host: format!("socks-{}.node.net", i % 50),
                port: 1080,
                username: Some("u".to_string()),
                password: Some("p".to_string()),
                tls_mitm: true,
            };
        }
        store.create_profile(&profile).expect("insert scale profile");
    }

    drop(store);
    let reopened = ProfileStore::open(&db_path).expect("reopen scale db");
    assert_eq!(reopened.total_profiles_count().expect("total"), 1250);

    let start_all = Instant::now();
    let all = reopened
        .list_profiles(&ProfileFilter::default())
        .expect("list all 1250");
    let elapsed_all = start_all.elapsed();
    assert_eq!(all.len(), 1250);

    let filter = ProfileFilter {
        query: "socks-12".to_string(),
        browser: Some(TargetBrowser::Chrome),
        ..Default::default()
    };
    let start_filtered = Instant::now();
    let filtered = reopened.list_profiles(&filter).expect("filtered");
    let count = reopened.count_profiles(&filter).expect("count filtered");
    let elapsed_filtered = start_filtered.elapsed();
    assert_eq!(filtered.len(), count);
    assert!(!filtered.is_empty());
    assert!(
        elapsed_all.as_millis() < 50,
        "list_profiles(all 1250) took {:?}",
        elapsed_all
    );
    assert!(
        elapsed_filtered.as_millis() < 50,
        "filtered query took {:?}",
        elapsed_filtered
    );
}
