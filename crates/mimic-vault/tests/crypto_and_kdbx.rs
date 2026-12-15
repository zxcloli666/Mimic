use chrono::Utc;
use mimic_vault::aes256::Aes256;
use mimic_vault::kdbx_format::{
    KDBX_MAGIC, KDBX_VERSION_3_1, decrypt_kdbx, encrypt_kdbx_with_rounds,
};
use mimic_vault::kdbx_xml::parse_kdbx_xml;
use mimic_vault::salsa20::Salsa20;
use mimic_vault::{VaultEntry, VaultError, VaultManager};
use std::fs;
use tempfile::TempDir;

#[test]
fn aes256_matches_nist_fips197_appendix_c3() {
    let key: [u8; 32] = [
        0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0x0e,
        0x0f, 0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x1b, 0x1c, 0x1d,
        0x1e, 0x1f,
    ];
    let plaintext: [u8; 16] = [
        0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd, 0xee,
        0xff,
    ];
    let expected: [u8; 16] = [
        0x8e, 0xa2, 0xb7, 0xca, 0x51, 0x67, 0x45, 0xbf, 0xea, 0xfc, 0x49, 0x90, 0x4b, 0x49, 0x60,
        0x89,
    ];

    let aes = Aes256::new(&key);
    let mut block = plaintext;
    aes.encrypt_block(&mut block);
    assert_eq!(block, expected);

    aes.decrypt_block(&mut block);
    assert_eq!(block, plaintext);

    let iv = [0x42u8; 16];
    let msg = b"Mimic KeePass CBC round-trip payload 1234567890!";
    let ct = aes.cbc_encrypt(&iv, msg);
    assert_eq!(ct.len() % 16, 0);
    let dec = aes.cbc_decrypt(&iv, &ct).unwrap();
    assert_eq!(dec, msg);
}

#[test]
fn salsa20_matches_official_specification_vector() {
    let key: [u8; 32] = [
        0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00,
    ];
    let nonce = [0u8; 8];
    let expected_first_16: [u8; 16] = [
        0xE3, 0xBE, 0x8F, 0xDD, 0x8B, 0xEC, 0xA2, 0xE3, 0xEA, 0x8E, 0xF9, 0x47, 0x5B, 0x29, 0xA6,
        0xE7,
    ];

    let mut s = Salsa20::new(&key, &nonce);
    let mut buf = [0u8; 64];
    s.apply_keystream(&mut buf);
    assert_eq!(&buf[..16], &expected_first_16);

    let mut s_stream = Salsa20::new(&key, &nonce);
    let mut part1 = [0u8; 7];
    let mut part2 = [0u8; 9];
    s_stream.apply_keystream(&mut part1);
    s_stream.apply_keystream(&mut part2);
    assert_eq!(&part1[..], &expected_first_16[..7]);
    assert_eq!(&part2[..], &expected_first_16[7..16]);
}

#[test]
fn kdbx_31_encrypt_decrypt_round_trip_and_magic_header() {
    let entries = vec![
        VaultEntry {
            id: "550e8400-e29b-41d4-a716-446655440000".to_string(),
            title: "GitHub <Main> & \"Work\"".to_string(),
            url: "https://github.com/login".to_string(),
            username: "dev@example.com".to_string(),
            password: "S3cr3t!P@ss<&>'\"Русский".to_string(),
            notes: "2FA backup & recovery".to_string(),
            profile_id: Some("prof-1".to_string()),
            updated_at: Utc::now(),
        },
        VaultEntry {
            id: "6ba7b810-9dad-11d1-80b4-00c04fd430c8".to_string(),
            title: "Global Mail".to_string(),
            url: "https://mail.example.org".to_string(),
            username: "alice".to_string(),
            password: "another-strong-password-99".to_string(),
            notes: String::new(),
            profile_id: None,
            updated_at: Utc::now(),
        },
    ];

    let blob = encrypt_kdbx_with_rounds(&entries, "master-pass-123!", 5_000).unwrap();
    assert_eq!(&blob[..8], &KDBX_MAGIC);
    let ver = u32::from_le_bytes([blob[8], blob[9], blob[10], blob[11]]);
    assert_eq!(ver, KDBX_VERSION_3_1);

    let blob_str = String::from_utf8_lossy(&blob);
    assert!(!blob_str.contains("S3cr3t!P@ss"));
    assert!(!blob_str.contains("dev@example.com"));

    let decoded = decrypt_kdbx(&blob, "master-pass-123!").unwrap();
    assert_eq!(decoded.len(), 2);
    assert_eq!(decoded[0].id, entries[0].id);
    assert_eq!(decoded[0].title, entries[0].title);
    assert_eq!(decoded[0].url, entries[0].url);
    assert_eq!(decoded[0].username, entries[0].username);
    assert_eq!(decoded[0].password, entries[0].password);
    assert_eq!(decoded[0].notes, entries[0].notes);
    assert_eq!(decoded[0].profile_id, entries[0].profile_id);
    assert_eq!(decoded[1].password, entries[1].password);
    assert_eq!(decoded[1].profile_id, None);

    let wrong = decrypt_kdbx(&blob, "wrong-password");
    assert!(matches!(wrong, Err(VaultError::InvalidPassword)));
}

