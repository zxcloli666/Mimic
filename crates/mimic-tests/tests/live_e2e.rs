use mimic_core::{
    AppDirs, FingerprintSpec, Profile, ProfilePaths, ProxyConfig, ProxyProtocol, TargetBrowser,
    TargetOs, WebRtcMode, parse_proxy_str,
};
use mimic_fingerprint::{HeaderProfile, write_chromium_bundle};
use mimic_launcher::{
    LaunchManager, ManagedBinary, RuntimeManager, build_launch_spec, prepare_profile_sandbox,
};
use mimic_proxy::{ProfileProxyBridge, ProxyBridgeOptions, check_proxy};
use mimic_tests::net_helpers::spawn_http_echo_server;
use serde_json::Value;
use std::fs;
use std::net::TcpListener;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::Duration;
use tempfile::TempDir;

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

fn proc_cmdline(pid: u32) -> String {
    let out = Command::new("ps").args(["-p", &pid.to_string(), "-o", "command="]).output().unwrap();
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

async fn pick_two_live_proxies(path: &Path) -> Vec<(ProxyConfig, String, u64)> {
    let raw = fs::read_to_string(path).expect("read MIMIC_LIVE_PROXY_FILE");
    let mut picked = Vec::new();
    let mut seen_ips = std::collections::HashSet::new();

    for line in raw.lines() {
        if line.contains("geo-ru") {
            continue;
        }
        let token = line.trim().split_whitespace().next().unwrap_or("");
        if !token.starts_with("socks5://") {
            continue;
        }
        let Ok(cfg) = parse_proxy_str(token, ProxyProtocol::Socks5) else {
            continue;
        };
        let res = check_proxy(&cfg, None).await;
        if let Some(pw) = cfg.password.as_deref() {
            assert!(!res.message.contains(pw), "password leaked in check_proxy");
        }
        if res.ok
            && let Some(ip) = res.external_ip
            && seen_ips.insert(ip.clone())
        {
            println!(
                "LIVE_PROXY_CHECK ok host={}:{} external_ip={} latency_ms={}",
                cfg.host, cfg.port, ip, res.latency_ms
            );
            picked.push((cfg, ip, res.latency_ms));
            if picked.len() == 2 {
                break;
            }
        }
    }
    assert_eq!(picked.len(), 2, "expected 2 live proxies with distinct IPs");
    picked
}

async fn run_cdp_profile(
    binary: &ManagedBinary,
    probe_script: &Path,
    profile: &Profile,
    paths: &ProfilePaths,
    echo_url: &str,
    ip_url: &str,
    cookie_key: &str,
    cookie_val: &str,
) -> (Value, String) {
    paths.ensure_dirs().unwrap();
    prepare_profile_sandbox(paths, &profile.name).unwrap();
    write_chromium_bundle(paths, &profile.fingerprint).unwrap();

    let normalizer = Arc::new(HeaderProfile::from_fingerprint(&profile.fingerprint));
    let mut proxy_cfg = profile.proxy.clone();
    proxy_cfg.tls_mitm = false;
    let bridge = ProfileProxyBridge::spawn(
        proxy_cfg,
        normalizer,
        ProxyBridgeOptions::default(),
    )
    .await
    .unwrap();

    let mut spec = build_launch_spec(profile, paths, binary, bridge.local_port(), None, Some("about:blank"));
    assert!(!spec.args.iter().any(|a| a.starts_with("--ignore-certificate-errors")), "bad cert flag");
    let cdp_port = free_port();
    spec.args.push(format!("--remote-debugging-port={cdp_port}"));
    spec.args.push("--headless=new".to_string());
    spec.args.push("--disable-gpu-sandbox".to_string());

    let mut cmd = Command::new(&spec.program);
    cmd.args(&spec.args)
        .current_dir(&spec.working_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    for (k, v) in &spec.env {
        cmd.env(k, v);
    }
    let mut child = cmd.spawn().expect("spawn managed Chromium");

    let proc_cmd = proc_cmdline(child.id());

    let node_out = tokio::process::Command::new("node")
        .args([probe_script.to_str().unwrap(), &cdp_port.to_string(), echo_url, ip_url, cookie_key, cookie_val])
        .output()
        .await
        .expect("run cdp_probe.mjs");

    let _ = child.kill();
    let _ = child.wait();
    bridge.shutdown().await;

    assert!(
        node_out.status.success(),
        "cdp_probe failed for {}:\nstdout={}\nstderr={}",
        profile.name,
        String::from_utf8_lossy(&node_out.stdout),
        String::from_utf8_lossy(&node_out.stderr),
    );
    let parsed: Value = serde_json::from_slice(&node_out.stdout).unwrap();
    (parsed, proc_cmd)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "requires provisioned managed Chromium and MIMIC_LIVE_PROXY_FILE"]
async fn live_e2e_managed_chromium_proxies_isolation_and_personas() {
    let data_root = AppDirs::default_data_root();
    let runtime = RuntimeManager::new(data_root.clone());
    let binary = runtime
        .managed_binary()
        .expect("managed Chromium must be installed in Mimic data_root");

    let bin_str = binary.binary_path.to_string_lossy().to_string();
    assert!(
        bin_str.contains("Mimic/runtime/browser"),
        "managed binary must live in Mimic runtime/browser dir: {bin_str}"
    );
    assert!(
        bin_str.contains("Mimic Browser.app"),
        "macOS managed bundle must be rebranded Mimic Browser.app: {bin_str}"
    );
    assert!(!bin_str.contains("Brave"), "must never use Brave: {bin_str}");
    assert!(!bin_str.contains("Chrome for Testing"), "must never use CfT: {bin_str}");
    let repo_root = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).unwrap();
    assert!(!binary.binary_path.starts_with(repo_root), "must stay outside git repo");

    let temp_dir = TempDir::new().unwrap();
    let manager = LaunchManager::new(data_root.clone());
    let smoke_profile = Profile::new("SmokeLaunch", TargetBrowser::Chrome, TargetOs::MacOs);
    let smoke_paths = ProfilePaths::for_profile(temp_dir.path(), &smoke_profile.id).unwrap();
    let session = manager.launch_profile(&smoke_profile, &smoke_paths, None).await.unwrap();
    tokio::time::sleep(Duration::from_millis(2000)).await;
    let smoke_cmd = proc_cmdline(session.pid);
    assert!(smoke_cmd.contains("Mimic/runtime/browser"), "smoke cmd: {smoke_cmd}");
    assert!(smoke_cmd.contains("Mimic Browser.app"), "smoke cmd: {smoke_cmd}");
    assert!(!smoke_cmd.contains("--ignore-certificate-errors"), "bad flag in cmd: {smoke_cmd}");
    assert!(!smoke_cmd.contains("Brave"), "smoke cmd leaked Brave: {smoke_cmd}");
    assert!(manager.stop_profile(&smoke_profile.id).await.unwrap());

    let prefs_after_stop: Value = serde_json::from_str(
        &fs::read_to_string(smoke_paths.browser_data_dir.join("Default/Preferences")).unwrap(),
    ).unwrap();
    assert_eq!(prefs_after_stop["profile"]["exit_type"].as_str(), Some("Normal"));
    assert_eq!(prefs_after_stop["profile"]["exited_cleanly"].as_bool(), Some(true));

    let relaunch = manager.launch_profile(&smoke_profile, &smoke_paths, None).await.unwrap();
    tokio::time::sleep(Duration::from_millis(2000)).await;
    if let (Ok(cap_bin), Ok(shot_path)) = (
        std::env::var("MIMIC_WINDOW_CAPTURE_BIN"),
        std::env::var("MIMIC_SCREENSHOT_PATH"),
    ) {
        let cap = Command::new(cap_bin).args([&relaunch.pid.to_string(), &shot_path]).output().unwrap();
        println!("WINDOW_CAPTURE status={} out={} err={}", cap.status,
            String::from_utf8_lossy(&cap.stdout).trim(), String::from_utf8_lossy(&cap.stderr).trim());
    }
    assert!(manager.stop_profile(&smoke_profile.id).await.unwrap());
    println!("REAL_LAUNCH_MANAGER_OK pid={} relaunch_pid={} binary={}", session.pid, relaunch.pid, bin_str);

    let proxy_file = std::env::var("MIMIC_LIVE_PROXY_FILE").expect("MIMIC_LIVE_PROXY_FILE");
    let probe_script = std::env::var("MIMIC_CDP_PROBE").expect("MIMIC_CDP_PROBE");
    let proxies = pick_two_live_proxies(Path::new(&proxy_file)).await;
    let echo_port = spawn_http_echo_server().await;

    let mut p_chrome = Profile::new("LiveChromeWin", TargetBrowser::Chrome, TargetOs::Windows);
    p_chrome.proxy = proxies[0].0.clone();
    p_chrome.fingerprint = FingerprintSpec::preset(TargetBrowser::Chrome, TargetOs::Windows, 101);
    p_chrome.fingerprint.timezone = "America/New_York".to_string();
    p_chrome.fingerprint.locale = "en-US".to_string();
    p_chrome.fingerprint.accept_language = "en-US,en;q=0.9".to_string();
    p_chrome.fingerprint.webrtc = WebRtcMode::ProxyOnly;

    let mut p_safari = Profile::new("LiveSafariMac", TargetBrowser::Safari, TargetOs::MacOs);
    p_safari.proxy = proxies[1].0.clone();
    p_safari.fingerprint = FingerprintSpec::preset(TargetBrowser::Safari, TargetOs::MacOs, 202);
    p_safari.fingerprint.timezone = "Europe/Moscow".to_string();
    p_safari.fingerprint.locale = "ru-RU".to_string();
    p_safari.fingerprint.accept_language = "ru-RU,ru;q=0.9,en-US;q=0.8".to_string();
    p_safari.fingerprint.webrtc = WebRtcMode::Disabled;

    let mut p_edge = Profile::new("LiveEdgeWin", TargetBrowser::Edge, TargetOs::Windows);
    p_edge.fingerprint = FingerprintSpec::preset(TargetBrowser::Edge, TargetOs::Windows, 303);
    p_edge.fingerprint.timezone = "Europe/Berlin".to_string();
    p_edge.fingerprint.locale = "de-DE".to_string();
    p_edge.fingerprint.accept_language = "de-DE,de;q=0.9,en;q=0.8".to_string();

    let mut p_ff = Profile::new("LiveFirefoxLinux", TargetBrowser::Firefox, TargetOs::Linux);
    p_ff.fingerprint = FingerprintSpec::preset(TargetBrowser::Firefox, TargetOs::Linux, 404);
    p_ff.fingerprint.timezone = "Europe/London".to_string();
    p_ff.fingerprint.locale = "en-GB".to_string();
    p_ff.fingerprint.accept_language = "en-GB,en;q=0.9".to_string();
    p_ff.fingerprint.webrtc = WebRtcMode::Disabled;

    let paths_chrome = ProfilePaths::for_profile(temp_dir.path(), &p_chrome.id).unwrap();
    let paths_safari = ProfilePaths::for_profile(temp_dir.path(), &p_safari.id).unwrap();
    let paths_edge = ProfilePaths::for_profile(temp_dir.path(), &p_edge.id).unwrap();
    let paths_ff = ProfilePaths::for_profile(temp_dir.path(), &p_ff.id).unwrap();

    let local_echo = format!("http://127.0.0.1:{echo_port}/verify");
    let remote_echo = "https://httpbingo.org/headers";

    let (res_c, cmd_c) = run_cdp_profile(
        &binary, Path::new(&probe_script), &p_chrome, &paths_chrome, remote_echo,
        "https://api.ipify.org/?format=text", "mimic_p1", "alpha",
    ).await;
    assert!(cmd_c.contains("Mimic/runtime/browser") && !cmd_c.contains("Brave"));
    assert!(!cmd_c.contains("--ignore-certificate-errors"));
    assert_eq!(res_c["externalIp"].as_str(), Some(proxies[0].1.as_str()));
    assert_eq!(res_c["postStorage"].as_str(), Some("alpha"));
    assert!(res_c["postCookie"].as_str().unwrap_or("").contains("mimic_p1=alpha"));
    assert_eq!(res_c["fp"]["webdriver"].as_bool(), Some(false));
    assert_eq!(res_c["fp"]["platform"].as_str(), Some("Win32"));
    assert_eq!(res_c["fp"]["hasUaData"].as_bool(), Some(true));
    assert_eq!(res_c["fp"]["uaData"]["platform"].as_str(), Some("Windows"));
    assert_eq!(res_c["fp"]["timezone"].as_str(), Some("America/New_York"));
    let body_c = res_c["echoBody"].as_str().unwrap().to_lowercase();
    assert!(body_c.contains("sec-ch-ua"), "chrome missing sec-ch-ua: {body_c}");
    assert!(body_c.contains("chrome/134.0.0.0"), "chrome missing ua: {body_c}");
    assert!(body_c.contains("en-us,en;q=0.9"), "chrome missing accept-language: {body_c}");

    let (res_s, cmd_s) = run_cdp_profile(
        &binary, Path::new(&probe_script), &p_safari, &paths_safari, remote_echo,
        "https://api.ipify.org/?format=text", "mimic_p2", "beta",
    ).await;
    assert!(cmd_s.contains("Mimic/runtime/browser") && !cmd_s.contains("Brave"));
    assert!(!cmd_s.contains("--ignore-certificate-errors"));
    assert_eq!(res_s["externalIp"].as_str(), Some(proxies[1].1.as_str()));
    assert_ne!(res_s["externalIp"], res_c["externalIp"]);
    assert!(!res_s["preCookie"].as_str().unwrap_or("").contains("mimic_p1"));
    assert!(res_s["preStorage"].is_null());
    assert_eq!(res_s["fp"]["webdriver"].as_bool(), Some(false));
    assert_eq!(res_s["fp"]["platform"].as_str(), Some("MacIntel"));
    assert_eq!(res_s["fp"]["hasUaData"].as_bool(), Some(false));
    assert_eq!(res_s["fp"]["timezone"].as_str(), Some("Europe/Moscow"));
    assert_eq!(res_s["fp"]["language"].as_str(), Some("ru-RU"));
    assert_eq!(res_s["fp"]["webglVendor"].as_str(), Some("Apple Inc."));
    assert_eq!(res_s["fp"]["webglRenderer"].as_str(), Some("Apple GPU"));
    assert!(res_s["fp"]["webrtcResult"].as_str().unwrap().starts_with("blocked:"));
    let body_s = res_s["echoBody"].as_str().unwrap().to_lowercase();
    assert!(!body_s.contains("sec-ch-ua"), "safari leaked sec-ch-ua: {body_s}");
    assert!(body_s.contains("safari/605.1.15"), "safari missing ua: {body_s}");
    assert!(body_s.contains("ru-ru,ru;q=0.9,en-us;q=0.8"), "safari missing accept-language: {body_s}");

    let (res_e, _) = run_cdp_profile(
        &binary, Path::new(&probe_script), &p_edge, &paths_edge, &local_echo, "SKIP", "", "",
    ).await;
    assert_eq!(res_e["fp"]["webdriver"].as_bool(), Some(false));
    assert_eq!(res_e["fp"]["platform"].as_str(), Some("Win32"));
    assert_eq!(res_e["fp"]["hasUaData"].as_bool(), Some(true));
    assert_eq!(res_e["fp"]["timezone"].as_str(), Some("Europe/Berlin"));
    assert!(res_e["echoBody"].as_str().unwrap().contains("Edg/134.0.0.0"));
    assert!(res_e["echoBody"].as_str().unwrap().contains("Microsoft Edge"));

    let (res_f, _) = run_cdp_profile(
        &binary, Path::new(&probe_script), &p_ff, &paths_ff, &local_echo, "SKIP", "", "",
    ).await;
    assert_eq!(res_f["fp"]["webdriver"].as_bool(), Some(false));
    assert_eq!(res_f["fp"]["platform"].as_str(), Some("Linux x86_64"));
    assert_eq!(res_f["fp"]["hasUaData"].as_bool(), Some(false));
    assert_eq!(res_f["fp"]["timezone"].as_str(), Some("Europe/London"));
    assert!(res_f["fp"]["webglVendor"].as_str().unwrap().contains("Mesa"));
    assert!(!res_f["echoBody"].as_str().unwrap().contains("sec-ch-ua"));
    assert!(res_f["echoBody"].as_str().unwrap().contains("Firefox/135.0"));

    println!(
        "LIVE_E2E_PASS chrome_ip={} safari_ip={} edge_tz={} ff_webgl={}",
        res_c["externalIp"], res_s["externalIp"], res_e["fp"]["timezone"], res_f["fp"]["webglVendor"]
    );
}
