use crate::controller::{UiController, random_seed};
use crate::dto::{ImportProxiesResult, ListProfilesResult, ProfileListItem};
use crate::error::UiError;
use chrono::Utc;
use mimic_core::{
    Profile, ProfileFilter, ProfileId, ProfilePaths, ProxyConfig, ProxyPreset, ProxyProtocol,
    TargetBrowser, TargetOs, format_proxy_label, normalize_profile, parse_proxy_list,
    validate_profile, validate_proxy_config,
};
use mimic_launcher::{LaunchOptions, ManagedBinary, SessionInfo};
use std::collections::HashSet;
use uuid::Uuid;

impl UiController {
    pub fn list_profiles(
        &self,
        filter: ProfileFilter,
        only_running: bool,
    ) -> Result<ListProfilesResult, UiError> {
        let running_ids = self.launch_manager.running_profiles();
        let running_set: HashSet<String> =
            running_ids.iter().map(|id| id.as_str().to_string()).collect();
        let total_all = self.store.total_profiles_count()?;
        let folders = self.store.list_folders()?;
        let tags = self.store.list_tags()?;

        let (profiles, total_matched) = if only_running {
            let mut full_filter = filter.clone();
            full_filter.limit = None;
            full_filter.offset = 0;

            let matched: Vec<Profile> = self
                .store
                .list_profiles(&full_filter)?
                .into_iter()
                .filter(|p| running_set.contains(p.id.as_str()))
                .collect();
            let total = matched.len();
            (apply_page(matched, filter.offset, filter.limit), total)
        } else {
            let total = self.store.count_profiles(&filter)?;
            let rows = self.store.list_profiles(&filter)?;
            (rows, total)
        };

        let items = profiles
            .iter()
            .map(|p| ProfileListItem::from_profile(p, running_set.contains(p.id.as_str())))
            .collect();

        Ok(ListProfilesResult {
            profiles: items,
            total_matched,
            total_all,
            running_ids,
            folders,
            tags,
        })
    }

    pub fn get_profile(&self, id: &ProfileId) -> Result<Profile, UiError> {
        self.store
            .get_profile(id)?
            .ok_or_else(|| UiError::NotFound(id.to_string()))
    }

