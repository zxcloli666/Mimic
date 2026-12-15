use crate::cdp::client::CdpConnection;
use crate::cdp::deep::DEEP_DOM_HELPER_JS;
use crate::error::McpError;
use serde_json::{Value, json};
use std::path::Path;

pub async fn upload_files(
    conn: &mut CdpConnection,
    selector: &str,
    files: &[String],
) -> Result<Value, McpError> {
    if files.is_empty() {
        return Err(McpError::InvalidArgs(
            "browser_upload_file requires a non-empty 'files' array".into(),
        ));
    }

    let mut resolved = Vec::with_capacity(files.len());
    for raw in files {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(McpError::InvalidArgs("file path cannot be empty".into()));
        }
        let path = Path::new(trimmed);
        if !path.is_file() {
            return Err(McpError::InvalidArgs(format!(
                "file does not exist or is not a regular file: {trimmed}"
            )));
        }
        let canonical = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        resolved.push(canonical.to_string_lossy().to_string());
    }

    let _ = conn.send("DOM.enable", json!({})).await;
    let _ = conn
        .send("DOM.getDocument", json!({ "depth": 0, "pierce": true }))
        .await;

    let sel_json = serde_json::to_string(selector)?;
    let find_expr = format!(
        r#"(() => {{
{DEEP_DOM_HELPER_JS}
  const hit = __deepQuery({sel_json});
  if (!hit) return null;
  const el = hit.el;
  if (el.tagName !== 'INPUT' || (el.type || '').toLowerCase() !== 'file') {{
    throw new Error('matched element is not <input type="file">');
  }}
  return el;
}})()"#
    );

    let eval_res = conn
        .send(
            "Runtime.evaluate",
            json!({
                "expression": find_expr,
                "returnByValue": false
            }),
        )
        .await?;

    if let Some(exc) = eval_res.get("exceptionDetails") {
        let detail = exc
            .pointer("/exception/description")
            .and_then(Value::as_str)
            .or_else(|| exc.get("text").and_then(Value::as_str))
            .unwrap_or("failed to locate file input");
        return Err(McpError::Cdp(detail.to_string()));
    }

    let object_id = eval_res
        .pointer("/result/objectId")
        .and_then(Value::as_str)
        .ok_or_else(|| McpError::Cdp(format!("file input element not found: {selector}")))?;

    let mut params = json!({ "files": resolved });
    if let Ok(req_node) = conn
        .send("DOM.requestNode", json!({ "objectId": object_id }))
        .await
        && let Some(node_id) = req_node.get("nodeId").and_then(Value::as_i64)
        && node_id > 0
    {
        params["nodeId"] = json!(node_id);
    } else if let Ok(desc) = conn
        .send("DOM.describeNode", json!({ "objectId": object_id }))
        .await
        && let Some(backend_id) = desc.pointer("/node/backendNodeId").and_then(Value::as_i64)
    {
        params["backendNodeId"] = json!(backend_id);
    } else {
        params["objectId"] = json!(object_id);
    }

    conn.send("DOM.setFileInputFiles", params).await?;

    let verify = conn
        .send(
            "Runtime.callFunctionOn",
            json!({
                "objectId": object_id,
                "functionDeclaration": "function() { return Array.from(this.files || []).map(f => ({ name: f.name, size: f.size, type: f.type })); }",
                "returnByValue": true
            }),
        )
        .await
        .ok()
        .and_then(|v| v.pointer("/result/value").cloned())
        .unwrap_or_else(|| json!([]));

    let _ = conn
        .send("Runtime.releaseObject", json!({ "objectId": object_id }))
        .await;

    Ok(json!({
        "uploaded": true,
        "selector": selector,
        "file_count": resolved.len(),
        "files": verify
    }))
}
