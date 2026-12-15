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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimezonePreset {
    pub id: String,
    pub label: String,
    pub offset: String,
}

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
        OsCatalogItem {
            id: TargetOs::MacOs,
            label: "macOS".to_string(),
        },
        OsCatalogItem {
            id: TargetOs::Windows,
            label: "Windows".to_string(),
        },
        OsCatalogItem {
            id: TargetOs::Linux,
            label: "Linux".to_string(),
        },
    ]
}

pub fn screen_presets() -> Vec<ScreenPreset> {
    let desktop = vec![TargetOs::Windows, TargetOs::Linux];
    let mac = vec![TargetOs::MacOs];
    vec![
        screen("1920x1080@1", "1920×1080 (Full HD)", 1920, 1080, 1920, 1040, "1.0", &desktop),
        screen("2560x1440@1", "2560×1440 (QHD)", 2560, 1440, 2560, 1400, "1.0", &desktop),
        screen("1600x900@1", "1600×900 (HD+)", 1600, 900, 1600, 868, "1.0", &desktop),
        screen("1366x768@1", "1366×768 (Ноутбук HD)", 1366, 768, 1366, 728, "1.0", &desktop),
        screen("1440x900@2", "1440×900 (MacBook Air Retina)", 1440, 900, 1440, 875, "2.0", &mac),
        screen("1512x982@2", "1512×982 (MacBook Pro 14\")", 1512, 982, 1512, 944, "2.0", &mac),
        screen("1728x1117@2", "1728×1117 (MacBook Pro 16\")", 1728, 1117, 1728, 1079, "2.0", &mac),
        screen("2560x1440@2", "2560×1440 (iMac Retina)", 2560, 1440, 2560, 1400, "2.0", &mac),
    ]
}

pub fn timezone_presets() -> Vec<TimezonePreset> {
    [
        ("Europe/Moscow", "Москва (UTC+3)", "UTC+3"),
        ("Europe/London", "Лондон (UTC+0)", "UTC+0"),
        ("Europe/Berlin", "Берлин (UTC+1)", "UTC+1"),
        ("Europe/Amsterdam", "Амстердам (UTC+1)", "UTC+1"),
        ("Europe/Warsaw", "Варшава (UTC+1)", "UTC+1"),
        ("Europe/Kyiv", "Киев (UTC+2)", "UTC+2"),
        ("Europe/Istanbul", "Стамбул (UTC+3)", "UTC+3"),
        ("Asia/Dubai", "Дубай (UTC+4)", "UTC+4"),
        ("Asia/Almaty", "Алматы (UTC+5)", "UTC+5"),
        ("Asia/Singapore", "Сингапур (UTC+8)", "UTC+8"),
        ("Asia/Tokyo", "Токио (UTC+9)", "UTC+9"),
        ("Asia/Seoul", "Сеул (UTC+9)", "UTC+9"),
        ("Australia/Sydney", "Сидней (UTC+10)", "UTC+10"),
        ("America/New_York", "Нью-Йорк (UTC-5)", "UTC-5"),
        ("America/Chicago", "Чикаго (UTC-6)", "UTC-6"),
        ("America/Los_Angeles", "Лос-Анджелес (UTC-8)", "UTC-8"),
        ("America/Toronto", "Торонто (UTC-5)", "UTC-5"),
        ("UTC", "UTC (UTC+0)", "UTC+0"),
    ]
    .into_iter()
    .map(|(id, label, offset)| TimezonePreset {
        id: id.to_string(),
        label: label.to_string(),
        offset: offset.to_string(),
    })
    .collect()
}

pub fn locale_presets() -> Vec<LocalePreset> {
    [
        ("en-US", "English US (en-US)", "en-US,en;q=0.9"),
        ("en-GB", "English UK (en-GB)", "en-GB,en;q=0.9"),
        ("ru-RU", "Русский (ru-RU)", "ru-RU,ru;q=0.9,en-US;q=0.8,en;q=0.7"),
        ("de-DE", "Deutsch (de-DE)", "de-DE,de;q=0.9,en;q=0.8"),
        ("fr-FR", "Français (fr-FR)", "fr-FR,fr;q=0.9,en;q=0.8"),
        ("es-ES", "Español (es-ES)", "es-ES,es;q=0.9,en;q=0.8"),
        ("pl-PL", "Polski (pl-PL)", "pl-PL,pl;q=0.9,en;q=0.8"),
        ("nl-NL", "Nederlands (nl-NL)", "nl-NL,nl;q=0.9,en;q=0.8"),
        ("tr-TR", "Türkçe (tr-TR)", "tr-TR,tr;q=0.9,en;q=0.8"),
        ("uk-UA", "Українська (uk-UA)", "uk-UA,uk;q=0.9,en;q=0.8"),
        ("ja-JP", "日本語 (ja-JP)", "ja-JP,ja;q=0.9,en;q=0.8"),
        ("ko-KR", "한국어 (ko-KR)", "ko-KR,ko;q=0.9,en;q=0.8"),
        ("zh-CN", "中文 (zh-CN)", "zh-CN,zh;q=0.9,en;q=0.8"),
    ]
    .into_iter()
    .map(|(id, label, accept_language)| LocalePreset {
        id: id.to_string(),
        label: label.to_string(),
        accept_language: accept_language.to_string(),
    })
    .collect()
}

pub fn webrtc_catalog() -> Vec<WebRtcCatalogItem> {
    vec![
        WebRtcCatalogItem {
            id: WebRtcMode::ProxyOnly,
            label: "Только через прокси".to_string(),
        },
        WebRtcCatalogItem {
            id: WebRtcMode::Disabled,
            label: "Отключён".to_string(),
        },
        WebRtcCatalogItem {
            id: WebRtcMode::PublicOnly,
            label: "Только публичный IP".to_string(),
        },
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
