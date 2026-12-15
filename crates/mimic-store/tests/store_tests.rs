use mimic_core::{
    Profile, ProfileFilter, ProfileId, ProfilePaths, ProfileSort, ProxyConfig, ProxyPreset,
    ProxyProtocol, TargetBrowser, TargetOs,
};
use mimic_store::{ProfileStore, StoreError};
use tempfile::TempDir;

fn sample_profile(name: &str, browser: TargetBrowser, os: TargetOs) -> Profile {
    let mut profile = Profile::new(name, browser, os);
    profile.folder = Some("  Team A  ".to_string());
    profile.tags = vec![
        " alpha ".to_string(),
        "beta".to_string(),
        "alpha".to_string(),
        "   ".to_string(),
    ];
    profile.notes = "Primary account".to_string();
    profile.proxy = ProxyConfig {
        protocol: ProxyProtocol::Socks5,
        host: "proxy.example.net".to_string(),
        port: 1080,
        username: Some("user1".to_string()),
        password: Some("pass1".to_string()),
        tls_mitm: true,
    };
    profile
}

#[test]
fn crud_round_trip_and_disk_reopen() {
    let dir = TempDir::new().expect("temp dir");
    let db_path = dir.path().join("db").join("mimic.db");

    let mut profile = sample_profile("  Work Profile  ", TargetBrowser::Chrome, TargetOs::Windows);
    let id = profile.id.clone();

    {
        let store = ProfileStore::open(&db_path).expect("open store");
        store.create_profile(&profile).expect("create profile");
        assert_eq!(store.total_profiles_count().expect("count"), 1);

        let loaded = store.get_profile(&id).expect("get").expect("exists");
        assert_eq!(loaded.name, "Work Profile");
        assert_eq!(loaded.folder.as_deref(), Some("Team A"));
        assert_eq!(loaded.tags, vec!["alpha", "beta"]);
        assert_eq!(loaded.proxy.host, "proxy.example.net");

        profile.name = "Updated Profile".to_string();
        profile.tags = vec!["gamma".to_string()];
        profile.updated_at += 10;
        store.update_profile(&profile).expect("update profile");
    }

    let reopened = ProfileStore::open(&db_path).expect("reopen store");
    let loaded = reopened.get_profile(&id).expect("get").expect("exists");
    assert_eq!(loaded.name, "Updated Profile");
    assert_eq!(loaded.tags, vec!["gamma"]);

    let paths = ProfilePaths::for_profile(dir.path(), &id).expect("paths");
    paths.ensure_dirs().expect("create dirs");
    assert!(paths.root_dir.exists());

    assert!(
        reopened
            .delete_profile_with_data(&id, &paths)
            .expect("delete with data")
    );
    assert!(!paths.root_dir.exists());
    assert!(reopened.get_profile(&id).expect("get").is_none());
    assert!(!reopened.delete_profile(&id).expect("delete missing"));
}

#[test]
fn folders_tags_launch_and_validation() {
    let store = ProfileStore::open_in_memory().expect("in memory");

    let mut p1 = sample_profile("First", TargetBrowser::Safari, TargetOs::MacOs);
    p1.folder = Some("Marketing".to_string());
    p1.tags = vec!["eu".to_string(), "vip".to_string()];
    p1.created_at = 100;
    p1.updated_at = 100;

    let mut p2 = sample_profile("Second", TargetBrowser::Firefox, TargetOs::Linux);
    p2.folder = Some("Ads".to_string());
    p2.tags = vec!["us".to_string(), "vip".to_string()];
    p2.created_at = 200;
    p2.updated_at = 200;

    store.create_profile(&p1).expect("create p1");
    store.create_profile(&p2).expect("create p2");

    assert_eq!(
        store.list_folders().expect("folders"),
        vec!["Ads".to_string(), "Marketing".to_string()]
    );
    assert_eq!(
        store.list_tags().expect("tags"),
        vec!["eu".to_string(), "us".to_string(), "vip".to_string()]
    );

    store.mark_launched(&p1.id, 500).expect("mark launched");
    let listed = store
        .list_profiles(&ProfileFilter::default())
        .expect("list recent");
    assert_eq!(listed[0].id, p1.id);
    assert_eq!(listed[0].last_launched_at, Some(500));

    let missing = ProfileId::from("non-existent");
    assert!(matches!(
        store.mark_launched(&missing, 600),
        Err(StoreError::NotFound(_))
    ));

    let mut bad = sample_profile("   ", TargetBrowser::Chrome, TargetOs::Linux);
    assert!(matches!(
        store.create_profile(&bad),
        Err(StoreError::Core(_))
    ));

    bad.name = "Valid".to_string();
    bad.proxy.port = 0;
    assert!(matches!(
        store.create_profile(&bad),
        Err(StoreError::Core(_))
    ));

    bad.id = missing;
    bad.proxy.port = 8080;
    assert!(matches!(
        store.update_profile(&bad),
        Err(StoreError::NotFound(_))
    ));
}

