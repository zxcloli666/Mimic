use crate::dto::{
    ImportProxiesResult, ListProfilesResult, ProxyCheckInfo, ProxyParseInfo, RuntimeStatusInfo,
};
use mimic_core::{
    FingerprintSpec, PresetCatalog, Profile, ProfileFilter, ProfileId, ProxyConfig, ProxyPreset,
    ProxyProtocol, TargetBrowser, TargetOs,
};
use mimic_launcher::SessionInfo;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiRequestEnvelope {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(flatten)]
    pub request: UiRequest,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "payload")]
pub enum UiRequest {
    #[serde(alias = "runtime_status")]
    RuntimeStatus,
    #[serde(alias = "install_runtime")]
    InstallRuntime,
    #[serde(alias = "get_catalogs")]
    GetCatalogs,
    #[serde(alias = "list_profiles")]
    ListProfiles {
        #[serde(default)]
        filter: ProfileFilter,
        #[serde(default)]
        only_running: bool,
    },
    #[serde(alias = "get_profile")]
    GetProfile {
        id: ProfileId,
    },
    #[serde(alias = "quick_create_profile")]
    QuickCreateProfile {
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        browser: Option<TargetBrowser>,
        #[serde(default)]
        os: Option<TargetOs>,
        #[serde(default)]
        folder: Option<String>,
        #[serde(default)]
        proxy: Option<ProxyConfig>,
    },
    #[serde(
        alias = "save_profile",
        alias = "create_profile",
        alias = "CreateProfile",
        alias = "update_profile",
        alias = "UpdateProfile"
    )]
    SaveProfile {
        profile: Profile,
    },
    #[serde(alias = "delete_profile")]
    DeleteProfile {
        id: ProfileId,
    },
    #[serde(alias = "duplicate_profile")]
    DuplicateProfile {
        id: ProfileId,
    },
    #[serde(alias = "generate_fingerprint")]
    GenerateFingerprint {
        browser: TargetBrowser,
        os: TargetOs,
    },
    #[serde(alias = "parse_proxy")]
    ParseProxy {
        input: String,
        #[serde(default)]
        default_protocol: Option<ProxyProtocol>,
    },
    #[serde(alias = "import_proxies")]
    ImportProxies {
        text: String,
        #[serde(default)]
        default_protocol: Option<ProxyProtocol>,
    },
    #[serde(alias = "check_proxy")]
    CheckProxy {
        config: ProxyConfig,
    },
    #[serde(alias = "launch_profile")]
    LaunchProfile {
        id: ProfileId,
        #[serde(default)]
        start_url: Option<String>,
    },
    #[serde(alias = "stop_profile")]
    StopProfile {
        id: ProfileId,
    },
    #[serde(alias = "list_proxies", alias = "ListProxies")]
    ListProxyPresets,
    SaveProxyPreset {
        name: String,
        config: ProxyConfig,
    },
    #[serde(alias = "save_proxy")]
    SaveProxy {
        #[serde(default)]
        id: Option<String>,
        #[serde(default)]
        name: Option<String>,
        config: ProxyConfig,
    },
    #[serde(alias = "delete_proxy", alias = "DeleteProxy")]
    DeleteProxyPreset {
        id: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum UiPayload {
    Profiles(ListProfilesResult),
    Profile(Profile),
    Fingerprint(FingerprintSpec),
    ProxyCheck(ProxyCheckInfo),
    ProxyParse(ProxyParseInfo),
    ImportProxies(ImportProxiesResult),
    RuntimeStatus(RuntimeStatusInfo),
    Catalogs(PresetCatalog),
    Session(SessionInfo),
    ProxyPresets(Vec<ProxyPreset>),
    ProxyPreset(ProxyPreset),
    Bool(bool),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiResponse {
    pub id: Option<String>,
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<UiPayload>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl UiResponse {
    pub fn success(id: Option<String>, payload: UiPayload) -> Self {
        Self {
            id,
            ok: true,
            data: Some(payload),
            error: None,
        }
    }

    pub fn failure(id: Option<String>, message: impl Into<String>) -> Self {
        Self {
            id,
            ok: false,
            data: None,
            error: Some(message.into()),
        }
    }
}
