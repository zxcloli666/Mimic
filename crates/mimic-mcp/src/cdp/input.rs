use crate::cdp::actions::eval_js;
use crate::cdp::client::CdpConnection;
use crate::cdp::keys::{map_key_spec, parse_key_combo, shortcut_command};
use crate::cdp::scripts::{
    dispatch_change_script, dom_click_fallback_script, focus_input_script, locate_target_script,
    select_option_script,
};
use crate::error::McpError;
use serde_json::{Value, json};

pub struct ClickParams<'a> {
    pub selector: Option<&'a str>,
    pub text: Option<&'a str>,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub button: &'a str,
    pub click_count: u32,
}

pub async fn click(conn: &mut CdpConnection, params: ClickParams<'_>) -> Result<Value, McpError> {
    let (x, y, used_dom) = match (params.x, params.y) {
        (Some(cx), Some(cy)) => (cx, cy, false),
        _ => {
            if params.selector.is_none() && params.text.is_none() {
                return Err(McpError::InvalidArgs(
                    "browser_click requires 'selector', 'text', or both 'x' and 'y'".into(),
                ));
            }
            let loc = eval_js(conn, &locate_target_script(params.selector, params.text)).await?;
            if loc.get("found").and_then(Value::as_bool) != Some(true) {
                return Err(McpError::Cdp("click target element not found".into()));
            }
            let w = loc.get("width").and_then(Value::as_f64).unwrap_or(0.0);
            let h = loc.get("height").and_then(Value::as_f64).unwrap_or(0.0);
            let cx = loc.get("x").and_then(Value::as_f64).unwrap_or(0.0);
            let cy = loc.get("y").and_then(Value::as_f64).unwrap_or(0.0);
            if w <= 0.0 || h <= 0.0 {
                let clicked = eval_js(
                    conn,
                    &dom_click_fallback_script(params.selector, params.text),
                )
                .await?;
                if clicked.as_bool() != Some(true) {
                    return Err(McpError::Cdp("fallback DOM click failed".into()));
                }
                (cx, cy, true)
            } else {
                (cx, cy, false)
            }
        }
    };

    if !used_dom {
        let btn = match params.button {
            "right" => "right",
            "middle" => "middle",
            _ => "left",
        };
        let clicks = params.click_count.clamp(1, 3);
        dispatch_mouse_click(conn, x, y, btn, clicks).await?;
    }

    Ok(json!({
        "clicked": true,
        "x": x.round(),
        "y": y.round(),
        "button": params.button,
        "click_count": params.click_count.clamp(1, 3),
        "method": if used_dom { "dom" } else { "mouse" }
    }))
}

pub async fn hover(
    conn: &mut CdpConnection,
    selector: Option<&str>,
    text: Option<&str>,
    x: Option<f64>,
    y: Option<f64>,
) -> Result<Value, McpError> {
    let (hx, hy) = match (x, y) {
        (Some(cx), Some(cy)) => (cx, cy),
        _ => {
            if selector.is_none() && text.is_none() {
                return Err(McpError::InvalidArgs(
                    "browser_hover requires 'selector', 'text', or both 'x' and 'y'".into(),
                ));
            }
            let loc = eval_js(conn, &locate_target_script(selector, text)).await?;
            if loc.get("found").and_then(Value::as_bool) != Some(true) {
                return Err(McpError::Cdp("hover target element not found".into()));
            }
            (
                loc.get("x").and_then(Value::as_f64).unwrap_or(0.0),
                loc.get("y").and_then(Value::as_f64).unwrap_or(0.0),
            )
        }
    };

    conn.send(
        "Input.dispatchMouseEvent",
        json!({
            "type": "mouseMoved",
            "x": hx,
            "y": hy,
            "button": "none"
        }),
    )
    .await?;

    Ok(json!({
        "hovered": true,
        "x": hx.round(),
        "y": hy.round()
    }))
}

