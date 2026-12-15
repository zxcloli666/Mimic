use crate::protocol::ToolDefinition;
use serde_json::{Value, json};

fn tool(name: &str, description: &str, input_schema: Value) -> ToolDefinition {
    ToolDefinition {
        name: name.to_string(),
        description: description.to_string(),
        input_schema,
    }
}

pub fn vault_tool_definitions() -> Vec<ToolDefinition> {
    vec![
        tool(
            "vault_status",
            "Check local KeePass (.kdbx) vault status (exists, unlocked, path, entry_count).",
            json!({ "type": "object", "properties": {}, "additionalProperties": false }),
        ),
        tool(
            "vault_unlock",
            "Unlock the local KeePass (.kdbx) vault with the master password (optionally creating it if missing).",
            json!({
                "type": "object",
                "required": ["master_password"],
                "properties": {
                    "master_password": { "type": "string" },
                    "create_if_missing": { "type": "boolean" }
                }
            }),
        ),
        tool(
            "vault_lock",
            "Lock the local KeePass (.kdbx) vault and clear decrypted credentials from memory.",
            json!({ "type": "object", "properties": {}, "additionalProperties": false }),
        ),
        tool(
            "vault_list_entries",
            "List saved credentials from the unlocked KeePass (.kdbx) vault with optional search query and profile_id filter.",
            json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string" },
                    "profile_id": { "type": "string", "description": "Filter by profile_id, or empty string for global entries only" }
                }
            }),
        ),
        tool(
            "vault_save_entry",
            "Create or update a credential entry in the unlocked KeePass (.kdbx) vault.",
            json!({
                "type": "object",
                "properties": {
                    "id": { "type": "string" },
                    "title": { "type": "string" },
                    "url": { "type": "string" },
                    "username": { "type": "string" },
                    "password": { "type": "string" },
                    "notes": { "type": "string" },
                    "profile_id": { "type": ["string", "null"] }
                }
            }),
        ),
        tool(
            "vault_generate_password",
            "Generate a cryptographically secure random password.",
            json!({
                "type": "object",
                "properties": {
                    "length": { "type": "integer", "minimum": 8, "maximum": 128 },
                    "include_symbols": { "type": "boolean" }
                }
            }),
        ),
    ]
}
