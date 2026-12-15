use crate::FingerprintError;
use crate::headers::HeaderProfile;
use mimic_core::{FingerprintSpec, TargetBrowser};
use serde::Serialize;

const ALL_RESOURCE_TYPES: &[&str] = &[
    "main_frame",
    "sub_frame",
    "xmlhttprequest",
    "script",
    "image",
    "stylesheet",
    "font",
    "media",
    "other",
    "ping",
    "csp_report",
    "websocket",
    "webtransport",
    "webbundle",
    "object",
];

const STRIPPED_CLIENT_HINTS: &[&str] = &[
    "Sec-CH-UA",
    "Sec-CH-UA-Mobile",
    "Sec-CH-UA-Platform",
    "Sec-CH-UA-Platform-Version",
    "Sec-CH-UA-Full-Version",
    "Sec-CH-UA-Full-Version-List",
    "Sec-CH-UA-Arch",
    "Sec-CH-UA-Bitness",
    "Sec-CH-UA-Model",
    "Sec-CH-UA-WoW64",
];

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DnrRule {
    id: u32,
    priority: u32,
    action: DnrAction,
    condition: DnrCondition,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DnrAction {
    #[serde(rename = "type")]
    action_type: &'static str,
    request_headers: Vec<HeaderOperation>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct HeaderOperation {
    header: &'static str,
    operation: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    value: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DnrCondition {
    resource_types: &'static [&'static str],
}

impl HeaderOperation {
    fn set(header: &'static str, value: impl Into<String>) -> Self {
        Self {
            header,
            operation: "set",
            value: Some(value.into()),
        }
    }

    fn remove(header: &'static str) -> Self {
        Self {
            header,
            operation: "remove",
            value: None,
        }
    }
}

pub fn generate_dnr_rules_json(spec: &FingerprintSpec) -> Result<String, FingerprintError> {
    let profile = HeaderProfile::from_fingerprint(spec);
    let mut ops = Vec::with_capacity(14);

    ops.push(HeaderOperation::set("User-Agent", profile.user_agent()));
    ops.push(HeaderOperation::set(
        "Accept-Language",
        profile.accept_language(),
    ));
    ops.push(HeaderOperation::remove("X-Client-Data"));

    match profile.target_browser() {
        TargetBrowser::Chrome | TargetBrowser::Edge => {
            if let Some(hints) = profile.client_hints() {
                ops.push(HeaderOperation::set("Sec-CH-UA", &hints.sec_ch_ua));
                ops.push(HeaderOperation::set(
                    "Sec-CH-UA-Mobile",
                    &hints.sec_ch_ua_mobile,
                ));
                ops.push(HeaderOperation::set(
                    "Sec-CH-UA-Platform",
                    &hints.sec_ch_ua_platform,
                ));
            }
            if let Some(full_list) = profile.sec_ch_ua_full_version_list() {
                ops.push(HeaderOperation::set(
                    "Sec-CH-UA-Full-Version-List",
                    full_list,
                ));
            }
        }
        TargetBrowser::Safari | TargetBrowser::Firefox => {
            for header in STRIPPED_CLIENT_HINTS {
                ops.push(HeaderOperation::remove(header));
            }
        }
    }

    let rules = vec![DnrRule {
        id: 1,
        priority: 1,
        action: DnrAction {
            action_type: "modifyHeaders",
            request_headers: ops,
        },
        condition: DnrCondition {
            resource_types: ALL_RESOURCE_TYPES,
        },
    }];

    Ok(serde_json::to_string_pretty(&rules)?)
}
