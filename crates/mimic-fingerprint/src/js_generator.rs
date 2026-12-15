use crate::js_graphics::graphics_js;
use crate::js_intl_rtc::intl_js;
use crate::js_navigator::navigator_js;
use crate::js_rtc_worker::rtc_worker_js;
use mimic_core::{FingerprintSpec, NoiseMode, TargetBrowser, TargetOs, WebRtcMode};
use serde::Serialize;
use std::collections::HashSet;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct JsConfig<'a> {
    user_agent: &'a str,
    app_version: String,
    platform: &'a str,
    vendor: &'a str,
    product_sub: &'static str,
    locale: &'a str,
    languages: Vec<String>,
    timezone: &'a str,
    hardware_concurrency: u8,
    device_memory: Option<u8>,
    max_touch_points: u8,
    oscpu: Option<&'static str>,
    has_connection: bool,
    has_window_chrome: bool,
    ua_data: Option<JsUaData<'a>>,
    screen: JsScreen,
    webgl_vendor: &'a str,
    webgl_renderer: &'a str,
    webrtc_mode: &'static str,
    canvas_noise: bool,
    audio_noise: bool,
    seed_hi: u32,
    seed_lo: u32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct JsUaData<'a> {
    brands: Vec<JsBrand>,
    full_version_list: Vec<JsBrand>,
    platform: &'static str,
    platform_version: &'static str,
    architecture: &'static str,
    ua_full_version: &'a str,
}

#[derive(Serialize)]
struct JsBrand {
    brand: String,
    version: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct JsScreen {
    width: u32,
    height: u32,
    avail_width: u32,
    avail_height: u32,
    color_depth: u8,
    pixel_ratio: f64,
}

pub fn generate_fingerprint_script(spec: &FingerprintSpec) -> String {
    let cfg = build_js_config(spec);
    let cfg_json = serde_json::to_string(&cfg).expect("JsConfig serialization cannot fail");
    let preamble = preamble_header();

    let mut out = String::with_capacity(14_000);
    out.push_str("(function() {\n'use strict';\nconst CFG = ");
    out.push_str(&cfg_json);
    out.push_str(";\nfunction __mimicApply(C) {\n");
    out.push_str(preamble);
    out.push_str(navigator_js());
    out.push_str(graphics_js());
    out.push_str(intl_js());
    out.push_str(rtc_worker_js());
    out.push_str("\n}\n__mimicApply(CFG);\n})();\n");
    out
}

pub fn generate_worker_preamble(spec: &FingerprintSpec) -> String {
    generate_fingerprint_script(spec)
}

fn preamble_header() -> &'static str {
    r#"
const kApplied = Symbol.for('mimic.fp.v1');
if (globalThis[kApplied]) return;
try {
  Object.defineProperty(globalThis, kApplied, { value: true, enumerable: false, configurable: false });
} catch (_) {}

const fnProto = Object.getPrototypeOf(function() {});
const rawFnToString = fnProto.toString;
const wrappedFns = new WeakMap();
const nativeToString = function toString() {
  if (wrappedFns.has(this)) return wrappedFns.get(this);
  return rawFnToString.call(this);
};
wrappedFns.set(nativeToString, 'function toString() { [native code] }');
try {
  Object.defineProperty(fnProto, 'toString', {
    value: nativeToString,
    writable: true,
    configurable: true
  });
} catch (_) {}

function markNative(fn, name) {
  wrappedFns.set(fn, 'function ' + (name || fn.name || '') + '() { [native code] }');
  return fn;
}

function defineMethod(obj, prop, name, fn) {
  if (!obj) return;
  try {
    Object.defineProperty(obj, prop, {
      value: markNative(fn, name),
      writable: true,
      enumerable: false,
      configurable: true
    });
  } catch (_) {}
}
"#
}

