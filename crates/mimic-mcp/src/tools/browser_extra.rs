use crate::cdp::upload;
use crate::error::McpError;
use crate::protocol::ToolCallResult;
use crate::server::McpContext;
use crate::tools::browser_tabs::resolve_cdp_port;
use crate::tools::{opt_str, req_str};
use serde_json::{Map, Value};

pub async fn upload_file(
    ctx: &McpContext,
    args: &Map<String, Value>,
) -> Result<ToolCallResult, McpError> {
    let profile_id = req_str(args, "profile_id")?;
    let selector = req_str(args, "selector")?;
    let files_arr = args
        .get("files")
        .and_then(Value::as_array)
        .ok_or_else(|| McpError::InvalidArgs("missing required array 'files'".into()))?;
    let files: Vec<String> = files_arr
        .iter()
        .map(|v| {
            v.as_str()
                .map(str::to_string)
                .ok_or_else(|| McpError::InvalidArgs("every item in 'files' must be a string".into()))
        })
        .collect::<Result<Vec<_>, _>>()?;

    let port = resolve_cdp_port(ctx, profile_id)?;
    let (_, mut conn) = ctx.cdp.connect_active(profile_id, port).await?;
    let res = upload::upload_files(&mut conn, selector, &files).await;
    conn.close().await;
    Ok(ToolCallResult::json_ok(&res?))
}

pub async fn handle_dialog(
    ctx: &McpContext,
    args: &Map<String, Value>,
) -> Result<ToolCallResult, McpError> {
    let profile_id = req_str(args, "profile_id")?;
    let accept = args
        .get("accept")
        .and_then(Value::as_bool)
        .ok_or_else(|| McpError::InvalidArgs("missing required boolean 'accept'".into()))?;
    let prompt_text = opt_str(args, "prompt_text");

    let port = resolve_cdp_port(ctx, profile_id)?;
    let res = ctx
        .cdp
        .handle_dialog(profile_id, port, accept, prompt_text)
        .await?;
    Ok(ToolCallResult::json_ok(&res))
}
