use crate::error::McpError;
use crate::tools::{opt_str, opt_u64};
use mimic_core::{FingerprintSpec, NoiseMode, TargetBrowser, TargetOs, WebRtcMode};
use serde_json::{Map, Value};

pub fn parse_browser(raw: &str) -> Result<TargetBrowser, McpError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "chrome" => Ok(TargetBrowser::Chrome),
        "safari" => Ok(TargetBrowser::Safari),
        "edge" => Ok(TargetBrowser::Edge),
        "firefox" => Ok(TargetBrowser::Firefox),
        other => Err(McpError::InvalidArgs(format!(
            "unsupported browser: {other}"
        ))),
    }
}

pub fn parse_os(raw: &str) -> Result<TargetOs, McpError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "macos" | "mac" | "darwin" => Ok(TargetOs::MacOs),
        "windows" | "win" => Ok(TargetOs::Windows),
        "linux" => Ok(TargetOs::Linux),
        other => Err(McpError::InvalidArgs(format!("unsupported os: {other}"))),
    }
}

pub fn parse_tags(val: Option<&Value>) -> Result<Option<Vec<String>>, McpError> {
    let Some(v) = val else {
        return Ok(None);
    };
    let arr = v
        .as_array()
        .ok_or_else(|| McpError::InvalidArgs("'tags' must be an array of strings".into()))?;
    arr.iter()
        .map(|item| {
            item.as_str()
                .map(str::to_string)
                .ok_or_else(|| McpError::InvalidArgs("each tag must be a string".into()))
        })
        .collect::<Result<Vec<_>, _>>()
        .map(Some)
}

pub fn default_target_os() -> TargetOs {
    if cfg!(target_os = "macos") {
        TargetOs::MacOs
    } else if cfg!(target_os = "windows") {
        TargetOs::Windows
    } else {
        TargetOs::Linux
    }
}

pub fn apply_fingerprint_overrides(
    fp: &mut FingerprintSpec,
    args: &Map<String, Value>,
) -> Result<(), McpError> {
    if let Some(tz) = opt_str(args, "timezone") {
        fp.timezone = tz.to_string();
    }
    if let Some(locale) = opt_str(args, "locale") {
        fp.locale = locale.to_string();
        if opt_str(args, "accept_language").is_none() {
            let lang = locale.split(['-', '_']).next().unwrap_or(locale);
            fp.accept_language = format!("{locale},{lang};q=0.9,en;q=0.8");
        }
    }
    if let Some(accept_lang) = opt_str(args, "accept_language") {
        fp.accept_language = accept_lang.to_string();
    }
    if let Some(w) = opt_u64(args, "screen_width") {
        let width = u32::try_from(w)
            .map_err(|_| McpError::InvalidArgs("invalid screen_width".into()))?;
        fp.screen.width = width;
        fp.screen.avail_width = width;
    }
    if let Some(h) = opt_u64(args, "screen_height") {
        let height = u32::try_from(h)
            .map_err(|_| McpError::InvalidArgs("invalid screen_height".into()))?;
        fp.screen.height = height;
        fp.screen.avail_height = height.saturating_sub(40).max(height.min(200));
    }
    if let Some(pr_val) = args.get("pixel_ratio")
        && !pr_val.is_null()
    {
        let ratio = match pr_val {
            Value::String(s) => s.trim().to_string(),
            Value::Number(n) => n.to_string(),
            _ => {
                return Err(McpError::InvalidArgs(
                    "'pixel_ratio' must be a string or number".into(),
                ));
            }
        };
        if !ratio.is_empty() {
            fp.screen.pixel_ratio = ratio;
        }
    }
    if let Some(webrtc) = opt_str(args, "webrtc") {
        fp.webrtc = parse_webrtc(webrtc)?;
    }
    if let Some(canvas) = opt_str(args, "canvas_noise") {
        fp.canvas_noise = parse_noise_mode("canvas_noise", canvas)?;
    }
    if let Some(audio) = opt_str(args, "audio_noise") {
        fp.audio_noise = parse_noise_mode("audio_noise", audio)?;
    }
    Ok(())
}

fn parse_webrtc(raw: &str) -> Result<WebRtcMode, McpError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "proxyonly" | "proxy_only" | "proxy" => Ok(WebRtcMode::ProxyOnly),
        "disabled" | "off" => Ok(WebRtcMode::Disabled),
        "publiconly" | "public_only" | "public" => Ok(WebRtcMode::PublicOnly),
        other => Err(McpError::InvalidArgs(format!(
            "unsupported webrtc mode: {other}"
        ))),
    }
}

fn parse_noise_mode(field: &str, raw: &str) -> Result<NoiseMode, McpError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "deterministic" | "on" | "enabled" => Ok(NoiseMode::Deterministic),
        "off" | "disabled" => Ok(NoiseMode::Off),
        other => Err(McpError::InvalidArgs(format!(
            "unsupported {field} mode: {other}"
        ))),
    }
}
