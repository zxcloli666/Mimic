use crate::cdp::actions;
use crate::cdp::input::{self, ClickParams};
use crate::error::McpError;
use crate::protocol::ToolCallResult;
use crate::server::McpContext;
use crate::tools::browser_tabs::resolve_cdp_port;
use crate::tools::{opt_bool, opt_f64, opt_str, opt_u64, req_str};
use serde_json::{Map, Value, json};

pub async fn navigate(
    ctx: &McpContext,
    args: &Map<String, Value>,
) -> Result<ToolCallResult, McpError> {
    let profile_id = req_str(args, "profile_id")?;
    let url = req_str(args, "url")?;
    let port = resolve_cdp_port(ctx, profile_id)?;
    let (_, mut conn) = ctx.cdp.connect_active(profile_id, port).await?;
    let res = actions::navigate(&mut conn, url, opt_u64(args, "timeout_ms")).await;
    conn.close().await;
    Ok(ToolCallResult::json_ok(&res?))
}

pub async fn history(
    ctx: &McpContext,
    args: &Map<String, Value>,
) -> Result<ToolCallResult, McpError> {
    let profile_id = req_str(args, "profile_id")?;
    let action = req_str(args, "action")?;
    let port = resolve_cdp_port(ctx, profile_id)?;
    let (_, mut conn) = ctx.cdp.connect_active(profile_id, port).await?;
    let res = actions::history(&mut conn, action, opt_u64(args, "timeout_ms")).await;
    conn.close().await;
    Ok(ToolCallResult::json_ok(&res?))
}

pub async fn snapshot(
    ctx: &McpContext,
    args: &Map<String, Value>,
) -> Result<ToolCallResult, McpError> {
    let profile_id = req_str(args, "profile_id")?;
    let port = resolve_cdp_port(ctx, profile_id)?;
    let max_chars = opt_u64(args, "max_chars").map(|v| v as usize);
    let max_elements = opt_u64(args, "max_elements").map(|v| v as usize);
    let (_, mut conn) = ctx.cdp.connect_active(profile_id, port).await?;
    let res = actions::snapshot(&mut conn, max_chars, max_elements).await;
    conn.close().await;
    Ok(ToolCallResult::json_ok(&res?))
}

pub async fn click(
    ctx: &McpContext,
    args: &Map<String, Value>,
) -> Result<ToolCallResult, McpError> {
    let profile_id = req_str(args, "profile_id")?;
    let port = resolve_cdp_port(ctx, profile_id)?;
    let params = ClickParams {
        selector: opt_str(args, "selector"),
        text: opt_str(args, "text"),
        x: opt_f64(args, "x"),
        y: opt_f64(args, "y"),
        button: opt_str(args, "button").unwrap_or("left"),
        click_count: opt_u64(args, "click_count").unwrap_or(1) as u32,
    };
    let (_, mut conn) = ctx.cdp.connect_active(profile_id, port).await?;
    let res = input::click(&mut conn, params).await;
    conn.close().await;
    Ok(ToolCallResult::json_ok(&res?))
}

pub async fn hover(
    ctx: &McpContext,
    args: &Map<String, Value>,
) -> Result<ToolCallResult, McpError> {
    let profile_id = req_str(args, "profile_id")?;
    let port = resolve_cdp_port(ctx, profile_id)?;
    let (_, mut conn) = ctx.cdp.connect_active(profile_id, port).await?;
    let res = input::hover(
        &mut conn,
        opt_str(args, "selector"),
        opt_str(args, "text"),
        opt_f64(args, "x"),
        opt_f64(args, "y"),
    )
    .await;
    conn.close().await;
    Ok(ToolCallResult::json_ok(&res?))
}

pub async fn type_text(
    ctx: &McpContext,
    args: &Map<String, Value>,
) -> Result<ToolCallResult, McpError> {
    let profile_id = req_str(args, "profile_id")?;
    let selector = req_str(args, "selector")?;
    let text = args
        .get("text")
        .and_then(Value::as_str)
        .ok_or_else(|| McpError::InvalidArgs("missing required string 'text'".into()))?;
    let clear = opt_bool(args, "clear", false);
    let submit = opt_bool(args, "submit", false);
    let port = resolve_cdp_port(ctx, profile_id)?;
    let (_, mut conn) = ctx.cdp.connect_active(profile_id, port).await?;
    let res = input::type_text(&mut conn, selector, text, clear, submit).await;
    conn.close().await;
    Ok(ToolCallResult::json_ok(&res?))
}

pub async fn select(
    ctx: &McpContext,
    args: &Map<String, Value>,
) -> Result<ToolCallResult, McpError> {
    let profile_id = req_str(args, "profile_id")?;
    let selector = req_str(args, "selector")?;
    let port = resolve_cdp_port(ctx, profile_id)?;
    let (_, mut conn) = ctx.cdp.connect_active(profile_id, port).await?;
    let res = input::select_option(
        &mut conn,
        selector,
        opt_str(args, "value"),
        opt_str(args, "label"),
    )
    .await;
    conn.close().await;
    Ok(ToolCallResult::json_ok(&res?))
}

