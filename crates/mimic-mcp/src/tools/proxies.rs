use crate::error::McpError;
use crate::protocol::ToolCallResult;
use crate::server::McpContext;
use crate::tools::opt_str;
use chrono::Utc;
use mimic_core::{
    ProxyConfig, ProxyPreset, ProxyProtocol, format_proxy_label, parse_proxy_str,
    validate_proxy_config,
};
use mimic_launcher::RuntimeStatus;
use mimic_proxy::check_proxy;
use serde_json::{Map, Value, json};
use uuid::Uuid;

pub fn runtime_status(ctx: &McpContext) -> Result<ToolCallResult, McpError> {
    let runtime = ctx.launch_manager.runtime();
    let status = runtime.status();
    let runtime_dir = runtime.managed_runtime_dir();
    let payload = match status {
        RuntimeStatus::Ready {
            version,
            binary_path,
        } => json!({
            "status": "ready",
            "ready": true,
            "version": version,
            "binary_path": binary_path,
            "runtime_dir": runtime_dir
        }),
        RuntimeStatus::NotInstalled => json!({
            "status": "not_installed",
            "ready": false,
            "runtime_dir": runtime_dir
        }),
        RuntimeStatus::Downloading {
            downloaded_bytes,
            total_bytes,
            percent,
        } => json!({
            "status": "downloading",
            "ready": false,
            "downloaded_bytes": downloaded_bytes,
            "total_bytes": total_bytes,
            "percent": percent,
            "runtime_dir": runtime_dir
        }),
        RuntimeStatus::Extracting => json!({
            "status": "extracting",
            "ready": false,
            "runtime_dir": runtime_dir
        }),
        RuntimeStatus::Error(err) => json!({
            "status": "error",
            "ready": false,
            "error": err,
            "runtime_dir": runtime_dir
        }),
    };
    Ok(ToolCallResult::json_ok(&payload))
}

pub fn list_proxies(ctx: &McpContext) -> Result<ToolCallResult, McpError> {
    let proxies = ctx.store.list_proxy_presets()?;
    Ok(ToolCallResult::json_ok(&json!({ "proxies": proxies })))
}

pub fn save_proxy(ctx: &McpContext, args: &Map<String, Value>) -> Result<ToolCallResult, McpError> {
    let proxy_val = args
        .get("proxy")
        .ok_or_else(|| McpError::InvalidArgs("missing required 'proxy'".into()))?;
    let default_proto = parse_default_protocol(args, "default_protocol")?;
    let config = parse_proxy_value(proxy_val, default_proto)?;
    validate_proxy_config(&config)?;

    let id = opt_str(args, "id")
        .map(str::to_string)
        .unwrap_or_else(|| Uuid::new_v4().to_string());
    let name = opt_str(args, "name")
        .map(str::to_string)
        .unwrap_or_else(|| format_proxy_label(&config));
    let preset = ProxyPreset {
        id,
        name,
        config,
        created_at: Utc::now().timestamp(),
    };
    ctx.store.save_proxy_preset(&preset)?;
    Ok(ToolCallResult::json_ok(&serde_json::to_value(preset)?))
}

pub async fn check_proxy_tool(
    ctx: &McpContext,
    args: &Map<String, Value>,
) -> Result<ToolCallResult, McpError> {
    let config = if let Some(proxy_id) = opt_str(args, "proxy_id") {
        ctx.store
            .list_proxy_presets()?
            .into_iter()
            .find(|p| p.id == proxy_id)
            .map(|p| p.config)
            .ok_or_else(|| McpError::InvalidArgs(format!("proxy preset not found: {proxy_id}")))?
    } else if let Some(proxy_val) = args.get("proxy") {
        let default_proto = parse_default_protocol(args, "default_protocol")?;
        parse_proxy_value(proxy_val, default_proto)?
    } else {
        return Err(McpError::InvalidArgs(
            "check_proxy requires 'proxy' or 'proxy_id'".into(),
        ));
    };

    let res = check_proxy(&config, None).await;
    Ok(ToolCallResult::json_ok(&json!({
        "ok": res.ok,
        "external_ip": res.external_ip,
        "latency_ms": res.latency_ms,
        "message": res.message
    })))
}

pub(crate) fn parse_default_protocol(
    args: &Map<String, Value>,
    key: &str,
) -> Result<ProxyProtocol, McpError> {
    match opt_str(args, key).map(|s| s.to_ascii_lowercase()).as_deref() {
        None | Some("http") => Ok(ProxyProtocol::Http),
        Some("https") => Ok(ProxyProtocol::Https),
        Some("socks5") | Some("socks") => Ok(ProxyProtocol::Socks5),
        Some("direct") => Ok(ProxyProtocol::Direct),
        Some(other) => Err(McpError::InvalidArgs(format!(
            "unsupported proxy protocol: {other}"
        ))),
    }
}

pub(crate) fn parse_proxy_value(
    val: &Value,
    default_proto: ProxyProtocol,
) -> Result<ProxyConfig, McpError> {
    match val {
        Value::String(raw) => parse_proxy_str(raw, default_proto).map_err(McpError::InvalidArgs),
        Value::Object(_) => serde_json::from_value::<ProxyConfig>(val.clone())
            .map_err(|e| McpError::InvalidArgs(format!("invalid proxy object: {e}"))),
        _ => Err(McpError::InvalidArgs(
            "proxy must be a string or ProxyConfig object".into(),
        )),
    }
}
