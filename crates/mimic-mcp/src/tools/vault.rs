use crate::error::McpError;
use crate::protocol::ToolCallResult;
use crate::server::McpContext;
use crate::tools::{opt_bool, opt_str, opt_u64};
use chrono::Utc;
use mimic_vault::{VaultEntry, generate_password};
use serde_json::{Map, Value, json};

pub fn vault_status(ctx: &McpContext) -> Result<ToolCallResult, McpError> {
    let status = ctx.vault.status();
    Ok(ToolCallResult::json_ok(&serde_json::to_value(status)?))
}

pub fn vault_unlock(
    ctx: &McpContext,
    args: &Map<String, Value>,
) -> Result<ToolCallResult, McpError> {
    let password = args
        .get("master_password")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| McpError::InvalidArgs("missing required string 'master_password'".into()))?;
    let create_if_missing = opt_bool(args, "create_if_missing", false);

    let status = if !ctx.vault.status().exists && create_if_missing {
        ctx.vault.create_vault(password)?
    } else {
        ctx.vault.unlock(password)?
    };
    Ok(ToolCallResult::json_ok(&serde_json::to_value(status)?))
}

pub fn vault_lock(ctx: &McpContext) -> Result<ToolCallResult, McpError> {
    ctx.vault.lock();
    let status = ctx.vault.status();
    Ok(ToolCallResult::json_ok(&serde_json::to_value(status)?))
}

pub fn vault_list_entries(
    ctx: &McpContext,
    args: &Map<String, Value>,
) -> Result<ToolCallResult, McpError> {
    let query = opt_str(args, "query");
    let profile_id = args.get("profile_id").and_then(Value::as_str);
    let entries = ctx.vault.list_entries(query, profile_id)?;
    Ok(ToolCallResult::json_ok(&json!({
        "count": entries.len(),
        "entries": entries
    })))
}

pub fn vault_save_entry(
    ctx: &McpContext,
    args: &Map<String, Value>,
) -> Result<ToolCallResult, McpError> {
    let id = opt_str(args, "id").unwrap_or("").to_string();
    let title = opt_str(args, "title").unwrap_or("").to_string();
    let url = opt_str(args, "url").unwrap_or("").to_string();
    let username = args
        .get("username")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let password = args
        .get("password")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let notes = args
        .get("notes")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let profile_id = opt_str(args, "profile_id").map(str::to_string);

    if title.is_empty() && url.is_empty() {
        return Err(McpError::InvalidArgs(
            "vault_save_entry requires 'title' or 'url'".into(),
        ));
    }

    let entry = VaultEntry {
        id,
        title: if title.is_empty() { url.clone() } else { title },
        url,
        username,
        password,
        notes,
        profile_id,
        updated_at: Utc::now(),
    };
    let saved = ctx.vault.save_entry(entry)?;
    Ok(ToolCallResult::json_ok(&serde_json::to_value(saved)?))
}

pub fn vault_generate_password(args: &Map<String, Value>) -> Result<ToolCallResult, McpError> {
    let length = opt_u64(args, "length").unwrap_or(20).clamp(8, 128) as usize;
    let include_symbols = opt_bool(args, "include_symbols", true);
    let password = generate_password(length, include_symbols);
    Ok(ToolCallResult::json_ok(&json!({
        "password": password,
        "length": length,
        "include_symbols": include_symbols
    })))
}
