use crate::dto::{ProxyCheckInfo, ProxyParseInfo, RuntimeStatusInfo};
use crate::error::UiError;
use crate::protocol::{UiPayload, UiRequest, UiRequestEnvelope, UiResponse};
use mimic_core::{AppDirs, FingerprintSpec, ProxyProtocol, parse_proxy_str, preset_catalog};
use mimic_launcher::LaunchManager;
use mimic_proxy::check_proxy;
use mimic_store::ProfileStore;
use mimic_vault::{VaultBridgeServer, VaultManager};
use std::path::{Path, PathBuf};
use tokio::sync::Mutex;
use uuid::Uuid;

pub struct UiController {
    pub(crate) store: ProfileStore,
    pub(crate) launch_manager: LaunchManager,
    pub(crate) vault: VaultManager,
    pub(crate) vault_bridge: Mutex<Option<VaultBridgeServer>>,
    pub(crate) data_root: PathBuf,
}

impl UiController {
    pub fn new(store: ProfileStore, launch_manager: LaunchManager, data_root: PathBuf) -> Self {
        let vault = VaultManager::new(AppDirs::default_vault_path(&data_root));
        Self {
            store,
            launch_manager,
            vault,
            vault_bridge: Mutex::new(None),
            data_root,
        }
    }

    pub fn store(&self) -> &ProfileStore {
        &self.store
    }

    pub fn launch_manager(&self) -> &LaunchManager {
        &self.launch_manager
    }

    pub fn vault(&self) -> &VaultManager {
        &self.vault
    }

    pub fn data_root(&self) -> &Path {
        &self.data_root
    }

    pub async fn handle_json(&self, raw: &str) -> UiResponse {
        let mut value: serde_json::Value = match serde_json::from_str(raw) {
            Ok(v) => v,
            Err(err) => return UiResponse::failure(None, err.to_string()),
        };
        normalize_optional_payload(&mut value);
        let envelope: UiRequestEnvelope = match serde_json::from_value(value) {
            Ok(env) => env,
            Err(err) => return UiResponse::failure(None, err.to_string()),
        };
        self.handle_envelope(envelope).await
    }

    pub async fn handle_envelope(&self, envelope: UiRequestEnvelope) -> UiResponse {
        match self.handle_request(envelope.request).await {
            Ok(payload) => UiResponse::success(envelope.id, payload),
            Err(err) => UiResponse::failure(envelope.id, err.to_string()),
        }
    }

