use crate::controller::UiController;
use crate::dto::{GeneratedPasswordInfo, VaultImportResult};
use crate::error::UiError;
use chrono::Utc;
use mimic_launcher::VaultBridgeEndpoint;
use mimic_vault::{
    VaultBridgeServer, VaultEntry, VaultStatus, generate_password, sync_vault_bridge_to_extensions,
};
use std::path::Path;

impl UiController {
    pub async fn start_vault_bridge(&self) -> Result<VaultBridgeEndpoint, UiError> {
        let mut guard = self.vault_bridge.lock().await;
        if let Some(server) = guard.as_ref() {
            let _ = sync_vault_bridge_to_extensions(
                &self.data_root,
                server.base_url(),
                server.token(),
            );
            return Ok(VaultBridgeEndpoint {
                base_url: server.base_url().to_string(),
                token: server.token().to_string(),
            });
        }
        let server = VaultBridgeServer::start(self.vault.clone()).await?;
        let endpoint = VaultBridgeEndpoint {
            base_url: server.base_url().to_string(),
            token: server.token().to_string(),
        };
        let _ = sync_vault_bridge_to_extensions(
            &self.data_root,
            &endpoint.base_url,
            &endpoint.token,
        );
        *guard = Some(server);
        Ok(endpoint)
    }

    pub async fn vault_bridge_endpoint(&self) -> Option<VaultBridgeEndpoint> {
        match self.start_vault_bridge().await {
            Ok(endpoint) => Some(endpoint),
            Err(_) => None,
        }
    }

    pub fn shutdown_vault_bridge(&self) {
        if let Ok(mut guard) = self.vault_bridge.try_lock()
            && let Some(mut server) = guard.take()
        {
            server.shutdown();
        }
    }

    pub fn vault_status(&self) -> VaultStatus {
        self.vault.status()
    }

    pub fn vault_create(&self, master_password: &str) -> Result<VaultStatus, UiError> {
        Ok(self.vault.create_vault(master_password)?)
    }

    pub fn vault_unlock(&self, master_password: &str) -> Result<VaultStatus, UiError> {
        Ok(self.vault.unlock(master_password)?)
    }

    pub fn vault_lock(&self) -> VaultStatus {
        self.vault.lock();
        self.vault.status()
    }

    pub fn vault_list(
        &self,
        query: Option<&str>,
        profile_id: Option<&str>,
    ) -> Result<Vec<VaultEntry>, UiError> {
        Ok(self.vault.list_entries(query, profile_id)?)
    }

    pub fn vault_save(
        &self,
        id: Option<String>,
        title: String,
        url: String,
        username: String,
        password: String,
        notes: String,
        profile_id: Option<String>,
    ) -> Result<VaultEntry, UiError> {
        let cleaned_title = title.trim().to_string();
        let cleaned_url = url.trim().to_string();
        if cleaned_title.is_empty() && cleaned_url.is_empty() {
            return Err(UiError::InvalidRequest(
                "укажите название или URL записи".to_string(),
            ));
        }
        let cleaned_profile = profile_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let entry = VaultEntry {
            id: id.unwrap_or_default(),
            title: if cleaned_title.is_empty() {
                cleaned_url.clone()
            } else {
                cleaned_title
            },
            url: cleaned_url,
            username: username.trim().to_string(),
            password,
            notes,
            profile_id: cleaned_profile,
            updated_at: Utc::now(),
        };
        Ok(self.vault.save_entry(entry)?)
    }

    pub fn vault_delete(&self, id: &str) -> Result<bool, UiError> {
        Ok(self.vault.delete_entry(id)?)
    }

    pub fn vault_generate_password(
        &self,
        length: Option<usize>,
        include_symbols: Option<bool>,
    ) -> GeneratedPasswordInfo {
        let len = length.unwrap_or(20).clamp(8, 128);
        let symbols = include_symbols.unwrap_or(true);
        GeneratedPasswordInfo {
            password: generate_password(len, symbols),
        }
    }

    pub fn vault_import_kdbx(
        &self,
        source_path: &str,
        source_password: &str,
        master_password: Option<&str>,
    ) -> Result<VaultImportResult, UiError> {
        let trimmed = source_path.trim();
        if trimmed.is_empty() {
            return Err(UiError::InvalidRequest(
                "укажите путь к файлу .kdbx".to_string(),
            ));
        }
        let status_before = self.vault.status();
        if !status_before.exists {
            let init_pass = master_password
                .filter(|s| !s.is_empty())
                .unwrap_or(source_password);
            self.vault.create_vault(init_pass)?;
        }
        let imported = self.vault.import_kdbx(Path::new(trimmed), source_password)?;
        Ok(VaultImportResult {
            imported,
            status: self.vault.status(),
        })
    }

    pub fn vault_export_kdbx(&self, dest_path: &str) -> Result<bool, UiError> {
        let trimmed = dest_path.trim();
        if trimmed.is_empty() {
            return Err(UiError::InvalidRequest(
                "укажите путь для экспорта .kdbx".to_string(),
            ));
        }
        self.vault.export_kdbx(Path::new(trimmed))?;
        Ok(true)
    }
}
