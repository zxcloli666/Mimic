use crate::runtime::{ManagedBinary, RuntimeKind};
use mimic_core::{Profile, ProfilePaths, WebRtcMode};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaunchSpec {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub working_dir: PathBuf,
    pub runtime: RuntimeKind,
}

pub fn build_launch_spec(
    profile: &Profile,
    paths: &ProfilePaths,
    binary: &ManagedBinary,
    proxy_port: u16,
    spki_b64: Option<&str>,
    start_url: Option<&str>,
) -> LaunchSpec {
    build_launch_spec_with_cdp(profile, paths, binary, proxy_port, spki_b64, start_url, None)
}

pub fn build_launch_spec_with_cdp(
    profile: &Profile,
    paths: &ProfilePaths,
    binary: &ManagedBinary,
    proxy_port: u16,
    _spki_b64: Option<&str>,
    start_url: Option<&str>,
    cdp_port: Option<u16>,
) -> LaunchSpec {
    let args = build_browser_args(profile, paths, proxy_port, start_url, cdp_port);
    let env = build_sandbox_env(profile, paths);

    LaunchSpec {
        program: binary.binary_path.clone(),
        args,
        env,
        working_dir: paths.sandbox_home.clone(),
        runtime: RuntimeKind::ManagedChromium,
    }
}

fn build_sandbox_env(profile: &Profile, paths: &ProfilePaths) -> Vec<(String, String)> {
    let mut env = vec![("TZ".to_string(), profile.fingerprint.timezone.clone())];

    #[cfg(unix)]
    {
        let home = paths.sandbox_home.display().to_string();
        let tmp = paths.sandbox_tmp.display().to_string();
        env.push(("HOME".to_string(), home.clone()));
        #[cfg(target_os = "macos")]
        {
            env.push(("CFFIXED_USER_HOME".to_string(), home));
            env.push(("MAC_CHROMIUM_TMPDIR".to_string(), tmp.clone()));
        }
        env.push(("TMPDIR".to_string(), tmp.clone()));
        env.push(("TEMP".to_string(), tmp.clone()));
        env.push(("TMP".to_string(), tmp));
        env.push((
            "XDG_CONFIG_HOME".to_string(),
            paths.sandbox_xdg_config.display().to_string(),
        ));
        env.push((
            "XDG_CACHE_HOME".to_string(),
            paths.sandbox_xdg_cache.display().to_string(),
        ));
        env.push((
            "XDG_DATA_HOME".to_string(),
            paths.sandbox_xdg_data.display().to_string(),
        ));
        env.push((
            "XDG_STATE_HOME".to_string(),
            paths.sandbox_xdg_state.display().to_string(),
        ));
        env.push((
            "XDG_DOWNLOAD_DIR".to_string(),
            paths.sandbox_downloads.display().to_string(),
        ));
    }

    #[cfg(target_os = "windows")]
    {
        let tmp = paths.sandbox_tmp.display().to_string();
        env.push((
            "USERPROFILE".to_string(),
            paths.sandbox_home.display().to_string(),
        ));
        env.push((
            "APPDATA".to_string(),
            paths.sandbox_xdg_config.display().to_string(),
        ));
        env.push((
            "LOCALAPPDATA".to_string(),
            paths.sandbox_xdg_cache.display().to_string(),
        ));
        env.push(("TEMP".to_string(), tmp.clone()));
        env.push(("TMP".to_string(), tmp));
    }

    env
}

fn build_browser_args(
    profile: &Profile,
    paths: &ProfilePaths,
    proxy_port: u16,
    start_url: Option<&str>,
    cdp_port: Option<u16>,
) -> Vec<String> {
    let fp = &profile.fingerprint;
    let ext_dir = paths.extension_dir.display().to_string();

    let mut args = vec![
        format!("--user-data-dir={}", paths.browser_data_dir.display()),
        format!("--disk-cache-dir={}", paths.cache_dir.display()),
        format!("--crash-dumps-dir={}", paths.sandbox_crashpad.display()),
        format!("--proxy-server=http://127.0.0.1:{proxy_port}"),
        "--proxy-bypass-list=<-loopback>".to_string(),
        format!("--load-extension={ext_dir}"),
        format!("--disable-extensions-except={ext_dir}"),
    ];

    let webrtc_policy = match fp.webrtc {
        WebRtcMode::Disabled | WebRtcMode::ProxyOnly => "disable_non_proxied_udp",
        WebRtcMode::PublicOnly => "default_public_interface_only",
    };
    args.push(format!("--force-webrtc-ip-handling-policy={webrtc_policy}"));
    args.push(format!("--lang={}", fp.locale));
    args.push(format!("--user-agent={}", fp.user_agent));
    if fp.screen.width > 0 && fp.screen.height > 0 {
        args.push(format!(
            "--window-size={},{}",
            fp.screen.width, fp.screen.height
        ));
    }
    args.push("--no-first-run".to_string());
    args.push("--no-default-browser-check".to_string());
    args.push("--hide-crash-restore-bubble".to_string());
    args.push("--disable-session-crashed-bubble".to_string());
    args.push("--disable-sync".to_string());
    args.push("--no-service-autorun".to_string());
    args.push("--disable-background-mode".to_string());
    args.push("--disable-background-networking".to_string());
    args.push("--disable-crash-reporter".to_string());
    args.push("--disable-breakpad".to_string());
    args.push("--metrics-recording-only".to_string());
    args.push("--disable-component-update".to_string());
    args.push("--disable-domain-reliability".to_string());
    args.push(
        "--disable-features=Translate,OptimizationHints,MediaRouter,DialMediaRouteProvider"
            .to_string(),
    );
    args.push("--password-store=basic".to_string());
    #[cfg(target_os = "macos")]
    {
        args.push("--use-mock-keychain".to_string());
        args.push("--disable-metal-shader-cache".to_string());
    }

    if let Some(port) = cdp_port {
        args.push(format!("--remote-debugging-port={port}"));
        args.push("--remote-debugging-address=127.0.0.1".to_string());
    }

    if let Some(url) = start_url.map(str::trim).filter(|u| !u.is_empty()) {
        args.push(url.to_string());
    }

    args
}