    pub async fn handle_request(&self, request: UiRequest) -> Result<UiPayload, UiError> {
        match request {
            UiRequest::RuntimeStatus => Ok(UiPayload::RuntimeStatus(self.runtime_status())),
            UiRequest::InstallRuntime => Ok(UiPayload::RuntimeStatus(self.install_runtime())),
            UiRequest::GetCatalogs => Ok(UiPayload::Catalogs(preset_catalog())),
            UiRequest::ListProfiles {
                filter,
                only_running,
            } => Ok(UiPayload::Profiles(
                self.list_profiles(filter, only_running)?,
            )),
            UiRequest::GetProfile { id } => Ok(UiPayload::Profile(self.get_profile(&id)?)),
            UiRequest::QuickCreateProfile {
                name,
                browser,
                os,
                folder,
                proxy,
            } => Ok(UiPayload::Profile(
                self.quick_create_profile(name, browser, os, folder, proxy)?,
            )),
            UiRequest::SaveProfile { profile } => {
                Ok(UiPayload::Profile(self.save_profile(profile)?))
            }
            UiRequest::DeleteProfile { id } => Ok(UiPayload::Bool(self.delete_profile(&id).await?)),
            UiRequest::DuplicateProfile { id } => {
                Ok(UiPayload::Profile(self.duplicate_profile(&id)?))
            }
            UiRequest::GenerateFingerprint { browser, os } => Ok(UiPayload::Fingerprint(
                FingerprintSpec::preset(browser, os, random_seed()),
            )),
            UiRequest::ParseProxy {
                input,
                default_protocol,
            } => Ok(UiPayload::ProxyParse(parse_proxy_preview(
                &input,
                default_protocol.unwrap_or(ProxyProtocol::Http),
            ))),
            UiRequest::ImportProxies {
                text,
                default_protocol,
            } => Ok(UiPayload::ImportProxies(self.import_proxies(
                &text,
                default_protocol.unwrap_or(ProxyProtocol::Http),
            )?)),
            UiRequest::CheckProxy { config } => {
                let result = check_proxy(&config, None).await;
                Ok(UiPayload::ProxyCheck(ProxyCheckInfo::from(result)))
            }
            UiRequest::LaunchProfile { id, start_url } => Ok(UiPayload::Session(
                self.launch_profile(&id, start_url.as_deref()).await?,
            )),
            UiRequest::StopProfile { id } => Ok(UiPayload::Bool(
                self.launch_manager.stop_profile(&id).await?,
            )),
            UiRequest::ListProxyPresets => {
                Ok(UiPayload::ProxyPresets(self.store.list_proxy_presets()?))
            }
            UiRequest::SaveProxyPreset { name, config } => {
                Ok(UiPayload::ProxyPreset(self.save_proxy_preset(name, config)?))
            }
            UiRequest::SaveProxy { id, name, config } => Ok(UiPayload::ProxyPreset(
                self.save_proxy(id, name, config)?,
            )),
            UiRequest::DeleteProxyPreset { id } => {
                Ok(UiPayload::Bool(self.store.delete_proxy_preset(&id)?))
            }
            UiRequest::VaultStatus => Ok(UiPayload::VaultStatus(self.vault_status())),
            UiRequest::VaultCreate { master_password } => {
                let status = self.vault_create(&master_password)?;
                let _ = self.start_vault_bridge().await;
                Ok(UiPayload::VaultStatus(status))
            }
            UiRequest::VaultUnlock { master_password } => {
                let status = self.vault_unlock(&master_password)?;
                let _ = self.start_vault_bridge().await;
                Ok(UiPayload::VaultStatus(status))
            }
            UiRequest::VaultLock => Ok(UiPayload::VaultStatus(self.vault_lock())),
            UiRequest::VaultList { query, profile_id } => Ok(UiPayload::VaultEntries(
                self.vault_list(query.as_deref(), profile_id.as_deref())?,
            )),
            UiRequest::VaultSave {
                id,
                title,
                url,
                username,
                password,
                notes,
                profile_id,
            } => Ok(UiPayload::VaultEntry(self.vault_save(
                id, title, url, username, password, notes, profile_id,
            )?)),
            UiRequest::VaultDelete { id } => Ok(UiPayload::Bool(self.vault_delete(&id)?)),
            UiRequest::VaultGeneratePassword {
                length,
                include_symbols,
            } => Ok(UiPayload::GeneratedPassword(
                self.vault_generate_password(length, include_symbols),
            )),
            UiRequest::VaultImportKdbx {
                source_path,
                source_password,
                master_password,
            } => Ok(UiPayload::VaultImport(self.vault_import_kdbx(
                &source_path,
                &source_password,
                master_password.as_deref(),
            )?)),
            UiRequest::VaultExportKdbx { dest_path } => {
                Ok(UiPayload::Bool(self.vault_export_kdbx(&dest_path)?))
            }
        }
    }

    pub fn runtime_status(&self) -> RuntimeStatusInfo {
        RuntimeStatusInfo::from(self.launch_manager.runtime().status())
    }

    pub fn install_runtime(&self) -> RuntimeStatusInfo {
        RuntimeStatusInfo::from(self.launch_manager.runtime().start_install_background())
    }
}

pub(crate) fn parse_proxy_preview(input: &str, default_protocol: ProxyProtocol) -> ProxyParseInfo {
    match parse_proxy_str(input, default_protocol) {
        Ok(config) => ProxyParseInfo {
            ok: true,
            config: Some(config),
            error: None,
        },
        Err(error) => ProxyParseInfo {
            ok: false,
            config: None,
            error: Some(error),
        },
    }
}

fn normalize_optional_payload(value: &mut serde_json::Value) {
    let Some(obj) = value.as_object_mut() else {
        return;
    };
    if obj.contains_key("payload") {
        return;
    }
    let needs_empty_object = matches!(
        obj.get("type").and_then(serde_json::Value::as_str),
        Some(
            "list_profiles"
                | "ListProfiles"
                | "quick_create_profile"
                | "QuickCreateProfile"
                | "vault_list"
                | "VaultList"
                | "vault_generate_password"
                | "VaultGeneratePassword"
        )
    );
    if needs_empty_object {
        obj.insert(
            "payload".to_string(),
            serde_json::Value::Object(serde_json::Map::new()),
        );
    }
}

pub(crate) fn random_seed() -> u64 {
    let bytes = *Uuid::new_v4().as_bytes();
    u64::from_le_bytes(bytes[..8].try_into().unwrap_or([0; 8]))
}
