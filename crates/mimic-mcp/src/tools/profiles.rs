use crate::error::McpError;
use crate::protocol::ToolCallResult;
use crate::server::McpContext;
use crate::tools::proxies::{parse_default_protocol, parse_proxy_value};
use crate::tools::{opt_bool, opt_str, opt_u64, req_str};
use chrono::Utc;
use mimic_core::{
    FingerprintSpec, Profile, ProfileFilter, ProfileId, ProfilePaths, ProxyConfig, TargetBrowser,
    TargetOs, format_proxy_label, normalize_profile, validate_profile,
};
use mimic_launcher::LaunchOptions;
use serde_json::{Map, Value, json};
use std::collections::HashSet;

pub fn list_profiles(
    ctx: &McpContext,
    args: &Map<String, Value>,
) -> Result<ToolCallResult, McpError> {
    let browser = opt_str(args, "browser").map(parse_browser).transpose()?;
    let os = opt_str(args, "os").map(parse_os).transpose()?;
    let running_only = opt_bool(args, "running_only", false);
    let limit = opt_u64(args, "limit").map(|v| v as usize);
    let offset = opt_u64(args, "offset").unwrap_or(0) as usize;

    let filter = ProfileFilter {
        query: opt_str(args, "query").unwrap_or("").to_string(),
        folder: opt_str(args, "folder").map(str::to_string),
        tag: opt_str(args, "tag").map(str::to_string),
        browser,
        os,
        limit,
        offset,
        ..ProfileFilter::default()
    };

    let running_ids = ctx.launch_manager.running_profiles();
    let running_set: HashSet<String> = running_ids.iter().map(|id| id.as_str().to_string()).collect();
    let total_all = ctx.store.total_profiles_count()?;
    let folders = ctx.store.list_folders()?;
    let tags = ctx.store.list_tags()?;

    let (profiles, total_matched) = if running_only {
        let mut full = filter.clone();
        full.limit = None;
        full.offset = 0;
        let matched: Vec<Profile> = ctx
            .store
            .list_profiles(&full)?
            .into_iter()
            .filter(|p| running_set.contains(p.id.as_str()))
            .collect();
        let total = matched.len();
        let sliced = matched
            .into_iter()
            .skip(offset)
            .take(limit.unwrap_or(usize::MAX))
            .collect();
        (sliced, total)
    } else {
        (
            ctx.store.list_profiles(&filter)?,
            ctx.store.count_profiles(&filter)?,
        )
    };

    let items: Vec<Value> = profiles
        .iter()
        .map(|p| {
            let session = ctx.launch_manager.session_info(&p.id);
            json!({
                "id": p.id,
                "name": p.name,
                "folder": p.folder,
                "tags": p.tags,
                "notes": p.notes,
                "browser": p.fingerprint.target_browser,
                "os": p.fingerprint.target_os,
                "proxy_label": format_proxy_label(&p.proxy),
                "proxy_protocol": p.proxy.protocol,
                "running": session.is_some(),
                "pid": session.as_ref().map(|s| s.pid),
                "cdp_port": session.as_ref().and_then(|s| s.cdp_port),
                "proxy_port": session.as_ref().map(|s| s.proxy_port),
                "created_at": p.created_at,
                "updated_at": p.updated_at,
                "last_launched_at": p.last_launched_at
            })
        })
        .collect();

    Ok(ToolCallResult::json_ok(&json!({
        "profiles": items,
        "total_matched": total_matched,
        "total_all": total_all,
        "running_ids": running_ids,
        "folders": folders,
        "tags": tags
    })))
}

pub fn get_profile(
    ctx: &McpContext,
    args: &Map<String, Value>,
) -> Result<ToolCallResult, McpError> {
    let id = ProfileId::from(req_str(args, "profile_id")?);
    let profile = ctx
        .store
        .get_profile(&id)?
        .ok_or_else(|| McpError::ProfileNotFound(id.to_string()))?;
    let session = ctx.launch_manager.session_info(&id);
    Ok(ToolCallResult::json_ok(&json!({
        "profile": profile,
        "running": session.is_some(),
        "cdp_port": session.as_ref().and_then(|s| s.cdp_port),
        "session": session
    })))
}

pub fn create_profile(
    ctx: &McpContext,
    args: &Map<String, Value>,
) -> Result<ToolCallResult, McpError> {
    let name = req_str(args, "name")?;
    let browser = opt_str(args, "browser")
        .map(parse_browser)
        .transpose()?
        .unwrap_or(TargetBrowser::Chrome);
    let os = opt_str(args, "os")
        .map(parse_os)
        .transpose()?
        .unwrap_or_else(default_target_os);

    let mut profile = Profile::new(name, browser, os);
    profile.folder = opt_str(args, "folder").map(str::to_string);
    if let Some(notes) = args.get("notes").and_then(Value::as_str) {
        profile.notes = notes.to_string();
    }
    if let Some(tags) = parse_tags(args.get("tags"))? {
        profile.tags = tags;
    }
    if let Some(proxy_val) = args.get("proxy")
        && !proxy_val.is_null()
    {
        let default_proto = parse_default_protocol(args, "default_proxy_protocol")?;
        profile.proxy = parse_proxy_value(proxy_val, default_proto)?;
    }

    normalize_profile(&mut profile);
    validate_profile(&profile)?;
    ctx.store.create_profile(&profile)?;
    let stored = ctx.store.get_profile(&profile.id)?.unwrap_or(profile);
    Ok(ToolCallResult::json_ok(&serde_json::to_value(stored)?))
}

