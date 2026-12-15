use crate::cdp::client::CdpConnection;
use crate::cdp::deep::DEEP_DOM_HELPER_JS;
use crate::cdp::scripts::{snapshot_script, wait_condition_script};
use crate::error::McpError;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

const DEFAULT_NAV_TIMEOUT_MS: u64 = 15_000;
const DEFAULT_WAIT_TIMEOUT_MS: u64 = 10_000;
const POLL_MS: u64 = 120;

pub async fn eval_js(conn: &mut CdpConnection, expression: &str) -> Result<Value, McpError> {
    let res = conn
        .send(
            "Runtime.evaluate",
            json!({
                "expression": expression,
                "awaitPromise": true,
                "returnByValue": true
            }),
        )
        .await?;

    if let Some(exc) = res.get("exceptionDetails") {
        let detail = exc
            .pointer("/exception/description")
            .and_then(Value::as_str)
            .or_else(|| exc.get("text").and_then(Value::as_str))
            .unwrap_or("JavaScript evaluation threw an exception");
        return Err(McpError::Cdp(detail.to_string()));
    }

    Ok(res
        .pointer("/result/value")
        .cloned()
        .unwrap_or(Value::Null))
}

pub async fn navigate(
    conn: &mut CdpConnection,
    url: &str,
    timeout_ms: Option<u64>,
) -> Result<Value, McpError> {
    let _ = conn.send("Page.enable", json!({})).await;
    let nav = conn.send("Page.navigate", json!({ "url": url })).await?;
    if let Some(err_text) = nav.get("errorText").and_then(Value::as_str)
        && !err_text.is_empty()
    {
        return Err(McpError::Cdp(format!("navigation failed: {err_text}")));
    }

    let wait_ms = timeout_ms.unwrap_or(DEFAULT_NAV_TIMEOUT_MS);
    wait_for_load(conn, wait_ms).await?;
    page_summary(conn).await
}

pub async fn history(
    conn: &mut CdpConnection,
    action: &str,
    timeout_ms: Option<u64>,
) -> Result<Value, McpError> {
    let _ = conn.send("Page.enable", json!({})).await;
    match action {
        "reload" => {
            conn.send("Page.reload", json!({})).await?;
        }
        "back" | "forward" => {
            let hist = conn.send("Page.getNavigationHistory", json!({})).await?;
            let current = hist
                .get("currentIndex")
                .and_then(Value::as_i64)
                .ok_or_else(|| McpError::Cdp("missing currentIndex in navigation history".into()))?;
            let entries = hist
                .get("entries")
                .and_then(Value::as_array)
                .ok_or_else(|| McpError::Cdp("missing entries in navigation history".into()))?;
            let target_idx = if action == "back" {
                current - 1
            } else {
                current + 1
            };
            if target_idx < 0 || (target_idx as usize) >= entries.len() {
                return Err(McpError::Cdp(format!("cannot navigate {action}: no entry")));
            }
            let entry_id = entries[target_idx as usize]
                .get("id")
                .and_then(Value::as_i64)
                .ok_or_else(|| McpError::Cdp("history entry missing id".into()))?;
            conn.send("Page.navigateToHistoryEntry", json!({ "entryId": entry_id }))
                .await?;
        }
        other => {
            return Err(McpError::InvalidArgs(format!(
                "history action must be 'back', 'forward', or 'reload', got '{other}'"
            )));
        }
    }

    let wait_ms = timeout_ms.unwrap_or(DEFAULT_NAV_TIMEOUT_MS);
    wait_for_load(conn, wait_ms).await?;
    page_summary(conn).await
}

pub async fn snapshot(
    conn: &mut CdpConnection,
    max_chars: Option<usize>,
    max_elements: Option<usize>,
) -> Result<Value, McpError> {
    let char_limit = max_chars.unwrap_or(8000).clamp(200, 64_000);
    let elem_limit = max_elements.unwrap_or(200).clamp(10, 1000);
    eval_js(conn, &snapshot_script(char_limit, elem_limit)).await
}

pub async fn scroll(
    conn: &mut CdpConnection,
    selector: Option<&str>,
    delta_x: f64,
    delta_y: f64,
    to_top: bool,
    to_bottom: bool,
) -> Result<Value, McpError> {
    let sel_json = serde_json::to_string(&selector).unwrap_or_else(|_| "null".to_string());
    let script = format!(
        r#"(() => {{
{DEEP_DOM_HELPER_JS}
  const sel = {sel_json};
  if (sel) {{
    const hit = __deepQuery(sel);
    if (!hit) return {{ ok: false, error: 'selector not found' }};
    hit.el.scrollIntoView({{ block: 'center', inline: 'center', behavior: 'instant' }});
  }} else if ({to_top}) {{
    window.scrollTo(0, 0);
  }} else if ({to_bottom}) {{
    window.scrollTo(0, document.documentElement.scrollHeight);
  }} else {{
    window.scrollBy({delta_x}, {delta_y});
  }}
  return {{
    ok: true,
    scroll_x: Math.round(window.scrollX),
    scroll_y: Math.round(window.scrollY),
    scroll_height: document.documentElement.scrollHeight,
    inner_height: window.innerHeight
  }};
}})()"#
    );
    let result = eval_js(conn, &script).await?;
    if result.get("ok").and_then(Value::as_bool) == Some(false) {
        let err = result
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("scroll failed");
        return Err(McpError::Cdp(err.to_string()));
    }
    Ok(result)
}

