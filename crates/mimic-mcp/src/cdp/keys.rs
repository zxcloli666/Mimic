use crate::error::McpError;

pub const MOD_ALT: u32 = 1;
pub const MOD_CTRL: u32 = 2;
pub const MOD_META: u32 = 4;
pub const MOD_SHIFT: u32 = 8;

pub struct ParsedKeyCombo {
    pub base_key: String,
    pub modifiers_mask: u32,
    pub modifier_keys: Vec<(&'static str, &'static str, u32, u32)>,
}

pub fn parse_key_combo(
    key: &str,
    extra_modifiers: &[String],
) -> Result<ParsedKeyCombo, McpError> {
    let mut mask = 0u32;
    let mut base_key = key.trim().to_string();

    if base_key.contains('+') && base_key != "+" {
        let parts: Vec<&str> = base_key.split('+').map(str::trim).collect();
        if let Some((last, mods)) = parts.split_last() {
            for m in mods {
                if !m.is_empty() {
                    mask |= parse_modifier_bit(m)?;
                }
            }
            if !last.is_empty() {
                base_key = (*last).to_string();
            }
        }
    }

    for m in extra_modifiers {
        mask |= parse_modifier_bit(m)?;
    }

    let mut modifier_keys = Vec::new();
    if mask & MOD_CTRL != 0 {
        modifier_keys.push(("Control", "ControlLeft", 17, MOD_CTRL));
    }
    if mask & MOD_ALT != 0 {
        modifier_keys.push(("Alt", "AltLeft", 18, MOD_ALT));
    }
    if mask & MOD_SHIFT != 0 {
        modifier_keys.push(("Shift", "ShiftLeft", 16, MOD_SHIFT));
    }
    if mask & MOD_META != 0 {
        modifier_keys.push(("Meta", "MetaLeft", 91, MOD_META));
    }

    Ok(ParsedKeyCombo {
        base_key,
        modifiers_mask: mask,
        modifier_keys,
    })
}

fn parse_modifier_bit(raw: &str) -> Result<u32, McpError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "alt" | "option" => Ok(MOD_ALT),
        "control" | "ctrl" => Ok(MOD_CTRL),
        "meta" | "cmd" | "command" | "super" => Ok(MOD_META),
        "shift" => Ok(MOD_SHIFT),
        other => Err(McpError::InvalidArgs(format!(
            "unsupported modifier key: {other}"
        ))),
    }
}

pub fn map_key_spec(key: &str, modifiers_mask: u32) -> (String, String, u32, Option<String>) {
    let has_shortcut_mod = (modifiers_mask & (MOD_CTRL | MOD_META | MOD_ALT)) != 0;
    let shifted = (modifiers_mask & MOD_SHIFT) != 0;

    match key {
        "Enter" | "Return" => (
            "Enter".into(),
            "Enter".into(),
            13,
            if has_shortcut_mod {
                None
            } else {
                Some("\r".into())
            },
        ),
        "Tab" => ("Tab".into(), "Tab".into(), 9, None),
        "Escape" | "Esc" => ("Escape".into(), "Escape".into(), 27, None),
        "Backspace" => ("Backspace".into(), "Backspace".into(), 8, None),
        "Delete" => ("Delete".into(), "Delete".into(), 46, None),
        "Space" | " " => (
            " ".into(),
            "Space".into(),
            32,
            if has_shortcut_mod {
                None
            } else {
                Some(" ".into())
            },
        ),
        "ArrowUp" => ("ArrowUp".into(), "ArrowUp".into(), 38, None),
        "ArrowDown" => ("ArrowDown".into(), "ArrowDown".into(), 40, None),
        "ArrowLeft" => ("ArrowLeft".into(), "ArrowLeft".into(), 37, None),
        "ArrowRight" => ("ArrowRight".into(), "ArrowRight".into(), 39, None),
        "Home" => ("Home".into(), "Home".into(), 36, None),
        "End" => ("End".into(), "End".into(), 35, None),
        "PageUp" => ("PageUp".into(), "PageUp".into(), 33, None),
        "PageDown" => ("PageDown".into(), "PageDown".into(), 34, None),
        other => {
            if other.chars().count() == 1 {
                let ch = other.chars().next().unwrap();
                if ch.is_ascii_alphabetic() {
                    let upper = ch.to_ascii_uppercase();
                    let out_ch = if shifted {
                        upper
                    } else if has_shortcut_mod {
                        ch.to_ascii_lowercase()
                    } else {
                        ch
                    };
                    let text = if has_shortcut_mod {
                        None
                    } else {
                        Some(out_ch.to_string())
                    };
                    return (
                        out_ch.to_string(),
                        format!("Key{upper}"),
                        u32::from(upper as u8),
                        text,
                    );
                }
                if ch.is_ascii_digit() {
                    let text = if has_shortcut_mod {
                        None
                    } else {
                        Some(ch.to_string())
                    };
                    return (
                        ch.to_string(),
                        format!("Digit{ch}"),
                        u32::from(ch as u8),
                        text,
                    );
                }
                let text = if has_shortcut_mod {
                    None
                } else {
                    Some(ch.to_string())
                };
                let vk = other.bytes().next().map(u32::from).unwrap_or(0);
                return (other.to_string(), other.to_string(), vk, text);
            }
            let vk = other.bytes().next().map(u32::from).unwrap_or(0);
            (other.to_string(), other.to_string(), vk, None)
        }
    }
}

pub fn shortcut_command(key_name: &str, modifiers_mask: u32) -> Option<&'static str> {
    let primary = (modifiers_mask & (MOD_CTRL | MOD_META)) != 0 && (modifiers_mask & MOD_ALT) == 0;
    if !primary {
        return None;
    }
    let shifted = (modifiers_mask & MOD_SHIFT) != 0;
    match key_name.to_ascii_lowercase().as_str() {
        "a" if !shifted => Some("selectAll"),
        "c" if !shifted => Some("copy"),
        "v" if !shifted => Some("paste"),
        "x" if !shifted => Some("cut"),
        "z" if !shifted => Some("undo"),
        "z" if shifted => Some("redo"),
        "y" if !shifted => Some("redo"),
        _ => None,
    }
}
