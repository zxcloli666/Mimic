use crate::mcp_harness::pid_alive;
use mimic_core::{Profile, ProfilePaths};
use mimic_launcher::{ManagedBinary, build_launch_spec_with_cdp, prepare_profile_sandbox};
use serde_json::Value;
use std::fs;
use std::net::TcpListener;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

pub const PROBE_POPUP_JS: &str = r#"(() => ({
  offlineVisible: !document.getElementById('offline-view')?.classList.contains('hidden'),
  mainVisible: !document.getElementById('main-view')?.classList.contains('hidden'),
  authVisible: !document.getElementById('auth-view')?.classList.contains('hidden'),
  offlineReason: document.getElementById('offline-reason')?.textContent || '',
  allTitle: document.getElementById('all-title')?.textContent || '',
  allText: document.getElementById('all-list')?.textContent || '',
}))()"#;

pub const CLICK_POPUP_REFRESH_JS: &str = r#"(() => {
  const b = document.getElementById('refresh-btn');
  if (!b) return false;
  b.click();
  return true;
})()"#;

pub const CLICK_POPUP_RETRY_JS: &str = r#"(() => {
  const b = document.getElementById('retry-btn');
  if (!b) return false;
  b.click();
  return true;
})()"#;

pub const CLICK_DROPDOWN_RETRY_JS: &str = r#"(() => {
  const h = document.querySelector('[data-mimic-vault-ui="dropdown"]');
  const btn = h && h.shadowRoot ? h.shadowRoot.querySelector('.btn-primary') : null;
  if (!btn || !btn.textContent.includes('Повторить')) return false;
  btn.click();
  return true;
})()"#;

pub const CLICK_SAVE_BAR_RETRY_JS: &str = r#"(() => {
  const h = document.querySelector('[data-mimic-vault-ui="save-bar"]');
  if (!h || !h.shadowRoot) return false;
  const btns = Array.from(h.shadowRoot.querySelectorAll('button.btn-primary'));
  const retry = btns.find((b) => b.style.display !== 'none' && b.textContent.includes('Повторить'));
  if (!retry) return false;
  retry.click();
  return true;
})()"#;

pub fn closed_local_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.local_addr().unwrap().port()
}

pub async fn wait_extension_id(cdp_port: u16, paths: &ProfilePaths) -> String {
    let ext_path = paths.extension_dir.to_string_lossy().to_string();
    for _ in 0..40 {
        if let Ok(Ok((200, body))) = tokio::time::timeout(
            Duration::from_secs(2),
            http_get_local_opt(cdp_port, "/json/list"),
        )
        .await
            && let Ok(Value::Array(items)) = serde_json::from_str::<Value>(&body)
        {
            for item in items {
                if let Some(url) = item["url"].as_str()
                    && (url.contains("/vault_bg") || url.ends_with("/newtab.html"))
                    && let Some(rest) = url.strip_prefix("chrome-extension://")
                    && let Some((id, _)) = rest.split_once('/')
                    && !id.is_empty()
                {
                    return id.to_string();
                }
            }
        }
        if let Some(id) = read_ext_id_from_secure_prefs(&paths.browser_data_dir, &ext_path) {
            return id;
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
    panic!("failed to discover Mimic extension id on cdp port {cdp_port}");
}

async fn http_get_local_opt(port: u16, path: &str) -> Result<(u16, String), ()> {
    let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .map_err(|_| ())?;
    let req = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    stream.write_all(req.as_bytes()).await.map_err(|_| ())?;
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let header_end = loop {
        let n = stream.read(&mut chunk).await.map_err(|_| ())?;
        if n == 0 {
            return Err(());
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos + 4;
        }
    };
    let head = String::from_utf8_lossy(&buf[..header_end]);
    let status = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    let content_len = head
        .lines()
        .find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.eq_ignore_ascii_case("content-length")
                .then(|| v.trim().parse::<usize>().ok())
                .flatten()
        });
    if let Some(len) = content_len {
        while buf.len() < header_end + len {
            let n = stream.read(&mut chunk).await.map_err(|_| ())?;
            if n == 0 {
                break;
            }
            buf.extend_from_slice(&chunk[..n]);
        }
    }
    let body = String::from_utf8_lossy(&buf[header_end..]).to_string();
    Ok((status, body))
}

