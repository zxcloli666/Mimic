use crate::types::{FingerprintSpec, TargetBrowser, TargetOs};
use http::HeaderMap;
use http::header::{ACCEPT, ACCEPT_LANGUAGE, HeaderName, HeaderValue, USER_AGENT};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientHintsHeaders {
    pub sec_ch_ua: String,
    pub sec_ch_ua_mobile: String,
    pub sec_ch_ua_platform: String,
    pub sec_ch_ua_platform_version: String,
    pub sec_ch_ua_arch: String,
    pub sec_ch_ua_bitness: String,
    pub sec_ch_ua_model: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeaderPolicy {
    pub user_agent: String,
    pub accept: String,
    pub accept_language: String,
    pub client_hints: Option<ClientHintsHeaders>,
    pub strip_client_hints: bool,
}

pub trait HttpHeaderNormalizer: Send + Sync {
    fn normalize(&self, headers: &mut HeaderMap);
}

impl HeaderPolicy {
    pub fn from_fingerprint(spec: &FingerprintSpec) -> Self {
        let major = spec
            .browser_version
            .split('.')
            .next()
            .filter(|s| !s.is_empty())
            .unwrap_or("134");

        let accept = match spec.target_browser {
            TargetBrowser::Chrome | TargetBrowser::Edge => {
                "text/html,application/xhtml+xml,application/xml;q=0.9,image/avif,image/webp,image/apng,*/*;q=0.8"
            }
            TargetBrowser::Safari | TargetBrowser::Firefox => {
                "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8"
            }
        }
        .to_string();

        let (client_hints, strip_client_hints) = match spec.target_browser {
            TargetBrowser::Chrome => (
                Some(build_client_hints("Google Chrome", major, spec.target_os)),
                false,
            ),
            TargetBrowser::Edge => (
                Some(build_client_hints("Microsoft Edge", major, spec.target_os)),
                false,
            ),
            TargetBrowser::Safari | TargetBrowser::Firefox => (None, true),
        };

        Self {
            user_agent: spec.user_agent.clone(),
            accept,
            accept_language: spec.accept_language.clone(),
            client_hints,
            strip_client_hints,
        }
    }
}

impl HttpHeaderNormalizer for HeaderPolicy {
    fn normalize(&self, headers: &mut HeaderMap) {
        if let Ok(ua) = HeaderValue::from_str(&self.user_agent) {
            headers.insert(USER_AGENT, ua);
        }
        if let Ok(lang) = HeaderValue::from_str(&self.accept_language) {
            headers.insert(ACCEPT_LANGUAGE, lang);
        }
        if !headers.contains_key(ACCEPT)
            && let Ok(accept) = HeaderValue::from_str(&self.accept)
        {
            headers.insert(ACCEPT, accept);
        }

        if self.strip_client_hints {
            strip_ch_headers(headers);
            return;
        }

        if let Some(hints) = &self.client_hints {
            set_header_if_present(headers, "sec-ch-ua", &hints.sec_ch_ua);
            set_header_if_present(headers, "sec-ch-ua-mobile", &hints.sec_ch_ua_mobile);
            set_header_if_present(headers, "sec-ch-ua-platform", &hints.sec_ch_ua_platform);
            set_optional_header(
                headers,
                "sec-ch-ua-platform-version",
                &hints.sec_ch_ua_platform_version,
            );
            set_optional_header(headers, "sec-ch-ua-arch", &hints.sec_ch_ua_arch);
            set_optional_header(headers, "sec-ch-ua-bitness", &hints.sec_ch_ua_bitness);
            set_optional_header(headers, "sec-ch-ua-model", &hints.sec_ch_ua_model);
        }
    }
}

fn build_client_hints(brand: &str, major: &str, os: TargetOs) -> ClientHintsHeaders {
    let (platform, platform_version, arch) = match os {
        TargetOs::MacOs => ("\"macOS\"", "\"14.7.0\"", "\"arm\""),
        TargetOs::Windows => ("\"Windows\"", "\"15.0.0\"", "\"x86\""),
        TargetOs::Linux => ("\"Linux\"", "\"6.8.0\"", "\"x86\""),
    };
    ClientHintsHeaders {
        sec_ch_ua: format!(
            "\"Chromium\";v=\"{major}\", \"Not:A-Brand\";v=\"24\", \"{brand}\";v=\"{major}\""
        ),
        sec_ch_ua_mobile: "?0".to_string(),
        sec_ch_ua_platform: platform.to_string(),
        sec_ch_ua_platform_version: platform_version.to_string(),
        sec_ch_ua_arch: arch.to_string(),
        sec_ch_ua_bitness: "\"64\"".to_string(),
        sec_ch_ua_model: "\"\"".to_string(),
    }
}

fn strip_ch_headers(headers: &mut HeaderMap) {
    let to_remove: Vec<HeaderName> = headers
        .keys()
        .filter(|name| {
            let s = name.as_str();
            s.starts_with("sec-ch-ua") || s == "x-client-data"
        })
        .cloned()
        .collect();
    for key in to_remove {
        headers.remove(key);
    }
}

fn set_header_if_present(headers: &mut HeaderMap, name: &'static str, value: &str) {
    if let (Ok(key), Ok(val)) = (
        HeaderName::from_bytes(name.as_bytes()),
        HeaderValue::from_str(value),
    ) {
        headers.insert(key, val);
    }
}

fn set_optional_header(headers: &mut HeaderMap, name: &'static str, value: &str) {
    if let Ok(key) = HeaderName::from_bytes(name.as_bytes())
        && headers.contains_key(&key)
        && let Ok(val) = HeaderValue::from_str(value)
    {
        headers.insert(key, val);
    }
}
