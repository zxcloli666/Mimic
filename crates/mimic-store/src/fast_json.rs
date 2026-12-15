use crate::json_reader::JsonReader;
use mimic_core::{
    FingerprintSpec, NoiseMode, ProxyConfig, ProxyProtocol, ScreenSpec, TargetBrowser, TargetOs,
    WebGlSpec, WebRtcMode,
};

pub fn parse_tags_fast(json: &str) -> Option<Vec<String>> {
    if json == "[]" {
        return Some(Vec::new());
    }
    let mut r = JsonReader::new(json.as_bytes());
    r.expect_byte(b'[')?;
    let mut out = Vec::new();
    while !r.try_byte(b']') {
        if !out.is_empty() {
            r.expect_byte(b',')?;
        }
        out.push(r.read_plain_str()?.to_string());
    }
    r.skip_ws();
    r.is_eof().then_some(out)
}

pub fn parse_proxy_fast(json: &str) -> Option<ProxyConfig> {
    let mut r = JsonReader::new(json.as_bytes());
    r.expect_byte(b'{')?;
    let mut out = ProxyConfig::direct();
    let mut seen = 0u8;

    while !r.try_byte(b'}') {
        if seen > 0 {
            r.expect_byte(b',')?;
        }
        let key = r.read_plain_str()?;
        r.expect_byte(b':')?;
        match key {
            "protocol" => {
                out.protocol = match r.read_plain_str()? {
                    "Direct" => ProxyProtocol::Direct,
                    "Http" => ProxyProtocol::Http,
                    "Https" => ProxyProtocol::Https,
                    "Socks5" => ProxyProtocol::Socks5,
                    _ => return None,
                };
            }
            "host" => out.host = r.read_plain_str()?.to_string(),
            "port" => out.port = r.read_u64()?.try_into().ok()?,
            "username" => out.username = r.read_opt_str()?,
            "password" => out.password = r.read_opt_str()?,
            "tls_mitm" => out.tls_mitm = r.read_bool()?,
            _ => return None,
        }
        seen = seen.saturating_add(1);
    }
    r.skip_ws();
    r.is_eof().then_some(out)
}

pub fn parse_fingerprint_fast(json: &str) -> Option<FingerprintSpec> {
    let mut r = JsonReader::new(json.as_bytes());
    r.expect_byte(b'{')?;

    let mut target_browser = None;
    let mut target_os = None;
    let mut browser_version = None;
    let mut user_agent = None;
    let mut platform = None;
    let mut vendor = None;
    let mut locale = None;
    let mut accept_language = None;
    let mut timezone = None;
    let mut hardware_concurrency = None;
    let mut device_memory: Option<Option<u8>> = None;
    let mut max_touch_points = None;
    let mut screen = None;
    let mut webgl = None;
    let mut webrtc = None;
    let mut canvas_noise = None;
    let mut audio_noise = None;
    let mut noise_seed = None;
    let mut count = 0u8;

    while !r.try_byte(b'}') {
        if count > 0 {
            r.expect_byte(b',')?;
        }
        let key = r.read_plain_str()?;
        r.expect_byte(b':')?;
        match key {
            "target_browser" => {
                target_browser = Some(match r.read_plain_str()? {
                    "Chrome" => TargetBrowser::Chrome,
                    "Safari" => TargetBrowser::Safari,
                    "Edge" => TargetBrowser::Edge,
                    "Firefox" => TargetBrowser::Firefox,
                    _ => return None,
                });
            }
            "target_os" => {
                target_os = Some(match r.read_plain_str()? {
                    "MacOs" => TargetOs::MacOs,
                    "Windows" => TargetOs::Windows,
                    "Linux" => TargetOs::Linux,
                    _ => return None,
                });
            }
            "browser_version" => browser_version = Some(r.read_plain_str()?.to_string()),
            "user_agent" => user_agent = Some(r.read_plain_str()?.to_string()),
            "platform" => platform = Some(r.read_plain_str()?.to_string()),
            "vendor" => vendor = Some(r.read_plain_str()?.to_string()),
            "locale" => locale = Some(r.read_plain_str()?.to_string()),
            "accept_language" => accept_language = Some(r.read_plain_str()?.to_string()),
            "timezone" => timezone = Some(r.read_plain_str()?.to_string()),
            "hardware_concurrency" => hardware_concurrency = Some(r.read_u64()?.try_into().ok()?),
            "device_memory" => {
                device_memory = Some(if r.try_null() {
                    None
                } else {
                    Some(r.read_u64()?.try_into().ok()?)
                });
            }
            "max_touch_points" => max_touch_points = Some(r.read_u64()?.try_into().ok()?),
            "screen" => screen = Some(read_screen(&mut r)?),
            "webgl" => webgl = Some(read_webgl(&mut r)?),
            "webrtc" => {
                webrtc = Some(match r.read_plain_str()? {
                    "Disabled" => WebRtcMode::Disabled,
                    "ProxyOnly" => WebRtcMode::ProxyOnly,
                    "PublicOnly" => WebRtcMode::PublicOnly,
                    _ => return None,
                });
            }
            "canvas_noise" => canvas_noise = Some(read_noise(&mut r)?),
            "audio_noise" => audio_noise = Some(read_noise(&mut r)?),
            "noise_seed" => noise_seed = Some(r.read_u64()?),
            _ => return None,
        }
        count = count.saturating_add(1);
    }
    r.skip_ws();
    if !r.is_eof() {
        return None;
    }

    Some(FingerprintSpec {
        target_browser: target_browser?,
        target_os: target_os?,
        browser_version: browser_version?,
        user_agent: user_agent?,
        platform: platform?,
        vendor: vendor?,
        locale: locale?,
        accept_language: accept_language?,
        timezone: timezone?,
        hardware_concurrency: hardware_concurrency?,
        device_memory: device_memory?,
        max_touch_points: max_touch_points?,
        screen: screen?,
        webgl: webgl?,
        webrtc: webrtc?,
        canvas_noise: canvas_noise?,
        audio_noise: audio_noise?,
        noise_seed: noise_seed?,
    })
}