pub fn update_profile(
    ctx: &McpContext,
    args: &Map<String, Value>,
) -> Result<ToolCallResult, McpError> {
    let id = ProfileId::from(req_str(args, "profile_id")?);
    let mut profile = ctx
        .store
        .get_profile(&id)?
        .ok_or_else(|| McpError::ProfileNotFound(id.to_string()))?;

    if let Some(name) = opt_str(args, "name") {
        profile.name = name.to_string();
    }
    let new_browser = opt_str(args, "browser").map(parse_browser).transpose()?;
    let new_os = opt_str(args, "os").map(parse_os).transpose()?;
    if new_browser.is_some() || new_os.is_some() {
        let browser = new_browser.unwrap_or(profile.fingerprint.target_browser);
        let os = new_os.unwrap_or(profile.fingerprint.target_os);
        profile.fingerprint = FingerprintSpec::preset(browser, os, profile.fingerprint.noise_seed);
    }
    if let Some(folder_val) = args.get("folder") {
        profile.folder = match folder_val {
            Value::Null => None,
            Value::String(s) if s.trim().is_empty() => None,
            Value::String(s) => Some(s.trim().to_string()),
            _ => return Err(McpError::InvalidArgs("'folder' must be a string or null".into())),
        };
    }
    if let Some(tags) = parse_tags(args.get("tags"))? {
        profile.tags = tags;
    }
    if let Some(notes) = args.get("notes").and_then(Value::as_str) {
        profile.notes = notes.to_string();
    }
    if let Some(proxy_val) = args.get("proxy") {
        profile.proxy = if proxy_val.is_null() {
            ProxyConfig::direct()
        } else {
            let default_proto = parse_default_protocol(args, "default_proxy_protocol")?;
            parse_proxy_value(proxy_val, default_proto)?
        };
    }

    profile.updated_at = Utc::now().timestamp();
    normalize_profile(&mut profile);
    validate_profile(&profile)?;
    ctx.store.update_profile(&profile)?;
    let stored = ctx.store.get_profile(&id)?.unwrap_or(profile);
    Ok(ToolCallResult::json_ok(&serde_json::to_value(stored)?))
}

pub async fn delete_profile(
    ctx: &McpContext,
    args: &Map<String, Value>,
) -> Result<ToolCallResult, McpError> {
    let id = ProfileId::from(req_str(args, "profile_id")?);
    ctx.cdp.clear_profile(id.as_str()).await;
    let _ = ctx.launch_manager.stop_profile(&id).await?;
    let paths = ProfilePaths::for_profile(&ctx.data_root, &id)?;
    let deleted = ctx.store.delete_profile_with_data(&id, &paths)?;
    if !deleted {
        paths.remove_all()?;
    }
    Ok(ToolCallResult::json_ok(&json!({ "deleted": deleted, "profile_id": id })))
}

pub async fn launch_profile(
    ctx: &McpContext,
    args: &Map<String, Value>,
) -> Result<ToolCallResult, McpError> {
    let id = ProfileId::from(req_str(args, "profile_id")?);
    let start_url = opt_str(args, "start_url");
    let profile = ctx
        .store
        .get_profile(&id)?
        .ok_or_else(|| McpError::ProfileNotFound(id.to_string()))?;
    let paths = ProfilePaths::for_profile(&ctx.data_root, &id)?;
    ctx.cdp.clear_profile(id.as_str()).await;

    let session = ctx
        .launch_manager
        .launch_profile_with_options(&profile, &paths, start_url, LaunchOptions { enable_cdp: true })
        .await?;
    ctx.store.mark_launched(&id, session.started_at)?;

    Ok(ToolCallResult::json_ok(&serde_json::to_value(session)?))
}

pub async fn stop_profile(
    ctx: &McpContext,
    args: &Map<String, Value>,
) -> Result<ToolCallResult, McpError> {
    let id = ProfileId::from(req_str(args, "profile_id")?);
    ctx.cdp.clear_profile(id.as_str()).await;
    let stopped = ctx.launch_manager.stop_profile(&id).await?;
    Ok(ToolCallResult::json_ok(&json!({ "stopped": stopped, "profile_id": id })))
}

fn parse_browser(raw: &str) -> Result<TargetBrowser, McpError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "chrome" => Ok(TargetBrowser::Chrome),
        "safari" => Ok(TargetBrowser::Safari),
        "edge" => Ok(TargetBrowser::Edge),
        "firefox" => Ok(TargetBrowser::Firefox),
        other => Err(McpError::InvalidArgs(format!("unsupported browser: {other}"))),
    }
}

fn parse_os(raw: &str) -> Result<TargetOs, McpError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "macos" | "mac" | "darwin" => Ok(TargetOs::MacOs),
        "windows" | "win" => Ok(TargetOs::Windows),
        "linux" => Ok(TargetOs::Linux),
        other => Err(McpError::InvalidArgs(format!("unsupported os: {other}"))),
    }
}

fn parse_tags(val: Option<&Value>) -> Result<Option<Vec<String>>, McpError> {
    let Some(v) = val else {
        return Ok(None);
    };
    let arr = v
        .as_array()
        .ok_or_else(|| McpError::InvalidArgs("'tags' must be an array of strings".into()))?;
    arr.iter()
        .map(|item| {
            item.as_str()
                .map(str::to_string)
                .ok_or_else(|| McpError::InvalidArgs("each tag must be a string".into()))
        })
        .collect::<Result<Vec<_>, _>>()
        .map(Some)
}

fn default_target_os() -> TargetOs {
    if cfg!(target_os = "macos") {
        TargetOs::MacOs
    } else if cfg!(target_os = "windows") {
        TargetOs::Windows
    } else {
        TargetOs::Linux
    }
}