pub async fn press_key(
    ctx: &McpContext,
    args: &Map<String, Value>,
) -> Result<ToolCallResult, McpError> {
    let profile_id = req_str(args, "profile_id")?;
    let key = req_str(args, "key")?;
    let modifiers: Vec<String> = match args.get("modifiers") {
        Some(Value::Array(arr)) => arr
            .iter()
            .map(|v| {
                v.as_str()
                    .map(str::to_string)
                    .ok_or_else(|| McpError::InvalidArgs("'modifiers' must be an array of strings".into()))
            })
            .collect::<Result<Vec<_>, _>>()?,
        Some(Value::Null) | None => Vec::new(),
        Some(_) => return Err(McpError::InvalidArgs("'modifiers' must be an array of strings".into())),
    };
    let port = resolve_cdp_port(ctx, profile_id)?;
    let (_, mut conn) = ctx.cdp.connect_active(profile_id, port).await?;
    let res = input::press_key(&mut conn, key, &modifiers).await;
    conn.close().await;
    Ok(ToolCallResult::json_ok(&res?))
}

pub async fn scroll(
    ctx: &McpContext,
    args: &Map<String, Value>,
) -> Result<ToolCallResult, McpError> {
    let profile_id = req_str(args, "profile_id")?;
    let port = resolve_cdp_port(ctx, profile_id)?;
    let (_, mut conn) = ctx.cdp.connect_active(profile_id, port).await?;
    let res = actions::scroll(
        &mut conn,
        opt_str(args, "selector"),
        opt_f64(args, "delta_x").unwrap_or(0.0),
        opt_f64(args, "delta_y").unwrap_or(600.0),
        opt_bool(args, "to_top", false),
        opt_bool(args, "to_bottom", false),
    )
    .await;
    conn.close().await;
    Ok(ToolCallResult::json_ok(&res?))
}

pub async fn wait_for(
    ctx: &McpContext,
    args: &Map<String, Value>,
) -> Result<ToolCallResult, McpError> {
    let profile_id = req_str(args, "profile_id")?;
    let port = resolve_cdp_port(ctx, profile_id)?;
    let (_, mut conn) = ctx.cdp.connect_active(profile_id, port).await?;
    let res = actions::wait_for(
        &mut conn,
        opt_str(args, "selector"),
        opt_str(args, "text"),
        opt_bool(args, "visible", false),
        opt_u64(args, "timeout_ms"),
    )
    .await;
    conn.close().await;
    Ok(ToolCallResult::json_ok(&res?))
}

pub async fn eval(ctx: &McpContext, args: &Map<String, Value>) -> Result<ToolCallResult, McpError> {
    let profile_id = req_str(args, "profile_id")?;
    let expression = opt_str(args, "expression")
        .or_else(|| opt_str(args, "script"))
        .ok_or_else(|| McpError::InvalidArgs("missing required string 'expression'".into()))?;
    let port = resolve_cdp_port(ctx, profile_id)?;
    let (_, mut conn) = ctx.cdp.connect_active(profile_id, port).await?;
    let res = actions::eval_js(&mut conn, expression).await;
    conn.close().await;
    Ok(ToolCallResult::json_ok(&json!({ "value": res? })))
}

pub async fn screenshot(
    ctx: &McpContext,
    args: &Map<String, Value>,
) -> Result<ToolCallResult, McpError> {
    let profile_id = req_str(args, "profile_id")?;
    let full_page = opt_bool(args, "full_page", false);
    let selector = opt_str(args, "selector");
    let port = resolve_cdp_port(ctx, profile_id)?;
    let (_, mut conn) = ctx.cdp.connect_active(profile_id, port).await?;
    let res = actions::screenshot(&mut conn, full_page, selector).await;
    conn.close().await;
    let (base64_png, meta) = res?;
    Ok(ToolCallResult::image_ok(base64_png, "image/png", &meta))
}

pub async fn cookies_get(
    ctx: &McpContext,
    args: &Map<String, Value>,
) -> Result<ToolCallResult, McpError> {
    let profile_id = req_str(args, "profile_id")?;
    let port = resolve_cdp_port(ctx, profile_id)?;
    let urls = args.get("urls").and_then(Value::as_array).map(|arr| {
        arr.iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect()
    });
    let (_, mut conn) = ctx.cdp.connect_active(profile_id, port).await?;
    let res = actions::cookies_get(&mut conn, urls).await;
    conn.close().await;
    Ok(ToolCallResult::json_ok(&res?))
}

pub async fn cookies_set(
    ctx: &McpContext,
    args: &Map<String, Value>,
) -> Result<ToolCallResult, McpError> {
    let profile_id = req_str(args, "profile_id")?;
    let name = req_str(args, "name")?;
    let value = args
        .get("value")
        .and_then(Value::as_str)
        .ok_or_else(|| McpError::InvalidArgs("missing required string 'value'".into()))?;
    let port = resolve_cdp_port(ctx, profile_id)?;

    let mut cookie = json!({ "name": name, "value": value });
    if let Some(u) = opt_str(args, "url") {
        cookie["url"] = json!(u);
    }
    if let Some(d) = opt_str(args, "domain") {
        cookie["domain"] = json!(d);
    }
    if let Some(p) = opt_str(args, "path") {
        cookie["path"] = json!(p);
    }
    if let Some(s) = args.get("secure").and_then(Value::as_bool) {
        cookie["secure"] = json!(s);
    }
    if let Some(h) = args.get("http_only").and_then(Value::as_bool) {
        cookie["httpOnly"] = json!(h);
    }
    if let Some(ss) = opt_str(args, "same_site") {
        cookie["sameSite"] = json!(ss);
    }
    if let Some(exp) = opt_f64(args, "expires") {
        cookie["expires"] = json!(exp);
    }

    let (_, mut conn) = ctx.cdp.connect_active(profile_id, port).await?;
    let res = actions::cookies_set(&mut conn, cookie).await;
    conn.close().await;
    Ok(ToolCallResult::json_ok(&res?))
}