fn build_js_config(spec: &FingerprintSpec) -> JsConfig<'_> {
    let app_version = match spec.target_browser {
        TargetBrowser::Firefox => match spec.target_os {
            TargetOs::Windows => "5.0 (Windows)".to_string(),
            TargetOs::MacOs => "5.0 (Macintosh)".to_string(),
            TargetOs::Linux => "5.0 (X11)".to_string(),
        },
        TargetBrowser::Chrome | TargetBrowser::Edge | TargetBrowser::Safari => spec
            .user_agent
            .strip_prefix("Mozilla/")
            .unwrap_or(&spec.user_agent)
            .to_string(),
    };

    let product_sub = match spec.target_browser {
        TargetBrowser::Firefox => "20100101",
        TargetBrowser::Chrome | TargetBrowser::Edge | TargetBrowser::Safari => "20030107",
    };

    let oscpu = match spec.target_browser {
        TargetBrowser::Firefox => Some(match spec.target_os {
            TargetOs::Windows => "Windows NT 10.0; Win64; x64",
            TargetOs::MacOs => "Intel Mac OS X 10.15",
            TargetOs::Linux => "Linux x86_64",
        }),
        TargetBrowser::Chrome | TargetBrowser::Edge | TargetBrowser::Safari => None,
    };

    let device_memory = match spec.target_browser {
        TargetBrowser::Chrome | TargetBrowser::Edge => Some(spec.device_memory.unwrap_or(8)),
        TargetBrowser::Safari | TargetBrowser::Firefox => None,
    };

    let has_chromium_apis = matches!(
        spec.target_browser,
        TargetBrowser::Chrome | TargetBrowser::Edge
    );
    let ua_data = if has_chromium_apis {
        Some(build_ua_data(spec))
    } else {
        None
    };

    let webrtc_mode = match spec.webrtc {
        WebRtcMode::Disabled => "disabled",
        WebRtcMode::ProxyOnly => "proxy_only",
        WebRtcMode::PublicOnly => "public_only",
    };

    JsConfig {
        user_agent: &spec.user_agent,
        app_version,
        platform: &spec.platform,
        vendor: &spec.vendor,
        product_sub,
        locale: &spec.locale,
        languages: parse_languages(&spec.locale, &spec.accept_language),
        timezone: &spec.timezone,
        hardware_concurrency: spec.hardware_concurrency,
        device_memory,
        max_touch_points: spec.max_touch_points,
        oscpu,
        has_connection: has_chromium_apis,
        has_window_chrome: has_chromium_apis,
        ua_data,
        screen: JsScreen {
            width: spec.screen.width,
            height: spec.screen.height,
            avail_width: spec.screen.avail_width,
            avail_height: spec.screen.avail_height,
            color_depth: spec.screen.color_depth,
            pixel_ratio: spec.screen.pixel_ratio_f64(),
        },
        webgl_vendor: &spec.webgl.vendor,
        webgl_renderer: &spec.webgl.renderer,
        webrtc_mode,
        canvas_noise: spec.canvas_noise == NoiseMode::Deterministic,
        audio_noise: spec.audio_noise == NoiseMode::Deterministic,
        seed_hi: (spec.noise_seed >> 32) as u32,
        seed_lo: spec.noise_seed as u32,
    }
}

fn build_ua_data(spec: &FingerprintSpec) -> JsUaData<'_> {
    let major = spec
        .browser_version
        .split('.')
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or("134")
        .to_string();
    let brand_name = match spec.target_browser {
        TargetBrowser::Edge => "Microsoft Edge",
        _ => "Google Chrome",
    };
    let (platform, platform_version, architecture) = match spec.target_os {
        TargetOs::MacOs => ("macOS", "14.7.0", "arm"),
        TargetOs::Windows => ("Windows", "15.0.0", "x86"),
        TargetOs::Linux => ("Linux", "6.8.0", "x86"),
    };
    JsUaData {
        brands: vec![
            JsBrand {
                brand: "Chromium".to_string(),
                version: major.clone(),
            },
            JsBrand {
                brand: "Not:A-Brand".to_string(),
                version: "24".to_string(),
            },
            JsBrand {
                brand: brand_name.to_string(),
                version: major,
            },
        ],
        full_version_list: vec![
            JsBrand {
                brand: "Chromium".to_string(),
                version: spec.browser_version.clone(),
            },
            JsBrand {
                brand: "Not:A-Brand".to_string(),
                version: "24.0.0.0".to_string(),
            },
            JsBrand {
                brand: brand_name.to_string(),
                version: spec.browser_version.clone(),
            },
        ],
        platform,
        platform_version,
        architecture,
        ua_full_version: &spec.browser_version,
    }
}

fn parse_languages(locale: &str, accept_language: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let trimmed_locale = locale.trim();
    if !trimmed_locale.is_empty() && seen.insert(trimmed_locale.to_string()) {
        out.push(trimmed_locale.to_string());
    }
    for part in accept_language.split(',') {
        let tag = part.split(';').next().unwrap_or("").trim();
        if !tag.is_empty() && tag != "*" && seen.insert(tag.to_string()) {
            out.push(tag.to_string());
        }
    }
    if out.is_empty() {
        out.push("en-US".to_string());
    }
    out
}