#[test]
fn xml_parser_keeps_salsa20_synced_across_history_entries() {
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD as BASE64;

    let seed = [7u8; 32];
    let mut enc = Salsa20::for_kdbx_protected_stream(&seed);
    let mut p1 = b"first-pass".to_vec();
    enc.apply_keystream(&mut p1);
    let mut hist = b"old-history-password".to_vec();
    enc.apply_keystream(&mut hist);
    let mut p2 = b"second-pass".to_vec();
    enc.apply_keystream(&mut p2);

    let xml = format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<KeePassFile><Root><Group><Name>Root</Name>
  <Entry>
    <String><Key>Title</Key><Value>One</Value></String>
    <String><Key>Password</Key><Value Protected="True">{}</Value></String>
    <History><Entry>
      <String><Key>Password</Key><Value Protected="True">{}</Value></String>
    </Entry></History>
  </Entry>
  <Entry>
    <String><Key>Title</Key><Value>Two</Value></String>
    <String><Key>Password</Key><Value Protected="True">{}</Value></String>
  </Entry>
</Group></Root></KeePassFile>"#,
        BASE64.encode(p1),
        BASE64.encode(hist),
        BASE64.encode(p2)
    );

    let mut dec = Salsa20::for_kdbx_protected_stream(&seed);
    let parsed = parse_kdbx_xml(&xml, Some(&mut dec)).unwrap();
    assert_eq!(parsed.entries.len(), 2);
    assert_eq!(parsed.entries[0].password, "first-pass");
    assert_eq!(parsed.entries[1].password, "second-pass");
}

#[test]
fn vault_manager_lifecycle_url_matching_and_import_export() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("vault/mimic.kdbx");
    let mgr = VaultManager::new(path.clone());

    assert!(!mgr.status().exists);
    assert!(!mgr.status().unlocked);

    let st = mgr.create_vault("CorrectHorse!42").unwrap();
    assert!(st.exists && st.unlocked && st.entry_count == 0);

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }

    let global = mgr
        .save_entry(VaultEntry {
            id: String::new(),
            title: "Google Global".into(),
            url: "https://google.com".into(),
            username: "global@gmail.com".into(),
            password: "global-pw".into(),
            notes: String::new(),
            profile_id: None,
            updated_at: Utc::now(),
        })
        .unwrap();
    let scoped = mgr
        .save_entry(VaultEntry {
            id: String::new(),
            title: "Google Work".into(),
            url: "https://accounts.google.com/signin".into(),
            username: "work@gmail.com".into(),
            password: "work-pw".into(),
            notes: String::new(),
            profile_id: Some("p1".into()),
            updated_at: Utc::now(),
        })
        .unwrap();
    let other_profile = mgr
        .save_entry(VaultEntry {
            id: String::new(),
            title: "Google Other".into(),
            url: "https://accounts.google.com".into(),
            username: "other@gmail.com".into(),
            password: "other-pw".into(),
            notes: String::new(),
            profile_id: Some("p2".into()),
            updated_at: Utc::now(),
        })
        .unwrap();

    let matched = mgr
        .match_url("https://accounts.google.com/v3/signin", Some("p1"))
        .unwrap();
    assert_eq!(matched.len(), 2);
    assert_eq!(matched[0].id, scoped.id);
    assert_eq!(matched[1].id, global.id);

    let only_global = mgr.list_entries(None, Some("")).unwrap();
    assert_eq!(only_global.len(), 1);
    assert_eq!(only_global[0].id, global.id);

    let export_path = dir.path().join("exported.kdbx");
    mgr.export_kdbx(&export_path).unwrap();
    assert_eq!(&fs::read(&export_path).unwrap()[..8], &KDBX_MAGIC);

    mgr.lock();
    assert!(matches!(mgr.list_entries(None, None), Err(VaultError::Locked)));
    assert!(matches!(mgr.unlock("bad"), Err(VaultError::InvalidPassword)));
    assert_eq!(mgr.unlock("CorrectHorse!42").unwrap().entry_count, 3);

    assert!(mgr.delete_entry(&other_profile.id).unwrap());
    assert_eq!(mgr.status().entry_count, 2);

    let second = VaultManager::new(dir.path().join("second.kdbx"));
    second.create_vault("SecondMaster!99").unwrap();
    let imported = second.import_kdbx(&export_path, "CorrectHorse!42").unwrap();
    assert_eq!(imported, 3);
    assert_eq!(second.list_entries(None, None).unwrap().len(), 3);
}