pub async fn wait_for(
    conn: &mut CdpConnection,
    selector: Option<&str>,
    text: Option<&str>,
    visible: bool,
    timeout_ms: Option<u64>,
) -> Result<Value, McpError> {
    if selector.is_none() && text.is_none() {
        return Err(McpError::InvalidArgs(
            "browser_wait_for requires either 'selector' or 'text'".into(),
        ));
    }
    let limit = Duration::from_millis(timeout_ms.unwrap_or(DEFAULT_WAIT_TIMEOUT_MS));
    let started = Instant::now();
    let script = wait_condition_script(selector, text, visible);

    loop {
        if let Ok(Value::Bool(true)) = eval_js(conn, &script).await {
            return Ok(json!({
                "found": true,
                "selector": selector,
                "text": text,
                "elapsed_ms": started.elapsed().as_millis() as u64
            }));
        }
        if started.elapsed() >= limit {
            return Err(McpError::Timeout(format!(
                "timed out after {} ms waiting for condition",
                limit.as_millis()
            )));
        }
        tokio::time::sleep(Duration::from_millis(POLL_MS)).await;
    }
}

pub async fn screenshot(
    conn: &mut CdpConnection,
    full_page: bool,
    selector: Option<&str>,
) -> Result<(String, Value), McpError> {
    let _ = conn.send("Page.enable", json!({})).await;
    let mut params = json!({
        "format": "png",
        "fromSurface": true
    });

    if let Some(sel) = selector {
        let sel_json = serde_json::to_string(sel)?;
        let clip_script = format!(
            r#"(() => {{
{DEEP_DOM_HELPER_JS}
  const hit = __deepQuery({sel_json});
  if (!hit) return null;
  hit.el.scrollIntoView({{ block: 'center', inline: 'center', behavior: 'instant' }});
  const r = __vpRect(hit.el, hit.ctx);
  return {{ x: r.left + window.scrollX, y: r.top + window.scrollY, width: Math.max(1, r.width), height: Math.max(1, r.height), scale: 1 }};
}})()"#
        );
        let clip = eval_js(conn, &clip_script).await?;
        if clip.is_null() {
            return Err(McpError::Cdp(format!("element not found for screenshot: {sel}")));
        }
        params["clip"] = clip;
        params["captureBeyondViewport"] = json!(true);
    } else if full_page {
        params["captureBeyondViewport"] = json!(true);
    }

    let res = conn.send("Page.captureScreenshot", params).await?;
    let data = res
        .get("data")
        .and_then(Value::as_str)
        .ok_or_else(|| McpError::Cdp("Page.captureScreenshot missing base64 data".into()))?
        .to_string();

    let summary = page_summary(conn).await.unwrap_or_else(|_| json!({}));
    let meta = json!({
        "url": summary.get("url").cloned().unwrap_or(Value::Null),
        "title": summary.get("title").cloned().unwrap_or(Value::Null),
        "full_page": full_page,
        "base64_len": data.len()
    });
    Ok((data, meta))
}

pub async fn cookies_get(
    conn: &mut CdpConnection,
    urls: Option<Vec<String>>,
) -> Result<Value, McpError> {
    let _ = conn.send("Network.enable", json!({})).await;
    let params = match urls {
        Some(list) if !list.is_empty() => json!({ "urls": list }),
        _ => json!({}),
    };
    let res = conn.send("Network.getCookies", params).await?;
    Ok(json!({
        "cookies": res.get("cookies").cloned().unwrap_or_else(|| json!([]))
    }))
}

pub async fn cookies_set(conn: &mut CdpConnection, params: Value) -> Result<Value, McpError> {
    let _ = conn.send("Network.enable", json!({})).await;
    let res = conn.send("Network.setCookie", params).await?;
    let success = res.get("success").and_then(Value::as_bool).unwrap_or(false);
    Ok(json!({ "success": success }))
}

async fn wait_for_load(conn: &mut CdpConnection, timeout_ms: u64) -> Result<(), McpError> {
    tokio::time::sleep(Duration::from_millis(80)).await;
    let deadline = Instant::now() + Duration::from_millis(timeout_ms);
    loop {
        if let Ok(Value::String(state)) = eval_js(conn, "document.readyState").await
            && state == "complete"
        {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(POLL_MS)).await;
    }
}

async fn page_summary(conn: &mut CdpConnection) -> Result<Value, McpError> {
    eval_js(
        conn,
        "({ url: location.href, title: document.title || '', ready_state: document.readyState })",
    )
    .await
}
