pub mod catalogs;
mod catalogs_geo;
pub mod headers;
pub mod paths;
pub mod presets;
pub mod proxy_parser;
pub mod types;
pub mod validation;

pub use catalogs::{
    BrowserCatalogItem, LocalePreset, OsCatalogItem, PresetCatalog, ScreenPreset, TimezonePreset,
    WebRtcCatalogItem, browser_catalog, locale_presets, os_catalog, preset_catalog, screen_presets,
    timezone_presets, webrtc_catalog,
};
pub use headers::{ClientHintsHeaders, HeaderPolicy, HttpHeaderNormalizer};
pub use paths::{AppDirs, ProfilePaths};
pub use proxy_parser::{
    BulkProxyParseResult, ParsedProxyLine, ProxyParseError, format_proxy_label, parse_proxy_list,
    parse_proxy_str,
};
pub use types::{
    EnginePreference, FingerprintSpec, NoiseMode, Profile, ProfileFilter, ProfileId, ProfileSort,
    ProxyConfig, ProxyPreset, ProxyProtocol, ScreenSpec, TargetBrowser, TargetOs, WebGlSpec,
    WebRtcMode, strip_ipv6_brackets,
};
pub use validation::{
    CoreError, has_control_chars, normalize_profile, normalize_tags, validate_profile,
    validate_profile_id, validate_proxy_config,
};
