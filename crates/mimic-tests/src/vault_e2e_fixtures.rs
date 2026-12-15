use crate::mcp_harness::{McpClient, http_get_local};
use mimic_vault::{VAULT_TOKEN_HEADER, VaultEntry, VaultManager};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

pub const STEP1_EMAIL_HTML: &str = r#"<!doctype html>
<html><head><meta charset="utf-8"><title>Step 1 - Email</title></head><body>
  <h1>Sign In - Step 1</h1>
  <form id="step1-form" action="/step2" method="get">
    <input id="email" name="email" type="email" autocomplete="username" placeholder="Email" />
    <button id="next-btn" type="submit">Next</button>
  </form>
</body></html>"#;

pub const STEP2_PASS_HTML: &str = r#"<!doctype html>
<html><head><meta charset="utf-8"><title>Step 2 - Password</title></head><body>
  <h1>Sign In - Step 2</h1>
  <form id="step2-form" action="/dashboard" method="get">
    <input id="step2-pass" name="password" type="password" autocomplete="current-password" placeholder="Password" />
    <button id="signin-btn" type="submit">Sign In</button>
  </form>
</body></html>"#;

pub const DASHBOARD_HTML: &str = r#"<!doctype html>
<html><head><meta charset="utf-8"><title>Account Dashboard</title></head><body>
  <h1>Welcome Dashboard</h1>
  <p id="status">Authenticated</p>
</body></html>"#;

pub const LOGIN_UPDATE_HTML: &str = r#"<!doctype html>
<html><head><meta charset="utf-8"><title>Mimic Vault Login</title></head><body>
  <form id="login-form" onsubmit="return false;">
    <input id="user" name="user" type="text" autocomplete="username" placeholder="Username" />
    <input id="pass" name="pass" type="password" autocomplete="current-password" placeholder="Password" />
    <button id="login-submit" type="submit">Sign In</button>
  </form>
</body></html>"#;

pub const PROBE_SAVE_BAR_JS: &str = r#"(() => {
  const h = document.querySelector('[data-mimic-vault-ui="save-bar"]');
  if (!h || !h.shadowRoot) return null;
  const title = h.shadowRoot.querySelector('.bar-title')?.textContent || '';
  const inputs = Array.from(h.shadowRoot.querySelectorAll('input.field-input'));
  const btn = h.shadowRoot.querySelector('.btn-primary');
  return {
    title,
    username: inputs[0] ? inputs[0].value : '',
    password: inputs[1] ? inputs[1].value : '',
    button: btn ? btn.textContent : '',
  };
})()"#;

pub const CLICK_SAVE_BAR_JS: &str = r#"(() => {
  const h = document.querySelector('[data-mimic-vault-ui="save-bar"]');
  const btn = h && h.shadowRoot ? h.shadowRoot.querySelector('.btn-primary') : null;
  if (!btn) return false;
  btn.click();
  return true;
})()"#;

pub const CLICK_KEY_BTN_JS: &str = r#"(() => {
  const h = document.querySelector('[data-mimic-vault-ui="keys"]');
  const btn = h && h.shadowRoot ? h.shadowRoot.querySelector('.key-btn') : null;
  if (!btn) return false;
  btn.click();
  return true;
})()"#;

pub const PROBE_DROPDOWN_JS: &str = r#"(() => {
  const h = document.querySelector('[data-mimic-vault-ui="dropdown"]');
  return h && h.shadowRoot ? h.shadowRoot.textContent : '';
})()"#;

pub const CLICK_DROPDOWN_ITEM_JS: &str = r#"(() => {
  const h = document.querySelector('[data-mimic-vault-ui="dropdown"]');
  const item = h && h.shadowRoot ? h.shadowRoot.querySelector('.item') : null;
  if (!item) return null;
  item.dispatchEvent(new MouseEvent('mousedown', { bubbles: true, cancelable: true }));
  return {
    user: document.getElementById('user')?.value || '',
    pass: document.getElementById('pass')?.value || '',
  };
})()"#;

pub const INLINE_UNLOCK_JS: &str = r#"(() => {
  const h = document.querySelector('[data-mimic-vault-ui="dropdown"]');
  if (!h || !h.shadowRoot) return false;
  const inp = h.shadowRoot.querySelector('input.field-input');
  const btn = h.shadowRoot.querySelector('.btn-primary');
  if (!inp || !btn) return false;
  inp.value = 'MasterPass!2026';
  btn.click();
  return true;
})()"#;