    pub fn quick_create_profile(
        &self,
        name: Option<String>,
        browser: Option<TargetBrowser>,
        os: Option<TargetOs>,
        folder: Option<String>,
        proxy: Option<ProxyConfig>,
    ) -> Result<Profile, UiError> {
        let count = self.store.total_profiles_count()?;
        let resolved_name = name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| format!("Профиль {}", count + 1));
        let chosen_browser = browser.unwrap_or(TargetBrowser::Chrome);
        let chosen_os = os.unwrap_or_else(default_target_os);
        let mut profile = Profile::new(resolved_name, chosen_browser, chosen_os);
        profile.folder = folder;
        if let Some(proxy_cfg) = proxy {
            profile.proxy = proxy_cfg;
        }
        self.save_profile(profile)
    }

    pub fn save_profile(&self, mut profile: Profile) -> Result<Profile, UiError> {
        let now = Utc::now().timestamp();
        if profile.id.as_str().trim().is_empty() {
            profile.id = ProfileId::new();
        }
        normalize_profile(&mut profile);
        validate_profile(&profile)?;

        if let Some(existing) = self.store.get_profile(&profile.id)? {
            profile.created_at = existing.created_at;
            profile.updated_at = now;
            if profile.last_launched_at.is_none() {
                profile.last_launched_at = existing.last_launched_at;
            }
            self.store.update_profile(&profile)?;
        } else {
            if profile.created_at <= 0 {
                profile.created_at = now;
            }
            profile.updated_at = now;
            self.store.create_profile(&profile)?;
        }

        self.get_profile(&profile.id)
    }

    pub async fn delete_profile(&self, id: &ProfileId) -> Result<bool, UiError> {
        let _ = self.launch_manager.stop_profile(id).await?;
        let paths = ProfilePaths::for_profile(&self.data_root, id)?;
        let deleted = self.store.delete_profile_with_data(id, &paths)?;
        if !deleted {
            paths.remove_all()?;
        }
        Ok(deleted)
    }

    pub fn duplicate_profile(&self, id: &ProfileId) -> Result<Profile, UiError> {
        let source = self.get_profile(id)?;
        let now = Utc::now().timestamp();
        let mut copy = source;
        copy.id = ProfileId::new();
        copy.name = format!("{} (копия)", copy.name);
        copy.fingerprint.noise_seed = random_seed();
        copy.created_at = now;
        copy.updated_at = now;
        copy.last_launched_at = None;
        self.store.create_profile(&copy)?;
        self.get_profile(&copy.id)
    }

    pub async fn launch_profile(
        &self,
        id: &ProfileId,
        start_url: Option<&str>,
    ) -> Result<SessionInfo, UiError> {
        let profile = self.get_profile(id)?;
        let paths = ProfilePaths::for_profile(&self.data_root, id)?;
        let options = LaunchOptions {
            enable_cdp: true,
            vault_bridge: self.vault_bridge_endpoint().await,
        };
        let session = self
            .launch_manager
            .attach_or_launch_profile(&profile, &paths, start_url, options)
            .await?;
        self.store.mark_launched(id, session.started_at)?;
        Ok(session)
    }

    pub async fn launch_profile_with_binary(
        &self,
        id: &ProfileId,
        start_url: Option<&str>,
        binary: &ManagedBinary,
    ) -> Result<SessionInfo, UiError> {
        let profile = self.get_profile(id)?;
        let paths = ProfilePaths::for_profile(&self.data_root, id)?;
        let options = LaunchOptions {
            enable_cdp: true,
            vault_bridge: self.vault_bridge_endpoint().await,
        };
        let session = self
            .launch_manager
            .attach_or_launch_profile_with_binary_options(
                &profile, &paths, start_url, binary, options,
            )
            .await?;
        self.store.mark_launched(id, session.started_at)?;
        Ok(session)
    }

    pub fn save_proxy_preset(
        &self,
        name: String,
        config: ProxyConfig,
    ) -> Result<ProxyPreset, UiError> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(UiError::InvalidRequest(
                "название пресета прокси не может быть пустым".to_string(),
            ));
        }
        self.save_proxy(None, Some(trimmed.to_string()), config)
    }

    pub fn save_proxy(
        &self,
        id: Option<String>,
        name: Option<String>,
        config: ProxyConfig,
    ) -> Result<ProxyPreset, UiError> {
        validate_proxy_config(&config)?;
        let preset_id = id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| Uuid::new_v4().to_string());
        let preset_name = name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| format_proxy_label(&config));
        let preset = ProxyPreset {
            id: preset_id,
            name: preset_name,
            config,
            created_at: Utc::now().timestamp(),
        };
        self.store.save_proxy_preset(&preset)?;
        Ok(preset)
    }

    pub fn import_proxies(
        &self,
        text: &str,
        default_protocol: ProxyProtocol,
    ) -> Result<ImportProxiesResult, UiError> {
        let parsed = parse_proxy_list(text, default_protocol);
        let mut imported = Vec::with_capacity(parsed.entries.len());
        let now = Utc::now().timestamp();

        for entry in parsed.entries {
            let preset = ProxyPreset {
                id: Uuid::new_v4().to_string(),
                name: entry.label,
                config: entry.config,
                created_at: now,
            };
            self.store.save_proxy_preset(&preset)?;
            imported.push(preset);
        }

        Ok(ImportProxiesResult {
            imported,
            errors: parsed.errors,
            skipped_empty: parsed.skipped_empty,
        })
    }
}

fn default_target_os() -> TargetOs {
    if cfg!(target_os = "macos") {
        TargetOs::MacOs
    } else if cfg!(target_os = "windows") {
        TargetOs::Windows
    } else {
        TargetOs::Linux
    }
}

fn apply_page(mut items: Vec<Profile>, offset: usize, limit: Option<usize>) -> Vec<Profile> {
    if offset >= items.len() {
        return Vec::new();
    }
    let mut sliced = items.split_off(offset);
    if let Some(limit) = limit {
        sliced.truncate(limit);
    }
    sliced
}