#[test]
fn query_filtering_unicode_and_sorting() {
    let store = ProfileStore::open_in_memory().expect("in memory");

    let mut p1 = sample_profile("Alpha Москва", TargetBrowser::Chrome, TargetOs::MacOs);
    p1.notes = "Checkout 100% ready".to_string();
    p1.tags = vec!["Магазин".to_string()];
    p1.proxy.host = "gate-west.internal".to_string();

    let mut p2 = sample_profile("Beta Berlin", TargetBrowser::Edge, TargetOs::Windows);
    p2.notes = "Standard note".to_string();
    p2.tags = vec!["search".to_string()];
    p2.proxy = ProxyConfig::direct();

    store.create_profile(&p1).expect("create p1");
    store.create_profile(&p2).expect("create p2");

    let by_cyrillic_name = store
        .list_profiles(&ProfileFilter {
            query: "моск".to_string(),
            ..Default::default()
        })
        .expect("cyrillic name");
    assert_eq!(by_cyrillic_name.len(), 1);
    assert_eq!(by_cyrillic_name[0].id, p1.id);

    let by_cyrillic_tag = store
        .list_profiles(&ProfileFilter {
            query: "магаз".to_string(),
            ..Default::default()
        })
        .expect("cyrillic tag");
    assert_eq!(by_cyrillic_tag.len(), 1);
    assert_eq!(by_cyrillic_tag[0].id, p1.id);

    let by_host = store
        .list_profiles(&ProfileFilter {
            query: "GATE-WEST".to_string(),
            ..Default::default()
        })
        .expect("host");
    assert_eq!(by_host.len(), 1);
    assert_eq!(by_host[0].id, p1.id);

    let by_percent = store
        .list_profiles(&ProfileFilter {
            query: "100%".to_string(),
            ..Default::default()
        })
        .expect("escaped percent");
    assert_eq!(by_percent.len(), 1);
    assert_eq!(by_percent[0].id, p1.id);

    let desc = store
        .list_profiles(&ProfileFilter {
            sort: ProfileSort::NameDesc,
            ..Default::default()
        })
        .expect("name desc");
    assert_eq!(desc.iter().map(|p| p.id.clone()).collect::<Vec<_>>(), vec![p2.id, p1.id]);
}

#[test]
fn proxy_preset_crud() {
    let store = ProfileStore::open_in_memory().expect("in memory");
    let preset = ProxyPreset {
        id: "preset-1".to_string(),
        name: "DE Residential".to_string(),
        config: ProxyConfig {
            protocol: ProxyProtocol::Http,
            host: "de.proxy.local".to_string(),
            port: 8080,
            username: Some("u".to_string()),
            password: Some("p".to_string()),
            tls_mitm: true,
        },
        created_at: 1_700_000_000,
    };
    store.save_proxy_preset(&preset).expect("save preset");

    let mut updated = preset.clone();
    updated.name = "DE Updated".to_string();
    store.save_proxy_preset(&updated).expect("upsert preset");

    let list = store.list_proxy_presets().expect("list presets");
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].name, "DE Updated");

    assert!(store.delete_proxy_preset("preset-1").expect("delete preset"));
    assert!(!store.delete_proxy_preset("preset-1").expect("delete missing"));
}

#[test]
fn escaped_strings_and_pagination_round_trip() {
    let store = ProfileStore::open_in_memory().expect("in memory");

    let mut p1 = sample_profile("First \"Quoted\"", TargetBrowser::Chrome, TargetOs::MacOs);
    p1.tags = vec!["tag\"1".to_string(), "line\\2".to_string()];
    p1.fingerprint.webgl.renderer = "Renderer \"Custom\" \\ GL".to_string();
    p1.created_at = 10;
    p1.updated_at = 10;

    let mut p2 = sample_profile("Second", TargetBrowser::Edge, TargetOs::Windows);
    p2.created_at = 20;
    p2.updated_at = 20;

    let mut p3 = sample_profile("Third", TargetBrowser::Firefox, TargetOs::Linux);
    p3.created_at = 30;
    p3.updated_at = 30;

    store.create_profile(&p1).expect("create p1");
    store.create_profile(&p2).expect("create p2");
    store.create_profile(&p3).expect("create p3");

    let loaded = store.get_profile(&p1.id).expect("get").expect("exists");
    assert_eq!(loaded.tags, p1.tags);
    assert_eq!(
        loaded.fingerprint.webgl.renderer,
        "Renderer \"Custom\" \\ GL"
    );

    let paged = store
        .list_profiles(&ProfileFilter {
            sort: ProfileSort::NameAsc,
            limit: Some(1),
            offset: 1,
            ..Default::default()
        })
        .expect("paged");
    assert_eq!(paged.len(), 1);
    assert_eq!(paged[0].id, p2.id);

    let offset_only = store
        .list_profiles(&ProfileFilter {
            sort: ProfileSort::NameAsc,
            limit: None,
            offset: 1,
            ..Default::default()
        })
        .expect("offset without limit");
    assert_eq!(offset_only.len(), 2);
}
