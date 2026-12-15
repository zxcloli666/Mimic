use serde::{Deserialize, Serialize};
use std::fmt;
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ProfileId(pub String);

impl ProfileId {
    pub fn new() -> Self {
        Self(Uuid::new_v4().to_string())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Default for ProfileId {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Display for ProfileId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<String> for ProfileId {
    fn from(value: String) -> Self {
        Self(value)
    }
}

impl From<&str> for ProfileId {
    fn from(value: &str) -> Self {
        Self(value.to_string())
    }
}

impl AsRef<str> for ProfileId {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TargetBrowser {
    Chrome,
    Safari,
    Edge,
    Firefox,
}

impl TargetBrowser {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Chrome => "Chrome",
            Self::Safari => "Safari",
            Self::Edge => "Edge",
            Self::Firefox => "Firefox",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TargetOs {
    MacOs,
    Windows,
    Linux,
}

impl TargetOs {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::MacOs => "macOS",
            Self::Windows => "Windows",
            Self::Linux => "Linux",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum EnginePreference {
    #[default]
    Auto,
    Chromium,
    Firefox,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum WebRtcMode {
    Disabled,
    #[default]
    ProxyOnly,
    PublicOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum NoiseMode {
    #[default]
    Deterministic,
    Off,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum ProxyProtocol {
    #[default]
    Direct,
    Http,
    Https,
    Socks5,
}

impl ProxyProtocol {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Direct => "Direct",
            Self::Http => "Http",
            Self::Https => "Https",
            Self::Socks5 => "Socks5",
        }
    }
}

fn default_tls_mitm() -> bool {
    false
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProxyConfig {
    pub protocol: ProxyProtocol,
    pub host: String,
    pub port: u16,
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default = "default_tls_mitm")]
    pub tls_mitm: bool,
}

impl ProxyConfig {
    pub fn direct() -> Self {
        Self {
            protocol: ProxyProtocol::Direct,
            host: String::new(),
            port: 0,
            username: None,
            password: None,
            tls_mitm: false,
        }
    }

    pub fn stripped_host(&self) -> &str {
        strip_ipv6_brackets(self.host.trim())
    }
}

impl Default for ProxyConfig {
    fn default() -> Self {
        Self::direct()
    }
}

pub fn strip_ipv6_brackets(host: &str) -> &str {
    host.strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
        .unwrap_or(host)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScreenSpec {
    pub width: u32,
    pub height: u32,
    pub avail_width: u32,
    pub avail_height: u32,
    pub color_depth: u8,
    pub pixel_ratio: String,
}

impl ScreenSpec {
    pub fn pixel_ratio_f64(&self) -> f64 {
        self.pixel_ratio
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && *v > 0.0)
            .unwrap_or(1.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebGlSpec {
    pub vendor: String,
    pub renderer: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FingerprintSpec {
    pub target_browser: TargetBrowser,
    pub target_os: TargetOs,
    pub browser_version: String,
    pub user_agent: String,
    pub platform: String,
    pub vendor: String,
    pub locale: String,
    pub accept_language: String,
    pub timezone: String,
    pub hardware_concurrency: u8,
    pub device_memory: Option<u8>,
    pub max_touch_points: u8,
    pub screen: ScreenSpec,
    pub webgl: WebGlSpec,
    pub webrtc: WebRtcMode,
    pub canvas_noise: NoiseMode,
    pub audio_noise: NoiseMode,
    pub noise_seed: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    pub id: ProfileId,
    pub name: String,
    pub folder: Option<String>,
    pub tags: Vec<String>,
    pub notes: String,
    pub engine: EnginePreference,
    pub proxy: ProxyConfig,
    pub fingerprint: FingerprintSpec,
    pub created_at: i64,
    pub updated_at: i64,
    pub last_launched_at: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ProfileSort {
    #[default]
    Recent,
    NameAsc,
    NameDesc,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ProfileFilter {
    pub query: String,
    pub folder: Option<String>,
    pub tag: Option<String>,
    pub browser: Option<TargetBrowser>,
    pub os: Option<TargetOs>,
    pub proxy_protocol: Option<ProxyProtocol>,
    pub sort: ProfileSort,
    pub limit: Option<usize>,
    pub offset: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProxyPreset {
    pub id: String,
    pub name: String,
    pub config: ProxyConfig,
    pub created_at: i64,
}
