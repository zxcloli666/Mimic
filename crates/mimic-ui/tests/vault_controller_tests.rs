use mimic_core::{Profile, ProfileFilter, ProfileId, TargetBrowser, TargetOs};
use mimic_launcher::{LaunchManager, RuntimeKind, SessionRecord, SessionRegistry};
use mimic_store::ProfileStore;
use mimic_ui::{UiController, UiPayload};
use tempfile::TempDir;

fn make_controller(dir: &TempDir) -> UiController {
    let store = ProfileStore::open(&dir.path().join("mimic.db")).unwrap();
    let launcher = LaunchManager::new(dir.path().to_path_buf());
    UiController::new(store, launcher, dir.path().to_path_buf())
}

#[tokio::test]
async fn vault_ipc_lifecycle_and_import_export() {
    let dir = TempDir::new().unwrap();
    let ctrl = make_controller(&dir);

    let st0 = ctrl
        .handle_json(r#"{"id":"v1","type":"vault_status"}"#)
        .await;
    assert!(st0.ok);
    let Some(UiPayload::VaultStatus(status0)) = st0.data else {
        panic!("expected vault status");
    };
    assert!(!status0.exists);
    assert!(!status0.unlocked);

    let created = ctrl
        .handle_json(r#"{"id":"v2","type":"vault_create","payload":{"master_password":"secret-master"}}"#)
        .await;
    assert!(created.ok, "vault_create failed: {:?}", created.error);
    let Some(UiPayload::VaultStatus(status1)) = created.data else {
        panic!("expected vault status");
    };
    assert!(status1.exists);
    assert!(status1.unlocked);

    let generated = ctrl
        .handle_json(r#"{"id":"v3","type":"vault_generate_password"}"#)
        .await;
    assert!(generated.ok);
    let Some(UiPayload::GeneratedPassword(gen_pw)) = generated.data else {
        panic!("expected generated password");
    };
    assert_eq!(gen_pw.password.len(), 20);

    let saved = ctrl
        .handle_json(&format!(
            r#"{{"id":"v4","type":"vault_save","payload":{{"title":"Example","url":"https://example.com/login","username":"alice","password":"{}","notes":"work","profile_id":"prof-1"}}}}"#,
            gen_pw.password
        ))
        .await;
    assert!(saved.ok, "vault_save failed: {:?}", saved.error);
    let Some(UiPayload::VaultEntry(entry)) = saved.data else {
        panic!("expected vault entry");
    };
    assert_eq!(entry.username, "alice");

    let listed = ctrl
        .handle_json(r#"{"id":"v5","type":"vault_list","payload":{"query":"example","profile_id":"prof-1"}}"#)
        .await;
    assert!(listed.ok);
    let Some(UiPayload::VaultEntries(entries)) = listed.data else {
        panic!("expected entries");
    };
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].id, entry.id);

    let export_path = dir.path().join("exported.kdbx");
    let exported = ctrl
        .handle_json(&format!(
            r#"{{"id":"v6","type":"vault_export_kdbx","payload":{{"dest_path":"{}"}}}}"#,
            export_path.to_string_lossy().replace('\\', "\\\\")
        ))
        .await;
    assert!(exported.ok, "export failed: {:?}", exported.error);
    assert!(export_path.exists());

    let locked = ctrl.handle_json(r#"{"id":"v7","type":"vault_lock"}"#).await;
    assert!(locked.ok);
    let Some(UiPayload::VaultStatus(status_locked)) = locked.data else {
        panic!("expected locked status");
    };
    assert!(!status_locked.unlocked);

    let wrong = ctrl
        .handle_json(r#"{"id":"v8","type":"vault_unlock","payload":{"master_password":"bad"}}"#)
        .await;
    assert!(!wrong.ok);

    let unlocked = ctrl
        .handle_json(r#"{"id":"v9","type":"vault_unlock","payload":{"master_password":"secret-master"}}"#)
        .await;
    assert!(unlocked.ok);

    let deleted = ctrl
        .handle_json(&format!(
            r#"{{"id":"v10","type":"vault_delete","payload":{{"id":"{}"}}}}"#,
            entry.id
        ))
        .await;
    assert_eq!(deleted.data, Some(UiPayload::Bool(true)));

    let dir2 = TempDir::new().unwrap();
    let ctrl2 = make_controller(&dir2);
    let imported = ctrl2
        .handle_json(&format!(
            r#"{{"id":"v11","type":"vault_import_kdbx","payload":{{"source_path":"{}","source_password":"secret-master","master_password":"new-master"}}}}"#,
            export_path.to_string_lossy().replace('\\', "\\\\")
        ))
        .await;
    assert!(imported.ok, "import failed: {:?}", imported.error);
    let Some(UiPayload::VaultImport(imp)) = imported.data else {
        panic!("expected import result");
    };
    assert_eq!(imp.imported, 1);
    assert!(imp.status.unlocked);
    assert_eq!(imp.status.entry_count, 1);
}

#[tokio::test]
async fn vault_bridge_starts_and_cross_process_sessions_show_as_running() {
    let dir = TempDir::new().unwrap();
    let ctrl = make_controller(&dir);

    let endpoint = ctrl.start_vault_bridge().await.expect("start bridge");
    assert!(endpoint.base_url.starts_with("http://127.0.0.1:"));
    assert_eq!(endpoint.token.len(), 64);

    let profile = ctrl
        .save_profile(Profile::new("External", TargetBrowser::Chrome, TargetOs::MacOs))
        .unwrap();
    let registry = SessionRegistry::new(dir.path().to_path_buf());
    registry
        .write(&SessionRecord {
            profile_id: ProfileId::from(profile.id.as_str()),
            pid: std::process::id(),
            owner_pid: std::process::id().wrapping_add(1),
            proxy_port: 19992,
            cdp_port: Some(19223),
            runtime: RuntimeKind::ManagedChromium,
            binary_path: dir.path().join("fake-browser"),
            started_at: 1_700_000_000,
        })
        .unwrap();

    let listed = ctrl.list_profiles(ProfileFilter::default(), false).unwrap();
    assert_eq!(listed.running_ids, vec![profile.id.clone()]);
    assert!(listed.profiles[0].running);

    let attached = ctrl.launch_profile(&profile.id, None).await.unwrap();
    assert!(attached.attached);
    assert_eq!(attached.cdp_port, Some(19223));

    ctrl.shutdown_vault_bridge();
}
