use crate::kdbx_xml_write::unescape_xml;
use crate::salsa20::Salsa20;
use crate::{VaultEntry, VaultError};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use chrono::{DateTime, Utc};
use uuid::Uuid;

pub use crate::kdbx_xml_write::serialize_kdbx_xml;

pub struct ParsedXml {
    pub header_hash: Option<Vec<u8>>,
    pub entries: Vec<VaultEntry>,
}

pub fn parse_kdbx_xml(xml: &str, mut stream: Option<&mut Salsa20>) -> Result<ParsedXml, VaultError> {
    let mut state = ParseState::default();
    let bytes = xml.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        if bytes[i] == b'<' {
            if bytes[i..].starts_with(b"<!--") {
                let end = find_subslice(&bytes[i + 4..], b"-->")
                    .ok_or_else(|| VaultError::InvalidFormat("unterminated XML comment".into()))?;
                i += 4 + end + 3;
                continue;
            }
            if bytes[i..].starts_with(b"<?") {
                let end = find_subslice(&bytes[i + 2..], b"?>")
                    .ok_or_else(|| VaultError::InvalidFormat("unterminated XML PI".into()))?;
                i += 2 + end + 2;
                continue;
            }
            if bytes[i..].starts_with(b"<![CDATA[") {
                let end = find_subslice(&bytes[i + 9..], b"]]>")
                    .ok_or_else(|| VaultError::InvalidFormat("unterminated CDATA".into()))?;
                state.text_buf.push_str(&xml[i + 9..i + 9 + end]);
                i += 9 + end + 3;
                continue;
            }

            let close = find_byte(&bytes[i + 1..], b'>')
                .ok_or_else(|| VaultError::InvalidFormat("unterminated XML tag".into()))?;
            let raw_tag = xml[i + 1..i + 1 + close].trim();
            i += close + 2;

            if let Some(closing) = raw_tag.strip_prefix('/') {
                state.on_end_tag(closing.trim(), stream.as_deref_mut())?;
            } else {
                let self_closing = raw_tag.ends_with('/');
                let inner = raw_tag.trim_end_matches('/').trim();
                let (tag, attrs) = split_tag_attrs(inner);
                state.on_start_tag(tag, attrs, self_closing);
            }
        } else {
            let next = find_byte(&bytes[i..], b'<').unwrap_or(bytes.len() - i);
            state.text_buf.push_str(&xml[i..i + next]);
            i += next;
        }
    }

    Ok(ParsedXml {
        header_hash: state.header_hash,
        entries: state.entries,
    })
}

#[derive(Default)]
struct ParseState {
    header_hash: Option<Vec<u8>>,
    entries: Vec<VaultEntry>,
    stack: Vec<String>,
    current: Option<EntryDraft>,
    current_key: String,
    history_depth: usize,
    protected_value: bool,
    text_buf: String,
}

impl ParseState {
    fn on_start_tag(&mut self, tag: &str, attrs: &str, self_closing: bool) {
        let is_protected = tag == "Value" && has_protected_true(attrs);
        if !self_closing {
            self.stack.push(tag.to_string());
            self.text_buf.clear();
            if tag == "History" {
                self.history_depth += 1;
            } else if tag == "Entry" && self.history_depth == 0 {
                self.current = Some(EntryDraft::default());
            } else if tag == "String" {
                self.current_key.clear();
            } else if tag == "Value" {
                self.protected_value = is_protected;
            }
        } else if tag == "Value" && self.history_depth == 0
            && let Some(draft) = self.current.as_mut()
        {
            draft.set_field(&self.current_key, String::new());
        }
    }

    fn on_end_tag(&mut self, tag: &str, stream: Option<&mut Salsa20>) -> Result<(), VaultError> {
        let parent = if self.stack.len() >= 2 {
            self.stack[self.stack.len() - 2].clone()
        } else {
            String::new()
        };

        if tag == "Value" && self.protected_value {
            let decoded = decrypt_protected_value(self.text_buf.trim(), stream)?;
            if self.history_depth == 0
                && parent == "String"
                && let Some(draft) = self.current.as_mut()
            {
                draft.set_field(&self.current_key, decoded);
            }
            self.protected_value = false;
        } else if self.history_depth == 0 {
            let value = unescape_xml(&self.text_buf);
            self.apply_plain_tag(&parent, tag, value)?;
        }

        if tag == "Entry" && self.history_depth == 0 {
            if let Some(draft) = self.current.take() {
                self.entries.push(draft.finish());
            }
        } else if tag == "History" && self.history_depth > 0 {
            self.history_depth -= 1;
        }

        self.text_buf.clear();
        if let Some(last) = self.stack.last()
            && last == tag
        {
            self.stack.pop();
        }
        Ok(())
    }

