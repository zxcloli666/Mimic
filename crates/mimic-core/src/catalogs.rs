use crate::types::{ScreenSpec, TargetBrowser, TargetOs, WebRtcMode};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserCatalogItem {
    pub id: TargetBrowser,
    pub label: String,
    pub supported_os: Vec<TargetOs>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OsCatalogItem {
    pub id: TargetOs,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScreenPreset {
    pub id: String,
    pub label: String,
    pub width: u32,
    pub height: u32,
    pub avail_width: u32,
    pub avail_height: u32,
    pub color_depth: u8,
    pub pixel_ratio: String,
    pub recommended_os: Vec<TargetOs>,
}

impl ScreenPreset {
    pub fn to_screen_spec(&self) -> ScreenSpec {
        ScreenSpec {
            width: self.width,
            height: self.height,
            avail_width: self.avail_width,
            avail_height: self.avail_height,
            color_depth: self.color_depth,
            pixel_ratio: self.pixel_ratio.clone(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TimezonePreset {
    pub id: String,
    pub label: String,
    pub offset: String,
    #[serde(default)]
    pub city: String,
    #[serde(default)]
    pub country: String,
    #[serde(default)]
    pub lat: f64,
    #[serde(default)]
    pub lon: f64,
    #[serde(default)]
    pub default_locale: String,
    #[serde(default)]
    pub region: String,
}

impl PartialEq for TimezonePreset {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
            && self.label == other.label
            && self.offset == other.offset
            && self.city == other.city
            && self.country == other.country
            && self.lat.to_bits() == other.lat.to_bits()
            && self.lon.to_bits() == other.lon.to_bits()
            && self.default_locale == other.default_locale
            && self.region == other.region
    }
}

impl Eq for TimezonePreset {}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalePreset {
    pub id: String,
    pub label: String,
    pub accept_language: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebRtcCatalogItem {
    pub id: WebRtcMode,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PresetCatalog {
    pub browsers: Vec<BrowserCatalogItem>,
    pub operating_systems: Vec<OsCatalogItem>,
    pub screen_presets: Vec<ScreenPreset>,
    pub timezone_presets: Vec<TimezonePreset>,
    pub locale_presets: Vec<LocalePreset>,
    pub webrtc_modes: Vec<WebRtcCatalogItem>,
}

pub fn preset_catalog() -> PresetCatalog {
    PresetCatalog {
        browsers: browser_catalog(),
        operating_systems: os_catalog(),
        screen_presets: screen_presets(),
        timezone_presets: timezone_presets(),
        locale_presets: locale_presets(),
        webrtc_modes: webrtc_catalog(),
    }
}

pub fn browser_catalog() -> Vec<BrowserCatalogItem> {
    let all_os = vec![TargetOs::MacOs, TargetOs::Windows, TargetOs::Linux];
    vec![
        BrowserCatalogItem {
            id: TargetBrowser::Chrome,
            label: "Chrome".to_string(),
            supported_os: all_os.clone(),
        },
        BrowserCatalogItem {
            id: TargetBrowser::Safari,
            label: "Safari".to_string(),
            supported_os: vec![TargetOs::MacOs],
        },
        BrowserCatalogItem {
            id: TargetBrowser::Edge,
            label: "Edge".to_string(),
            supported_os: all_os.clone(),
        },
        BrowserCatalogItem {
            id: TargetBrowser::Firefox,
            label: "Firefox".to_string(),
            supported_os: all_os,
        },
    ]
}

pub fn os_catalog() -> Vec<OsCatalogItem> {
    vec![
        OsCatalogItem { id: TargetOs::MacOs, label: "macOS".to_string() },
        OsCatalogItem { id: TargetOs::Windows, label: "Windows".to_string() },
        OsCatalogItem { id: TargetOs::Linux, label: "Linux".to_string() },
    ]
}

pub fn screen_presets() -> Vec<ScreenPreset> {
    let desktop = vec![TargetOs::Windows, TargetOs::Linux];
    let win = vec![TargetOs::Windows];
    let mac = vec![TargetOs::MacOs];
    let all = vec![TargetOs::MacOs, TargetOs::Windows, TargetOs::Linux];
    vec![
        screen("1280x720@1", "1280×720 (HD)", 1280, 720, 1280, 680, "1.0", &desktop),
        screen("1366x768@1", "1366×768 (Ноутбук HD)", 1366, 768, 1366, 728, "1.0", &desktop),
        screen("1440x900@2", "1440×900 (MacBook Air Retina)", 1440, 900, 1440, 875, "2.0", &mac),
        screen("1512x982@2", "1512×982 (MacBook Pro 14\")", 1512, 982, 1512, 944, "2.0", &mac),
        screen("1536x864@1.25", "1536×864 (Ноутбук 125%)", 1536, 864, 1536, 824, "1.25", &win),
        screen("1680x1050@2", "1680×1050 (MacBook Retina)", 1680, 1050, 1680, 1012, "2.0", &mac),
        screen("1728x1117@2", "1728×1117 (MacBook Pro 16\")", 1728, 1117, 1728, 1079, "2.0", &mac),
        screen("1920x1080@1", "1920×1080 (Full HD)", 1920, 1080, 1920, 1040, "1.0", &desktop),
        screen("1920x1080@1.25", "1920×1080 (Full HD 125%)", 1920, 1080, 1920, 1040, "1.25", &win),
        screen("1920x1200@1", "1920×1200 (WUXGA)", 1920, 1200, 1920, 1160, "1.0", &desktop),
        screen("2560x1440@1", "2560×1440 (QHD)", 2560, 1440, 2560, 1400, "1.0", &desktop),
        screen("2560x1600@2", "2560×1600 (MacBook Retina QHD+)", 2560, 1600, 2560, 1562, "2.0", &mac),
        screen("3440x1440@1", "3440×1440 (Ultrawide 21:9)", 3440, 1440, 3440, 1400, "1.0", &all),
        screen("3840x2160@2", "3840×2160 (4K UHD Retina)", 3840, 2160, 3840, 2120, "2.0", &all),
    ]
}

pub fn timezone_presets() -> Vec<TimezonePreset> {
    crate::catalogs_geo::timezone_presets()
}

pub fn locale_presets() -> Vec<LocalePreset> {
    crate::catalogs_geo::locale_presets()
}

pub fn webrtc_catalog() -> Vec<WebRtcCatalogItem> {
    vec![
        WebRtcCatalogItem { id: WebRtcMode::ProxyOnly, label: "Только через прокси".to_string() },
        WebRtcCatalogItem { id: WebRtcMode::Disabled, label: "Отключён".to_string() },
        WebRtcCatalogItem { id: WebRtcMode::PublicOnly, label: "Только публичный IP".to_string() },
    ]
}

#[allow(clippy::too_many_arguments)]
fn screen(
    id: &str,
    label: &str,
    width: u32,
    height: u32,
    avail_width: u32,
    avail_height: u32,
    pixel_ratio: &str,
    recommended_os: &[TargetOs],
) -> ScreenPreset {
    ScreenPreset {
        id: id.to_string(),
        label: label.to_string(),
        width,
        height,
        avail_width,
        avail_height,
        color_depth: 24,
        pixel_ratio: pixel_ratio.to_string(),
        recommended_os: recommended_os.to_vec(),
    }
}