pub async fn http_post_json_local(
    port: u16,
    path: &str,
    header: Option<(&str, &str)>,
    body: &Value,
) -> (u16, String) {
    let payload = serde_json::to_string(body).unwrap();
    let mut stream = TcpStream::connect(("127.0.0.1", port))
        .await
        .expect("connect local server");
    let mut req = format!(
        "POST {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
        payload.len()
    );
    if let Some((k, v)) = header {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");
    req.push_str(&payload);
    stream.write_all(req.as_bytes()).await.unwrap();
    let mut raw = String::new();
    stream.read_to_string(&mut raw).await.unwrap();
    let status = raw
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    let resp_body = raw
        .split_once("\r\n\r\n")
        .map(|(_, b)| b.to_string())
        .unwrap_or_default();
    (status, resp_body)
}

pub async fn poll_eval<F>(
    mcp: &mut McpClient,
    profile_id: &str,
    expression: &str,
    attempts: usize,
    predicate: F,
) -> Value
where
    F: Fn(&Value) -> bool,
{
    let mut last = Value::Null;
    for _ in 0..attempts {
        let res = mcp
            .call_tool_json(
                "browser_eval",
                json!({ "profile_id": profile_id, "expression": expression }),
            )
            .await;
        last = res["value"].clone();
        if predicate(&last) {
            return last;
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
    last
}

pub async fn wait_kdbx_entry(
    vault_path: &Path,
    master_pass: &str,
    expected_user: &str,
    expected_pass: &str,
) -> Vec<VaultEntry> {
    for _ in 0..25 {
        let reloaded = VaultManager::new(vault_path.to_path_buf());
        if reloaded.unlock(master_pass).is_ok()
            && let Ok(entries) = reloaded.list_entries(None, None)
            && entries
                .iter()
                .any(|e| e.username == expected_user && e.password == expected_pass)
        {
            let raw = fs::read(vault_path).unwrap();
            assert!(
                !raw.windows(expected_pass.len())
                    .any(|w| w == expected_pass.as_bytes()),
                "plaintext password leaked in .kdbx"
            );
            return entries;
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
    let reloaded = VaultManager::new(vault_path.to_path_buf());
    reloaded.unlock(master_pass).unwrap();
    let entries = reloaded.list_entries(None, None).unwrap();
    panic!(
        "expected {expected_user}/{expected_pass} in .kdbx, got: {:?}",
        entries.iter().map(|e| (&e.username, &e.password)).collect::<Vec<_>>()
    );
}

pub async fn verify_bridge_lock_unlock_and_search(
    port: u16,
    token: &str,
    master_pass: &str,
    expected_user: &str,
    expected_pass: &str,
) {
    let hdr = Some((VAULT_TOKEN_HEADER, token));
    let (st_lock, lock_body) = http_post_json_local(port, "/v1/lock", hdr, &json!({})).await;
    assert_eq!(st_lock, 200, "lock failed: {lock_body}");
    let lock_json: Value = serde_json::from_str(&lock_body).unwrap();
    assert_eq!(lock_json["unlocked"].as_bool(), Some(false));

    let (st_bad, _) = http_post_json_local(
        port,
        "/v1/unlock",
        hdr,
        &json!({ "master_password": "wrong-password" }),
    )
    .await;
    assert_eq!(st_bad, 403, "expected 403 on wrong master password");

    let (st_ok, ok_body) = http_post_json_local(
        port,
        "/v1/unlock",
        hdr,
        &json!({ "master_password": master_pass }),
    )
    .await;
    assert_eq!(st_ok, 200, "expected 200 on right master password: {ok_body}");
    let ok_json: Value = serde_json::from_str(&ok_body).unwrap();
    assert_eq!(ok_json["unlocked"].as_bool(), Some(true));

    let (st_ent, ent_body) = http_get_local(port, "/v1/entries?query=smm", hdr).await;
    assert_eq!(st_ent, 200, "entries search failed: {ent_body}");
    let ent_json: Value = serde_json::from_str(&ent_body).unwrap();
    let entries = ent_json["entries"].as_array().expect("entries array");
    assert!(
        entries.iter().any(|e| {
            e["username"].as_str() == Some(expected_user)
                && e["password"].as_str() == Some(expected_pass)
        }),
        "expected {expected_user} in /v1/entries search: {ent_body}"
    );
}
