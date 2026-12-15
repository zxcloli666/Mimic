use mimic_core::{
    Profile, ProfileId, ProxyConfig, ProxyParseError, ProxyPreset, ProxyProtocol, TargetBrowser,
    TargetOs,
};
use mimic_launcher::RuntimeStatus;
use mimic_proxy::ProxyCheckResult;
use mimic_vault::VaultStatus;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileListItem {
    pub id: ProfileId,
    pub name: String,
    pub folder: Option<String>,
    pub tags: Vec<String>,
    pub target_browser: TargetBrowser,
    pub target_os: TargetOs,
    pub browser_version: String,
    pub proxy_protocol: ProxyProtocol,
    pub proxy_host: String,
    pub proxy_port: u16,
    pub proxy_has_auth: bool,
    pub locale: String,
    pub timezone: String,
    pub screen_label: String,
    pub updated_at: i64,
    pub last_launched_at: Option<i64>,
    pub running: bool,
}

impl ProfileListItem {
    pub fn from_profile(profile: &Profile, running: bool) -> Self {
        let has_auth = profile
            .proxy
            .username
            .as_deref()
            .is_some_and(|v| !v.is_empty())
            || profile
                .proxy
                .password
                .as_deref()
                .is_some_and(|v| !v.is_empty());
        Self {
            id: profile.id.clone(),
            name: profile.name.clone(),
            folder: profile.folder.clone(),
            tags: profile.tags.clone(),
            target_browser: profile.fingerprint.target_browser,
            target_os: profile.fingerprint.target_os,
            browser_version: profile.fingerprint.browser_version.clone(),
            proxy_protocol: profile.proxy.protocol,
            proxy_host: profile.proxy.host.clone(),
            proxy_port: profile.proxy.port,
            proxy_has_auth: has_auth,
            locale: profile.fingerprint.locale.clone(),
            timezone: profile.fingerprint.timezone.clone(),
            screen_label: format!(
                "{}×{}",
                profile.fingerprint.screen.width, profile.fingerprint.screen.height
            ),
            updated_at: profile.updated_at,
            last_launched_at: profile.last_launched_at,
            running,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListProfilesResult {
    pub profiles: Vec<ProfileListItem>,
    pub total_matched: usize,
    pub total_all: usize,
    pub running_ids: Vec<ProfileId>,
    pub folders: Vec<String>,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProxyCheckInfo {
    pub ok: bool,
    pub external_ip: Option<String>,
    pub latency_ms: u64,
    pub message: String,
}

impl From<ProxyCheckResult> for ProxyCheckInfo {
    fn from(value: ProxyCheckResult) -> Self {
        Self {
            ok: value.ok,
            external_ip: value.external_ip,
            latency_ms: value.latency_ms,
            message: value.message,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProxyParseInfo {
    pub ok: bool,
    pub config: Option<ProxyConfig>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportProxiesResult {
    pub imported: Vec<ProxyPreset>,
    pub errors: Vec<ProxyParseError>,
    pub skipped_empty: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GeneratedPasswordInfo {
    pub password: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VaultImportResult {
    pub imported: usize,
    pub status: VaultStatus,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeStatusInfo {
    pub state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub binary_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub downloaded_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub percent: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

impl From<RuntimeStatus> for RuntimeStatusInfo {
    fn from(status: RuntimeStatus) -> Self {
        match status {
            RuntimeStatus::NotInstalled => Self {
                state: "not_installed".to_string(),
                version: None,
                binary_path: None,
                downloaded_bytes: None,
                total_bytes: None,
                percent: None,
                message: Some("Движок браузера не установлен".to_string()),
            },
            RuntimeStatus::Downloading {
                downloaded_bytes,
                total_bytes,
                percent,
            } => Self {
                state: "downloading".to_string(),
                version: None,
                binary_path: None,
                downloaded_bytes: Some(downloaded_bytes),
                total_bytes,
                percent: Some(percent),
                message: Some(format!("Загрузка движка: {percent}%")),
            },
            RuntimeStatus::Extracting => Self {
                state: "extracting".to_string(),
                version: None,
                binary_path: None,
                downloaded_bytes: None,
                total_bytes: None,
                percent: Some(100),
                message: Some("Распаковка движка браузера...".to_string()),
            },
            RuntimeStatus::Ready {
                version,
                binary_path,
            } => Self {
                state: "ready".to_string(),
                version: Some(version),
                binary_path: Some(binary_path.to_string_lossy().to_string()),
                downloaded_bytes: None,
                total_bytes: None,
                percent: None,
                message: Some("Движок готов к работе".to_string()),
            },
            RuntimeStatus::Error(err) => Self {
                state: "error".to_string(),
                version: None,
                binary_path: None,
                downloaded_bytes: None,
                total_bytes: None,
                percent: None,
                message: Some(err),
            },
        }
    }
}
