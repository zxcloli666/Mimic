use crate::protocol::ToolDefinition;
use serde_json::{Value, json};

fn tool(name: &str, description: &str, input_schema: Value) -> ToolDefinition {
    ToolDefinition {
        name: name.to_string(),
        description: description.to_string(),
        input_schema,
    }
}

pub fn browser_tool_definitions() -> Vec<ToolDefinition> {
    vec![
        tool(
            "browser_tabs",
            "List open page tabs for a running browser profile and show which tab is active.",
            json!({
                "type": "object",
                "required": ["profile_id"],
                "properties": { "profile_id": { "type": "string" } }
            }),
        ),
        tool(
            "browser_new_tab",
            "Open a new tab in a running profile (optionally at a URL) and make it the active tab.",
            json!({
                "type": "object",
                "required": ["profile_id"],
                "properties": {
                    "profile_id": { "type": "string" },
                    "url": { "type": "string" }
                }
            }),
        ),
        tool(
            "browser_switch_tab",
            "Activate and switch the active target tab for a running profile.",
            json!({
                "type": "object",
                "required": ["profile_id", "target_id"],
                "properties": {
                    "profile_id": { "type": "string" },
                    "target_id": { "type": "string" }
                }
            }),
        ),
        tool(
            "browser_close_tab",
            "Close a tab by target_id, or close the active tab if target_id is omitted.",
            json!({
                "type": "object",
                "required": ["profile_id"],
                "properties": {
                    "profile_id": { "type": "string" },
                    "target_id": { "type": "string" }
                }
            }),
        ),
        tool(
            "browser_navigate",
            "Navigate the active tab to a URL and wait for document load completion.",
            json!({
                "type": "object",
                "required": ["profile_id", "url"],
                "properties": {
                    "profile_id": { "type": "string" },
                    "url": { "type": "string" },
                    "timeout_ms": { "type": "integer", "minimum": 100 }
                }
            }),
        ),
        tool(
            "browser_history",
            "Navigate browser session history: back, forward, or reload.",
            json!({
                "type": "object",
                "required": ["profile_id", "action"],
                "properties": {
                    "profile_id": { "type": "string" },
                    "action": { "type": "string", "enum": ["back", "forward", "reload"] },
                    "timeout_ms": { "type": "integer", "minimum": 100 }
                }
            }),
        ),
        tool(
            "browser_snapshot",
            "Extract a structured snapshot of the active page (including open Shadow DOM and same-origin iframes): url, title, visible text, and indexed links, buttons, and inputs with coordinates and CSS selectors.",
            json!({
                "type": "object",
                "required": ["profile_id"],
                "properties": {
                    "profile_id": { "type": "string" },
                    "max_chars": { "type": "integer", "minimum": 200, "maximum": 64000 },
                    "max_elements": { "type": "integer", "minimum": 10, "maximum": 1000 }
                }
            }),
        ),
        tool(
            "browser_click",
            "Click an element by CSS selector, visible text match, or viewport x/y coordinates using real mouse events.",
            json!({
                "type": "object",
                "required": ["profile_id"],
                "properties": {
                    "profile_id": { "type": "string" },
                    "selector": { "type": "string" },
                    "text": { "type": "string" },
                    "x": { "type": "number" },
                    "y": { "type": "number" },
                    "button": { "type": "string", "enum": ["left", "right", "middle"] },
                    "click_count": { "type": "integer", "minimum": 1, "maximum": 3 }
                }
            }),
        ),
        tool(
            "browser_hover",
            "Move the mouse cursor over an element by selector, visible text, or x/y coordinates to trigger hover menus or tooltips.",
            json!({
                "type": "object",
                "required": ["profile_id"],
                "properties": {
                    "profile_id": { "type": "string" },
                    "selector": { "type": "string" },
                    "text": { "type": "string" },
                    "x": { "type": "number" },
                    "y": { "type": "number" }
                }
            }),
        ),
        tool(
            "browser_type",
            "Focus an input or editable element by selector, optionally clear it, type text, and optionally press Enter to submit.",
            json!({
                "type": "object",
                "required": ["profile_id", "selector", "text"],
                "properties": {
                    "profile_id": { "type": "string" },
                    "selector": { "type": "string" },
                    "text": { "type": "string" },
                    "clear": { "type": "boolean" },
                    "submit": { "type": "boolean" }
                }
            }),
        ),
        tool(
            "browser_select",
            "Select an option in a <select> element by option value or visible label.",
            json!({
                "type": "object",
                "required": ["profile_id", "selector"],
                "properties": {
                    "profile_id": { "type": "string" },
                    "selector": { "type": "string" },
                    "value": { "type": "string" },
                    "label": { "type": "string" }
                }
            }),
        ),
        tool(
            "browser_press_key",
            "Dispatch a keyboard keyDown/keyUp event with optional modifier keys or combos (e.g. Enter, Cmd+A, Ctrl+V, Shift+Enter).",
            json!({
                "type": "object",
                "required": ["profile_id", "key"],
                "properties": {
                    "profile_id": { "type": "string" },
                    "key": { "type": "string" },
                    "modifiers": {
                        "type": "array",
                        "items": { "type": "string", "enum": ["Alt", "Control", "Ctrl", "Meta", "Cmd", "Shift"] }
                    }
                }
            }),
        ),
        tool(
            "browser_scroll",
            "Scroll the page by delta_x/delta_y, to top/bottom, or scroll a specific selector into view.",
            json!({
                "type": "object",
                "required": ["profile_id"],
                "properties": {
                    "profile_id": { "type": "string" },
                    "selector": { "type": "string" },
                    "delta_x": { "type": "number" },
                    "delta_y": { "type": "number" },
                    "to_top": { "type": "boolean" },
                    "to_bottom": { "type": "boolean" }
                }
            }),
        ),
        tool(
            "browser_wait_for",
            "Wait until a CSS selector or visible text appears on the page.",
            json!({
                "type": "object",
                "required": ["profile_id"],
                "properties": {
                    "profile_id": { "type": "string" },
                    "selector": { "type": "string" },
                    "text": { "type": "string" },
                    "visible": { "type": "boolean" },
                    "timeout_ms": { "type": "integer", "minimum": 100 }
                }
            }),
        ),
        tool(
            "browser_eval",
            "Evaluate a JavaScript expression in the active tab (supports Promises) and return its JSON value.",
            json!({
                "type": "object",
                "required": ["profile_id", "expression"],
                "properties": {
                    "profile_id": { "type": "string" },
                    "expression": { "type": "string" }
                }
            }),
        ),
        tool(
            "browser_screenshot",
            "Capture a PNG screenshot of the viewport, full page, or a specific element and return it as a native MCP image.",
            json!({
                "type": "object",
                "required": ["profile_id"],
                "properties": {
                    "profile_id": { "type": "string" },
                    "full_page": { "type": "boolean" },
                    "selector": { "type": "string" }
                }
            }),
        ),
        tool(
            "browser_cookies_get",
            "Read browser cookies for the active tab (optionally filtered by URLs).",
            json!({
                "type": "object",
                "required": ["profile_id"],
                "properties": {
                    "profile_id": { "type": "string" },
                    "urls": { "type": "array", "items": { "type": "string" } }
                }
            }),
        ),
        tool(
            "browser_cookies_set",
            "Set a cookie in the browser profile.",
            json!({
                "type": "object",
                "required": ["profile_id", "name", "value"],
                "properties": {
                    "profile_id": { "type": "string" },
                    "name": { "type": "string" },
                    "value": { "type": "string" },
                    "url": { "type": "string" },
                    "domain": { "type": "string" },
                    "path": { "type": "string" },
                    "secure": { "type": "boolean" },
                    "http_only": { "type": "boolean" },
                    "same_site": { "type": "string", "enum": ["Strict", "Lax", "None"] },
                    "expires": { "type": "number" }
                }
            }),
        ),
        tool(
            "browser_upload_file",
            "Upload one or more local files into an <input type=\"file\"> element (including inside open Shadow DOM or same-origin iframes).",
            json!({
                "type": "object",
                "required": ["profile_id", "selector", "files"],
                "properties": {
                    "profile_id": { "type": "string" },
                    "selector": { "type": "string" },
                    "files": { "type": "array", "items": { "type": "string" }, "minItems": 1 }
                }
            }),
        ),
        tool(
            "browser_handle_dialog",
            "Accept or dismiss an active JavaScript alert, confirm, or prompt dialog on the page.",
            json!({
                "type": "object",
                "required": ["profile_id", "accept"],
                "properties": {
                    "profile_id": { "type": "string" },
                    "accept": { "type": "boolean" },
                    "prompt_text": { "type": "string" }
                }
            }),
        ),
    ]
}
