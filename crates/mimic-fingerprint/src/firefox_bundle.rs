use crate::FingerprintError;
use crate::js_generator::generate_fingerprint_script;
use mimic_core::{FingerprintSpec, ProfilePaths, WebRtcMode};
use serde::Serialize;
use std::fmt::Write as _;
use std::fs;

const FIREFOX_EXTENSION_ID: &str = "mimic-fp@mimic.local";

#[derive(Serialize)]
struct FirefoxManifest {
    manifest_version: u8,
    name: &'static str,
    version: &'static str,
    browser_specific_settings: GeckoSettingsWrapper,
    content_scripts: Vec<FirefoxContentScript>,
}

#[derive(Serialize)]
struct GeckoSettingsWrapper {
    gecko: GeckoIdentity,
}

#[derive(Serialize)]
struct GeckoIdentity {
    id: &'static str,
}

#[derive(Serialize)]
struct FirefoxContentScript {
    matches: Vec<&'static str>,
    js: Vec<&'static str>,
    run_at: &'static str,
    all_frames: bool,
    match_about_blank: bool,
}

pub fn write_firefox_bundle(
    paths: &ProfilePaths,
    spec: &FingerprintSpec,
    local_proxy_port: u16,
) -> Result<(), FingerprintError> {
    fs::create_dir_all(&paths.firefox_dir)?;

    let user_js = build_user_js(spec, local_proxy_port)?;
    fs::write(paths.firefox_dir.join("user.js"), user_js)?;

    let ext_dir = paths
        .firefox_dir
        .join("extensions")
        .join(FIREFOX_EXTENSION_ID);
    fs::create_dir_all(&ext_dir)?;

    let manifest = FirefoxManifest {
        manifest_version: 2,
        name: "Mimic Environment",
        version: "1.0.0",
        browser_specific_settings: GeckoSettingsWrapper {
            gecko: GeckoIdentity {
                id: FIREFOX_EXTENSION_ID,
            },
        },
        content_scripts: vec![FirefoxContentScript {
            matches: vec!["<all_urls>"],
            js: vec!["fingerprint.js"],
            run_at: "document_start",
            all_frames: true,
            match_about_blank: true,
        }],
    };
    let manifest_json = serde_json::to_string_pretty(&manifest)?;
    fs::write(ext_dir.join("manifest.json"), manifest_json)?;

    let page_script = generate_fingerprint_script(spec);
    let content_script = wrap_for_firefox_main_world(&page_script)?;
    fs::write(ext_dir.join("fingerprint.js"), content_script)?;

    Ok(())
}

fn build_user_js(spec: &FingerprintSpec, port: u16) -> Result<String, FingerprintError> {
    let mut out = String::new();
    let _ = writeln!(out, "user_pref(\"network.proxy.type\", 1);");
    let _ = writeln!(out, "user_pref(\"network.proxy.http\", \"127.0.0.1\");");
    let _ = writeln!(out, "user_pref(\"network.proxy.http_port\", {port});");
    let _ = writeln!(out, "user_pref(\"network.proxy.ssl\", \"127.0.0.1\");");
    let _ = writeln!(out, "user_pref(\"network.proxy.ssl_port\", {port});");
    let _ = writeln!(out, "user_pref(\"network.proxy.no_proxies_on\", \"\");");
    let _ = writeln!(
        out,
        "user_pref(\"network.proxy.allow_hijacking_localhost\", true);"
    );
    let _ = writeln!(out, "user_pref(\"network.proxy.socks_remote_dns\", true);");
    let _ = writeln!(out, "user_pref(\"extensions.autoDisableScopes\", 0);");
    let _ = writeln!(
        out,
        "user_pref(\"general.useragent.override\", {});",
        serde_json::to_string(&spec.user_agent)?
    );
    let _ = writeln!(
        out,
        "user_pref(\"intl.accept_languages\", {});",
        serde_json::to_string(&spec.accept_language)?
    );
    let _ = writeln!(
        out,
        "user_pref(\"intl.locale.requested\", {});",
        serde_json::to_string(&spec.locale)?
    );

    match spec.webrtc {
        WebRtcMode::Disabled => {
            let _ = writeln!(out, "user_pref(\"media.peerconnection.enabled\", false);");
        }
        WebRtcMode::ProxyOnly => {
            let _ = writeln!(out, "user_pref(\"media.peerconnection.enabled\", true);");
            let _ = writeln!(
                out,
                "user_pref(\"media.peerconnection.ice.proxy_only_if_behind_proxy\", true);"
            );
            let _ = writeln!(
                out,
                "user_pref(\"media.peerconnection.ice.no_host\", true);"
            );
            let _ = writeln!(
                out,
                "user_pref(\"media.peerconnection.ice.default_address_only\", true);"
            );
        }
        WebRtcMode::PublicOnly => {
            let _ = writeln!(out, "user_pref(\"media.peerconnection.enabled\", true);");
            let _ = writeln!(
                out,
                "user_pref(\"media.peerconnection.ice.default_address_only\", true);"
            );
            let _ = writeln!(
                out,
                "user_pref(\"media.peerconnection.ice.no_host\", false);"
            );
        }
    }

    Ok(out)
}

fn wrap_for_firefox_main_world(page_script: &str) -> Result<String, FingerprintError> {
    let encoded_code = serde_json::to_string(page_script)?;
    Ok(format!(
        "(function() {{\n\
         'use strict';\n\
         const code = {encoded_code};\n\
         if (typeof window !== 'undefined') {{\n\
           if (window.wrappedJSObject && typeof window.wrappedJSObject.eval === 'function') {{\n\
             try {{\n\
               window.wrappedJSObject.eval(code);\n\
               return;\n\
             }} catch (_) {{}}\n\
           }}\n\
           if (typeof document !== 'undefined' && typeof document.createElement === 'function') {{\n\
             const target = document.documentElement || document.head || document;\n\
             if (target && typeof target.appendChild === 'function') {{\n\
               try {{\n\
                 const script = document.createElement('script');\n\
                 script.textContent = code;\n\
                 target.appendChild(script);\n\
                 script.remove();\n\
                 return;\n\
               }} catch (_) {{}}\n\
             }}\n\
           }}\n\
           if (typeof window.eval === 'function') {{\n\
             window.eval(code);\n\
           }}\n\
         }}\n\
         }})();\n"
    ))
}