fn read_screen(r: &mut JsonReader<'_>) -> Option<ScreenSpec> {
    r.expect_byte(b'{')?;
    let (mut w, mut h, mut aw, mut ah, mut cd, mut pr) = (None, None, None, None, None, None);
    let mut count = 0u8;
    while !r.try_byte(b'}') {
        if count > 0 {
            r.expect_byte(b',')?;
        }
        let key = r.read_plain_str()?;
        r.expect_byte(b':')?;
        match key {
            "width" => w = Some(r.read_u64()?.try_into().ok()?),
            "height" => h = Some(r.read_u64()?.try_into().ok()?),
            "avail_width" => aw = Some(r.read_u64()?.try_into().ok()?),
            "avail_height" => ah = Some(r.read_u64()?.try_into().ok()?),
            "color_depth" => cd = Some(r.read_u64()?.try_into().ok()?),
            "pixel_ratio" => pr = Some(r.read_plain_str()?.to_string()),
            _ => return None,
        }
        count = count.saturating_add(1);
    }
    Some(ScreenSpec {
        width: w?,
        height: h?,
        avail_width: aw?,
        avail_height: ah?,
        color_depth: cd?,
        pixel_ratio: pr?,
    })
}

fn read_webgl(r: &mut JsonReader<'_>) -> Option<WebGlSpec> {
    r.expect_byte(b'{')?;
    let (mut vendor, mut renderer) = (None, None);
    let mut count = 0u8;
    while !r.try_byte(b'}') {
        if count > 0 {
            r.expect_byte(b',')?;
        }
        let key = r.read_plain_str()?;
        r.expect_byte(b':')?;
        match key {
            "vendor" => vendor = Some(r.read_plain_str()?.to_string()),
            "renderer" => renderer = Some(r.read_plain_str()?.to_string()),
            _ => return None,
        }
        count = count.saturating_add(1);
    }
    Some(WebGlSpec {
        vendor: vendor?,
        renderer: renderer?,
    })
}

fn read_noise(r: &mut JsonReader<'_>) -> Option<NoiseMode> {
    match r.read_plain_str()? {
        "Deterministic" => Some(NoiseMode::Deterministic),
        "Off" => Some(NoiseMode::Off),
        _ => None,
    }
}
