use crate::error::McpError;
use crate::protocol::ToolCallResult;
use crate::server::McpContext;
use crate::tools::{opt_str, req_str};
use mimic_core::ProfileId;
use serde_json::{Map, Value, json};

pub(crate) fn resolve_cdp_port(ctx: &McpContext, profile_id: &str) -> Result<u16, McpError> {
    let id = ProfileId::from(profile_id);
    let session = ctx
        .launch_manager
        .session_info(&id)
        .ok_or_else(|| McpError::ProfileNotRunning(profile_id.to_string()))?;
    session
        .cdp_port
        .ok_or_else(|| McpError::CdpNotEnabled(profile_id.to_string()))
}

pub async fn tabs(ctx: &McpContext, args: &Map<String, Value>) -> Result<ToolCallResult, McpError> {
    let profile_id = req_str(args, "profile_id")?;
    let port = resolve_cdp_port(ctx, profile_id)?;
    let pages = ctx.cdp.list_page_targets(port).await?;
    let active_id = ctx
        .cdp
        .active_target_id(profile_id)
        .await
        .or_else(|| pages.first().map(|p| p.id.clone()));

    let items: Vec<Value> = pages
        .into_iter()
        .map(|p| {
            let active = active_id.as_deref() == Some(p.id.as_str());
            json!({
                "target_id": p.id,
                "title": p.title,
                "url": p.url,
                "active": active
            })
        })
        .collect();
    Ok(ToolCallResult::json_ok(&json!({ "tabs": items })))
}

pub async fn new_tab(
    ctx: &McpContext,
    args: &Map<String, Value>,
) -> Result<ToolCallResult, McpError> {
    let profile_id = req_str(args, "profile_id")?;
    let port = resolve_cdp_port(ctx, profile_id)?;
    let url = opt_str(args, "url");
    let target = ctx.cdp.new_tab(profile_id, port, url).await?;
    Ok(ToolCallResult::json_ok(&json!({
        "target_id": target.id,
        "title": target.title,
        "url": target.url
    })))
}

pub async fn switch_tab(
    ctx: &McpContext,
    args: &Map<String, Value>,
) -> Result<ToolCallResult, McpError> {
    let profile_id = req_str(args, "profile_id")?;
    let target_id = req_str(args, "target_id")?;
    let port = resolve_cdp_port(ctx, profile_id)?;
    let target = ctx.cdp.switch_tab(profile_id, port, target_id).await?;
    Ok(ToolCallResult::json_ok(&json!({
        "target_id": target.id,
        "title": target.title,
        "url": target.url
    })))
}

pub async fn close_tab(
    ctx: &McpContext,
    args: &Map<String, Value>,
) -> Result<ToolCallResult, McpError> {
    let profile_id = req_str(args, "profile_id")?;
    let port = resolve_cdp_port(ctx, profile_id)?;
    let closed_id = ctx
        .cdp
        .close_tab(profile_id, port, opt_str(args, "target_id"))
        .await?;
    Ok(ToolCallResult::json_ok(&json!({
        "closed": true,
        "target_id": closed_id
    })))
}
