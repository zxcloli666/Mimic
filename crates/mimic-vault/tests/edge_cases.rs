use chrono::Utc;
use mimic_vault::kdbx_format::{decrypt_kdbx, encrypt_kdbx_with_rounds};
use mimic_vault::{VaultEntry, VaultManager, generate_password};
use tempfile::TempDir;

#[test]
fn tampered_kdbx_header_or_body_is_rejected() {
    let entries = vec![VaultEntry {
        id: "550e8400-e29b-41d4-a716-446655440000".into(),
        title: "Test".into(),
        url: "https://example.com".into(),
        username: "u".into(),
        password: "p".into(),
        notes: String::new(),
        profile_id: None,
        updated_at: Utc::now(),
    }];
    let blob = encrypt_kdbx_with_rounds(&entries, "pw", 2_000).unwrap();

    let mut bad_magic = blob.clone();
    bad_magic[0] ^= 0xFF;
    assert!(decrypt_kdbx(&bad_magic, "pw").is_err());

    let mut bad_body = blob.clone();
    let last = bad_body.len() - 1;
    bad_body[last] ^= 0x01;
    assert!(decrypt_kdbx(&bad_body, "pw").is_err());
}

#[test]
fn password_generator_enforces_character_classes_and_bounds() {
    let strong = generate_password(20, true);
    assert_eq!(strong.len(), 20);
    assert!(strong.chars().any(|c| c.is_ascii_lowercase()));
    assert!(strong.chars().any(|c| c.is_ascii_uppercase()));
    assert!(strong.chars().any(|c| c.is_ascii_digit()));
    assert!(strong.chars().any(|c| !c.is_ascii_alphanumeric()));

    let alnum = generate_password(16, false);
    assert_eq!(alnum.len(), 16);
    assert!(alnum.chars().all(|c| c.is_ascii_alphanumeric()));

    assert_eq!(generate_password(2, true).len(), 8);
    assert_eq!(generate_password(500, true).len(), 128);
}

#[test]
fn url_matching_handles_two_part_tlds_and_cross_process_reload() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("shared.kdbx");

    let mgr_a = VaultManager::new(path.clone());
    let mgr_b = VaultManager::new(path);
    mgr_a.create_vault("SharedMaster!1").unwrap();
    mgr_b.unlock("SharedMaster!1").unwrap();

    mgr_a
        .save_entry(VaultEntry {
            id: String::new(),
            title: "UK Bank".into(),
            url: "https://login.bank.co.uk".into(),
            username: "ukuser".into(),
            password: "uk-password".into(),
            notes: String::new(),
            profile_id: None,
            updated_at: Utc::now(),
        })
        .unwrap();

    let hit = mgr_b.match_url("https://app.bank.co.uk/dashboard", None).unwrap();
    assert_eq!(hit.len(), 1);
    assert_eq!(hit[0].username, "ukuser");

    let miss = mgr_b.match_url("https://other.co.uk/login", None).unwrap();
    assert!(miss.is_empty());

    let ip_miss = mgr_b.match_url("http://127.0.0.1:8080", None).unwrap();
    assert!(ip_miss.is_empty());
}