pub async fn type_text(
    conn: &mut CdpConnection,
    selector: &str,
    text: &str,
    clear: bool,
    submit: bool,
) -> Result<Value, McpError> {
    let focused = eval_js(conn, &focus_input_script(selector, clear)).await?;
    if focused.get("found").and_then(Value::as_bool) != Some(true) {
        return Err(McpError::Cdp(format!("input element not found: {selector}")));
    }

    if !text.is_empty() {
        conn.send("Input.insertText", json!({ "text": text })).await?;
    }

    let _ = eval_js(conn, &dispatch_change_script(selector)).await;

    if submit {
        press_key(conn, "Enter", &[]).await?;
    }

    Ok(json!({
        "typed": true,
        "selector": selector,
        "length": text.chars().count(),
        "submitted": submit
    }))
}

pub async fn select_option(
    conn: &mut CdpConnection,
    selector: &str,
    value: Option<&str>,
    label: Option<&str>,
) -> Result<Value, McpError> {
    if value.is_none() && label.is_none() {
        return Err(McpError::InvalidArgs(
            "browser_select requires either 'value' or 'label'".into(),
        ));
    }
    let res = eval_js(conn, &select_option_script(selector, value, label)).await?;
    if res.get("ok").and_then(Value::as_bool) != Some(true) {
        let err = res
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("failed to select option");
        return Err(McpError::Cdp(err.to_string()));
    }
    Ok(res)
}

pub async fn press_key(
    conn: &mut CdpConnection,
    key: &str,
    modifiers: &[String],
) -> Result<Value, McpError> {
    let combo = parse_key_combo(key, modifiers)?;
    let mask = combo.modifiers_mask;
    let (key_name, code, vk, text) = map_key_spec(&combo.base_key, mask);

    let mut active_mask = 0u32;
    for &(m_key, m_code, m_vk, m_bit) in &combo.modifier_keys {
        active_mask |= m_bit;
        conn.send(
            "Input.dispatchKeyEvent",
            json!({
                "type": "rawKeyDown",
                "key": m_key,
                "code": m_code,
                "windowsVirtualKeyCode": m_vk,
                "nativeVirtualKeyCode": m_vk,
                "modifiers": active_mask
            }),
        )
        .await?;
    }

    let mut down = json!({
        "type": "keyDown",
        "key": key_name,
        "code": code,
        "windowsVirtualKeyCode": vk,
        "nativeVirtualKeyCode": vk,
        "modifiers": mask
    });
    if let Some(ch) = text {
        down["text"] = json!(ch);
        down["unmodifiedText"] = json!(ch);
    }
    if let Some(cmd) = shortcut_command(&key_name, mask) {
        down["commands"] = json!([cmd]);
    }
    conn.send("Input.dispatchKeyEvent", down).await?;

    conn.send(
        "Input.dispatchKeyEvent",
        json!({
            "type": "keyUp",
            "key": key_name,
            "code": code,
            "windowsVirtualKeyCode": vk,
            "nativeVirtualKeyCode": vk,
            "modifiers": mask
        }),
    )
    .await?;

    for &(m_key, m_code, m_vk, m_bit) in combo.modifier_keys.iter().rev() {
        active_mask &= !m_bit;
        conn.send(
            "Input.dispatchKeyEvent",
            json!({
                "type": "keyUp",
                "key": m_key,
                "code": m_code,
                "windowsVirtualKeyCode": m_vk,
                "nativeVirtualKeyCode": m_vk,
                "modifiers": active_mask
            }),
        )
        .await?;
    }

    Ok(json!({
        "pressed": true,
        "key": key,
        "base_key": combo.base_key,
        "modifiers": mask
    }))
}

async fn dispatch_mouse_click(
    conn: &mut CdpConnection,
    x: f64,
    y: f64,
    button: &str,
    click_count: u32,
) -> Result<(), McpError> {
    conn.send(
        "Input.dispatchMouseEvent",
        json!({
            "type": "mouseMoved",
            "x": x,
            "y": y,
            "button": "none"
        }),
    )
    .await?;

    for n in 1..=click_count {
        conn.send(
            "Input.dispatchMouseEvent",
            json!({
                "type": "mousePressed",
                "x": x,
                "y": y,
                "button": button,
                "clickCount": n
            }),
        )
        .await?;
        conn.send(
            "Input.dispatchMouseEvent",
            json!({
                "type": "mouseReleased",
                "x": x,
                "y": y,
                "button": button,
                "clickCount": n
            }),
        )
        .await?;
    }
    Ok(())
}