    fn apply_plain_tag(&mut self, parent: &str, tag: &str, value: String) -> Result<(), VaultError> {
        match (parent, tag) {
            ("Meta", "HeaderHash") => {
                let raw = BASE64
                    .decode(value.trim())
                    .map_err(|_| VaultError::InvalidFormat("invalid HeaderHash base64".into()))?;
                self.header_hash = Some(raw);
            }
            ("Entry", "UUID") => {
                if let Some(draft) = self.current.as_mut()
                    && let Ok(raw) = BASE64.decode(value.trim())
                    && raw.len() == 16
                {
                    let mut arr = [0u8; 16];
                    arr.copy_from_slice(&raw);
                    draft.uuid = Some(Uuid::from_bytes(arr).to_string());
                }
            }
            ("String", "Key") => self.current_key = value,
            ("String", "Value") => {
                if let Some(draft) = self.current.as_mut() {
                    draft.set_field(&self.current_key, value);
                }
            }
            ("Times", "LastModificationTime") => {
                if let Some(draft) = self.current.as_mut()
                    && let Ok(dt) = DateTime::parse_from_rfc3339(value.trim())
                {
                    draft.updated_at = Some(dt.with_timezone(&Utc));
                }
            }
            _ => {}
        }
        Ok(())
    }
}

fn decrypt_protected_value(b64: &str, stream: Option<&mut Salsa20>) -> Result<String, VaultError> {
    if b64.is_empty() {
        return Ok(String::new());
    }
    let clean: String = b64.chars().filter(|c| !c.is_whitespace()).collect();
    let mut bytes = BASE64
        .decode(clean)
        .map_err(|_| VaultError::InvalidFormat("invalid protected value base64".into()))?;
    if let Some(s) = stream {
        s.apply_keystream(&mut bytes);
    }
    String::from_utf8(bytes)
        .map_err(|_| VaultError::InvalidFormat("protected value is not valid UTF-8".into()))
}

#[derive(Default)]
struct EntryDraft {
    uuid: Option<String>,
    custom_id: Option<String>,
    title: String,
    url: String,
    username: String,
    password: String,
    notes: String,
    profile_id: Option<String>,
    updated_at: Option<DateTime<Utc>>,
}

impl EntryDraft {
    fn set_field(&mut self, key: &str, value: String) {
        match key {
            "Title" => self.title = value,
            "URL" => self.url = value,
            "UserName" => self.username = value,
            "Password" => self.password = value,
            "Notes" => self.notes = value,
            "MimicProfileId" => {
                let trimmed = value.trim().to_string();
                self.profile_id = if trimmed.is_empty() { None } else { Some(trimmed) };
            }
            "MimicEntryId" => {
                let trimmed = value.trim().to_string();
                self.custom_id = if trimmed.is_empty() { None } else { Some(trimmed) };
            }
            _ => {}
        }
    }

    fn finish(self) -> VaultEntry {
        VaultEntry {
            id: self
                .custom_id
                .or(self.uuid)
                .unwrap_or_else(|| Uuid::new_v4().to_string()),
            title: self.title,
            url: self.url,
            username: self.username,
            password: self.password,
            notes: self.notes,
            profile_id: self.profile_id,
            updated_at: self.updated_at.unwrap_or_else(Utc::now),
        }
    }
}

fn split_tag_attrs(raw: &str) -> (&str, &str) {
    match raw.find(|c: char| c.is_whitespace()) {
        Some(idx) => (&raw[..idx], raw[idx..].trim()),
        None => (raw, ""),
    }
}

fn has_protected_true(attrs: &str) -> bool {
    let lower = attrs.to_ascii_lowercase();
    lower.contains("protected=\"true\"") || lower.contains("protected='true'")
}

fn find_byte(haystack: &[u8], needle: u8) -> Option<usize> {
    haystack.iter().position(|&b| b == needle)
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}
