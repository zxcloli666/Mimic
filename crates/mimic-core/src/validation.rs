use crate::types::{Profile, ProfileId, ProxyConfig, ProxyProtocol, strip_ipv6_brackets};
use std::collections::HashSet;
use thiserror::Error;

const SOCKS5_MAX_CREDENTIAL_BYTES: usize = 255;
const PROFILE_ID_MAX_LEN: usize = 128;

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("invalid profile id: {0}")]
    InvalidProfileId(String),
    #[error("profile name cannot be empty")]
    EmptyProfileName,
    #[error("user-agent cannot be empty")]
    EmptyUserAgent,
    #[error("timezone cannot be empty")]
    EmptyTimezone,
    #[error("invalid proxy host: {0}")]
    InvalidProxyHost(String),
    #[error("proxy port must be between 1 and 65535")]
    InvalidProxyPort,
    #[error("invalid proxy credentials: {0}")]
    InvalidProxyCredentials(String),
    #[error("invalid config: {0}")]
    InvalidConfig(String),
    #[error("filesystem error: {0}")]
    Io(#[from] std::io::Error),
}

pub fn has_control_chars(value: &str) -> bool {
    value
        .chars()
        .any(|c| c == '\r' || c == '\n' || c == '\0' || c.is_control())
}

pub fn validate_profile_id(id: &ProfileId) -> Result<(), CoreError> {
    let raw = id.as_str();
    if raw.is_empty() || raw.len() > PROFILE_ID_MAX_LEN {
        return Err(CoreError::InvalidProfileId(raw.to_string()));
    }
    if raw == "." || raw == ".." {
        return Err(CoreError::InvalidProfileId(raw.to_string()));
    }
    let valid_chars = raw
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    if !valid_chars {
        return Err(CoreError::InvalidProfileId(raw.to_string()));
    }
    Ok(())
}

pub fn validate_proxy_config(config: &ProxyConfig) -> Result<(), CoreError> {
    if has_control_chars(&config.host) {
        return Err(CoreError::InvalidProxyHost(
            "host contains control characters".to_string(),
        ));
    }

    validate_credential_field(config.protocol, "username", config.username.as_deref())?;
    validate_credential_field(config.protocol, "password", config.password.as_deref())?;

    if config.protocol == ProxyProtocol::Direct {
        return Ok(());
    }

    let trimmed = config.host.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_whitespace) {
        return Err(CoreError::InvalidProxyHost(
            "proxy host must be non-empty without whitespace".to_string(),
        ));
    }
    if strip_ipv6_brackets(trimmed).is_empty() {
        return Err(CoreError::InvalidProxyHost(
            "proxy host cannot be empty brackets".to_string(),
        ));
    }
    if config.port == 0 {
        return Err(CoreError::InvalidProxyPort);
    }

    Ok(())
}

fn validate_credential_field(
    protocol: ProxyProtocol,
    label: &str,
    value: Option<&str>,
) -> Result<(), CoreError> {
    let Some(text) = value else {
        return Ok(());
    };
    if has_control_chars(text) {
        return Err(CoreError::InvalidProxyCredentials(format!(
            "{label} contains control characters"
        )));
    }
    if protocol == ProxyProtocol::Socks5 && text.len() > SOCKS5_MAX_CREDENTIAL_BYTES {
        return Err(CoreError::InvalidProxyCredentials(format!(
            "SOCKS5 {label} exceeds {SOCKS5_MAX_CREDENTIAL_BYTES} bytes"
        )));
    }
    Ok(())
}

pub fn normalize_tags(tags: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::with_capacity(tags.len());
    for raw in tags {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        if seen.insert(trimmed.to_string()) {
            out.push(trimmed.to_string());
        }
    }
    out
}

pub fn normalize_profile(profile: &mut Profile) {
    profile.name = profile.name.trim().to_string();
    profile.folder = profile
        .folder
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    profile.tags = normalize_tags(&profile.tags);
    profile.proxy.host = profile.proxy.host.trim().to_string();
}

pub fn validate_profile(profile: &Profile) -> Result<(), CoreError> {
    validate_profile_id(&profile.id)?;
    if profile.name.trim().is_empty() {
        return Err(CoreError::EmptyProfileName);
    }
    if profile.fingerprint.user_agent.trim().is_empty() {
        return Err(CoreError::EmptyUserAgent);
    }
    if profile.fingerprint.timezone.trim().is_empty() {
        return Err(CoreError::EmptyTimezone);
    }
    for (field, value) in [
        ("fingerprint.user_agent", &profile.fingerprint.user_agent),
        (
            "fingerprint.accept_language",
            &profile.fingerprint.accept_language,
        ),
        ("fingerprint.locale", &profile.fingerprint.locale),
        ("fingerprint.timezone", &profile.fingerprint.timezone),
    ] {
        if has_control_chars(value) {
            return Err(CoreError::InvalidConfig(format!(
                "{field} contains control characters"
            )));
        }
    }
    validate_proxy_config(&profile.proxy)?;
    Ok(())
}
