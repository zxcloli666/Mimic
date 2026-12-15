use crate::protocol::ToolDefinition;
use serde_json::{Value, json};

fn tool(name: &str, description: &str, input_schema: Value) -> ToolDefinition {
    ToolDefinition {
        name: name.to_string(),
        description: description.to_string(),
        input_schema,
    }
}

pub fn profile_tool_definitions() -> Vec<ToolDefinition> {
    vec![
        tool(
            "runtime_status",
            "Check whether the managed Mimic Browser runtime is installed and ready to launch profiles.",
            json!({ "type": "object", "properties": {}, "additionalProperties": false }),
        ),
        tool(
            "list_profiles",
            "List Mimic antidetect browser profiles with optional search, folder, tag, browser, OS, running state, and pagination filters.",
            json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Search text across profile name, notes, folder, and tags" },
                    "folder": { "type": "string" },
                    "tag": { "type": "string" },
                    "browser": { "type": "string", "enum": ["Chrome", "Safari", "Edge", "Firefox"] },
                    "os": { "type": "string", "enum": ["MacOs", "Windows", "Linux"] },
                    "running_only": { "type": "boolean" },
                    "limit": { "type": "integer", "minimum": 1 },
                    "offset": { "type": "integer", "minimum": 0 }
                }
            }),
        ),
        tool(
            "get_profile",
            "Get full profile configuration, fingerprint details, running state, and active CDP/proxy ports.",
            json!({
                "type": "object",
                "required": ["profile_id"],
                "properties": {
                    "profile_id": { "type": "string" }
                }
            }),
        ),
        tool(
            "create_profile",
            "Create a new isolated antidetect browser profile with a realistic fingerprint preset and optional proxy.",
            json!({
                "type": "object",
                "required": ["name"],
                "properties": {
                    "name": { "type": "string" },
                    "browser": { "type": "string", "enum": ["Chrome", "Safari", "Edge", "Firefox"] },
                    "os": { "type": "string", "enum": ["MacOs", "Windows", "Linux"] },
                    "proxy": { "description": "Proxy string in any common format (e.g. socks5://user:pass@host:port, host:port:user:pass, direct) or ProxyConfig object" },
                    "default_proxy_protocol": { "type": "string", "enum": ["Http", "Https", "Socks5"] },
                    "folder": { "type": "string" },
                    "tags": { "type": "array", "items": { "type": "string" } },
                    "notes": { "type": "string" },
                    "timezone": { "type": "string" },
                    "locale": { "type": "string" },
                    "accept_language": { "type": "string" },
                    "screen_width": { "type": "integer", "minimum": 320 },
                    "screen_height": { "type": "integer", "minimum": 240 },
                    "pixel_ratio": { "type": ["string", "number"] },
                    "webrtc": { "type": "string", "enum": ["ProxyOnly", "Disabled", "PublicOnly"] },
                    "canvas_noise": { "type": "string", "enum": ["Deterministic", "Off"] },
                    "audio_noise": { "type": "string", "enum": ["Deterministic", "Off"] }
                }
            }),
        ),
        tool(
            "update_profile",
            "Update an existing profile's name, browser/OS fingerprint, proxy, folder, tags, notes, or fine-grained fingerprint fields.",
            json!({
                "type": "object",
                "required": ["profile_id"],
                "properties": {
                    "profile_id": { "type": "string" },
                    "name": { "type": "string" },
                    "browser": { "type": "string", "enum": ["Chrome", "Safari", "Edge", "Firefox"] },
                    "os": { "type": "string", "enum": ["MacOs", "Windows", "Linux"] },
                    "proxy": { "description": "Proxy string (use 'direct' to clear) or ProxyConfig object" },
                    "default_proxy_protocol": { "type": "string", "enum": ["Http", "Https", "Socks5"] },
                    "folder": { "type": ["string", "null"] },
                    "tags": { "type": "array", "items": { "type": "string" } },
                    "notes": { "type": "string" },
                    "timezone": { "type": "string" },
                    "locale": { "type": "string" },
                    "accept_language": { "type": "string" },
                    "screen_width": { "type": "integer", "minimum": 320 },
                    "screen_height": { "type": "integer", "minimum": 240 },
                    "pixel_ratio": { "type": ["string", "number"] },
                    "webrtc": { "type": "string", "enum": ["ProxyOnly", "Disabled", "PublicOnly"] },
                    "canvas_noise": { "type": "string", "enum": ["Deterministic", "Off"] },
                    "audio_noise": { "type": "string", "enum": ["Deterministic", "Off"] }
                }
            }),
        ),
        tool(
            "delete_profile",
            "Stop a profile if running and permanently delete its database record and sandboxed profile directory.",
            json!({
                "type": "object",
                "required": ["profile_id"],
                "properties": {
                    "profile_id": { "type": "string" }
                }
            }),
        ),
        tool(
            "launch_profile",
            "Attach to an already running Mimic Browser window for this profile or launch a new isolated instance with loopback CDP control enabled.",
            json!({
                "type": "object",
                "required": ["profile_id"],
                "properties": {
                    "profile_id": { "type": "string" },
                    "start_url": { "type": "string", "description": "Optional initial URL to open" }
                }
            }),
        ),
        tool(
            "stop_profile",
            "Gracefully stop a running browser profile and its local proxy bridge.",
            json!({
                "type": "object",
                "required": ["profile_id"],
                "properties": {
                    "profile_id": { "type": "string" }
                }
            }),
        ),
        tool(
            "list_proxies",
            "List saved reusable proxy presets from the Mimic database.",
            json!({ "type": "object", "properties": {}, "additionalProperties": false }),
        ),
        tool(
            "save_proxy",
            "Parse and save a reusable proxy preset from a raw proxy string or ProxyConfig object.",
            json!({
                "type": "object",
                "required": ["proxy"],
                "properties": {
                    "proxy": { "description": "Raw proxy string (e.g. http://user:pass@host:port, host:port:user:pass) or ProxyConfig object" },
                    "name": { "type": "string" },
                    "id": { "type": "string" },
                    "default_protocol": { "type": "string", "enum": ["Http", "Https", "Socks5"] }
                }
            }),
        ),
        tool(
            "check_proxy",
            "Test real connectivity, authentication, latency, and external IP through a proxy string, ProxyConfig object, or saved proxy_id.",
            json!({
                "type": "object",
                "properties": {
                    "proxy": { "description": "Raw proxy string or ProxyConfig object" },
                    "proxy_id": { "type": "string", "description": "ID of a saved proxy preset to check" },
                    "default_protocol": { "type": "string", "enum": ["Http", "Https", "Socks5"] }
                }
            }),
        ),
    ]
}
