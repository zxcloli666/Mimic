pub mod browser;
pub mod browser_extra;
pub mod browser_tabs;
pub mod profile_fp;
pub mod profiles;
pub mod proxies;
pub mod schema_browser;
pub mod schema_profiles;
pub mod schema_vault;
pub mod vault;

use crate::error::McpError;
use crate::protocol::{ToolCallResult, ToolDefinition};
use crate::server::McpContext;
use serde_json::{Map, Value};

pub fn all_tool_definitions() -> Vec<ToolDefinition> {
    let mut tools = schema_profiles::profile_tool_definitions();
    tools.extend(schema_browser::browser_tool_definitions());
    tools.extend(schema_vault::vault_tool_definitions());
    tools
}

pub async fn dispatch_tool(
    ctx: &McpContext,
    name: &str,
    arguments: Value,
) -> Result<ToolCallResult, McpError> {
    let args = match arguments {
        Value::Object(map) => map,
        Value::Null => Map::new(),
        _ => {
            return Err(McpError::InvalidArgs(
                "tool arguments must be a JSON object".into(),
            ));
        }
    };

    match name {
        "runtime_status" => proxies::runtime_status(ctx),
        "list_profiles" => profiles::list_profiles(ctx, &args),
        "get_profile" => profiles::get_profile(ctx, &args),
        "create_profile" => profiles::create_profile(ctx, &args),
        "update_profile" => profiles::update_profile(ctx, &args),
        "delete_profile" => profiles::delete_profile(ctx, &args).await,
        "launch_profile" => profiles::launch_profile(ctx, &args).await,
        "stop_profile" => profiles::stop_profile(ctx, &args).await,
        "list_proxies" => proxies::list_proxies(ctx),
        "save_proxy" => proxies::save_proxy(ctx, &args),
        "check_proxy" => proxies::check_proxy_tool(ctx, &args).await,
        "browser_tabs" => browser_tabs::tabs(ctx, &args).await,
        "browser_new_tab" => browser_tabs::new_tab(ctx, &args).await,
        "browser_switch_tab" => browser_tabs::switch_tab(ctx, &args).await,
        "browser_close_tab" => browser_tabs::close_tab(ctx, &args).await,
        "browser_navigate" => browser::navigate(ctx, &args).await,
        "browser_history" => browser::history(ctx, &args).await,
        "browser_snapshot" => browser::snapshot(ctx, &args).await,
        "browser_click" => browser::click(ctx, &args).await,
        "browser_hover" => browser::hover(ctx, &args).await,
        "browser_type" => browser::type_text(ctx, &args).await,
        "browser_select" => browser::select(ctx, &args).await,
        "browser_press_key" => browser::press_key(ctx, &args).await,
        "browser_scroll" => browser::scroll(ctx, &args).await,
        "browser_wait_for" => browser::wait_for(ctx, &args).await,
        "browser_eval" => browser::eval(ctx, &args).await,
        "browser_screenshot" => browser::screenshot(ctx, &args).await,
        "browser_cookies_get" => browser::cookies_get(ctx, &args).await,
        "browser_cookies_set" => browser::cookies_set(ctx, &args).await,
        "browser_upload_file" => browser_extra::upload_file(ctx, &args).await,
        "browser_handle_dialog" => browser_extra::handle_dialog(ctx, &args).await,
        "vault_status" => vault::vault_status(ctx),
        "vault_unlock" => vault::vault_unlock(ctx, &args),
        "vault_lock" => vault::vault_lock(ctx),
        "vault_list_entries" => vault::vault_list_entries(ctx, &args),
        "vault_save_entry" => vault::vault_save_entry(ctx, &args),
        "vault_generate_password" => vault::vault_generate_password(&args),
        other => Err(McpError::UnknownTool(other.to_string())),
    }
}

pub(crate) fn req_str<'a>(args: &'a Map<String, Value>, key: &str) -> Result<&'a str, McpError> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| McpError::InvalidArgs(format!("missing required string '{key}'")))
}

pub(crate) fn opt_str<'a>(args: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

pub(crate) fn opt_bool(args: &Map<String, Value>, key: &str, default: bool) -> bool {
    args.get(key).and_then(Value::as_bool).unwrap_or(default)
}

pub(crate) fn opt_u64(args: &Map<String, Value>, key: &str) -> Option<u64> {
    args.get(key).and_then(Value::as_u64)
}

pub(crate) fn opt_f64(args: &Map<String, Value>, key: &str) -> Option<f64> {
    args.get(key).and_then(Value::as_f64)
}