fn read_ext_id_from_secure_prefs(browser_data_dir: &Path, expected_ext_path: &str) -> Option<String> {
    let raw = fs::read_to_string(browser_data_dir.join("Default/Secure Preferences")).ok()?;
    let root: Value = serde_json::from_str(&raw).ok()?;
    let settings = root.get("extensions")?.get("settings")?.as_object()?;
    for (id, entry) in settings {
        if entry.get("path").and_then(Value::as_str) == Some(expected_ext_path) {
            return Some(id.clone());
        }
    }
    None
}

pub async fn seed_legacy_v1_cached_service_worker(
    profile: &Profile,
    paths: &ProfilePaths,
    browser: &ManagedBinary,
) {
    paths.ensure_dirs().unwrap();
    prepare_profile_sandbox(paths, &profile.name).unwrap();
    fs::create_dir_all(&paths.extension_dir).unwrap();

    let dead_port = closed_local_port();
    let legacy_manifest = serde_json::json!({
        "manifest_version": 3,
        "name": "Mimic Environment",
        "version": "1.0.0",
        "permissions": ["tabs", "storage"],
        "host_permissions": ["<all_urls>"],
        "background": { "service_worker": "vault_bg.js" },
        "chrome_url_overrides": { "newtab": "newtab.html" }
    });
    fs::write(
        paths.extension_dir.join("manifest.json"),
        serde_json::to_string_pretty(&legacy_manifest).unwrap(),
    )
    .unwrap();
    fs::write(
        paths.extension_dir.join("newtab.html"),
        "<!doctype html><html><head><title>boot</title></head><body><script src=\"newtab.js\"></script></body></html>",
    )
    .unwrap();
    fs::write(
        paths.extension_dir.join("newtab.js"),
        "chrome.runtime.sendMessage({ type: 'vault_status' }, (r) => { document.title = 'legacy:' + (r && r.error); });",
    )
    .unwrap();
    let legacy_bg = format!(
        "const BRIDGE_URL = \"http://127.0.0.1:{dead_port}\";\n\
         chrome.runtime.onMessage.addListener((msg, _s, send) => {{\n\
           if (msg && msg.type === \"vault_status\") {{ send({{ ok: false, error: \"bridge_unreachable\" }}); return false; }}\n\
           send({{ ok: false, error: \"unknown_message\" }});\n\
           return false;\n\
         }});\n"
    );
    fs::write(paths.extension_dir.join("vault_bg.js"), legacy_bg).unwrap();

    let cdp_port = closed_local_port();
    let spec = build_launch_spec_with_cdp(
        profile,
        paths,
        browser,
        closed_local_port(),
        None,
        Some("chrome://newtab"),
        Some(cdp_port),
    );
    let mut cmd = Command::new(&spec.program);
    cmd.args(&spec.args)
        .current_dir(&spec.working_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    for (k, v) in &spec.env {
        cmd.env(k, v);
    }
    let mut child = cmd.spawn().expect("spawn legacy v1 browser");

    let mut legacy_sw_ran = false;
    let mut last_body = String::new();
    for _ in 0..45 {
        if let Ok(Ok((200, body))) =
            tokio::time::timeout(Duration::from_secs(2), http_get_local_opt(cdp_port, "/json/list"))
                .await
        {
            if body.contains("/vault_bg.js") {
                legacy_sw_ran = true;
                tokio::time::sleep(Duration::from_millis(400)).await;
                break;
            }
            last_body = body;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }

    let pid = child.id();
    let _ = Command::new("kill").args(["-TERM", &pid.to_string()]).status();
    for _ in 0..40 {
        if matches!(child.try_wait(), Ok(Some(_))) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let _ = child.kill();
    let _ = child.wait();
    for _ in 0..20 {
        if !pid_alive(pid) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(
        legacy_sw_ran,
        "legacy 1.0.0 service worker did not execute during seed run; last /json/list={last_body}"
    );
    let secure_prefs =
        fs::read_to_string(paths.browser_data_dir.join("Default/Secure Preferences"))
            .unwrap_or_default();
    assert!(
        secure_prefs.contains("\"service_worker_registration_info\"")
            && secure_prefs.contains("\"1.0.0\""),
        "failed to seed legacy 1.0.0 service_worker_registration_info before upgrade"
    );
}
