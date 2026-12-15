use crate::VaultEntry;
use crate::salsa20::Salsa20;
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use uuid::Uuid;

pub fn serialize_kdbx_xml(
    entries: &[VaultEntry],
    header_hash: &[u8; 32],
    stream: &mut Salsa20,
) -> String {
    let group_uuid = BASE64.encode(Uuid::new_v4().as_bytes());
    let header_hash_b64 = BASE64.encode(header_hash);
    let mut xml = String::with_capacity(1024 + entries.len() * 384);

    xml.push_str("<?xml version=\"1.0\" encoding=\"utf-8\" standalone=\"yes\"?>\n");
    xml.push_str("<KeePassFile>\n");
    xml.push_str("  <Meta>\n");
    xml.push_str("    <Generator>Mimic</Generator>\n");
    xml.push_str(&format!("    <HeaderHash>{header_hash_b64}</HeaderHash>\n"));
    xml.push_str("    <DatabaseName>Mimic Vault</DatabaseName>\n");
    xml.push_str("    <ProtectTitle>False</ProtectTitle>\n");
    xml.push_str("    <ProtectUserName>False</ProtectUserName>\n");
    xml.push_str("    <ProtectPassword>True</ProtectPassword>\n");
    xml.push_str("    <ProtectURL>False</ProtectURL>\n");
    xml.push_str("    <ProtectNotes>False</ProtectNotes>\n");
    xml.push_str("  </Meta>\n");
    xml.push_str("  <Root>\n");
    xml.push_str("    <Group>\n");
    xml.push_str(&format!("      <UUID>{group_uuid}</UUID>\n"));
    xml.push_str("      <Name>Mimic</Name>\n");

    for entry in entries {
        write_entry(&mut xml, entry, stream);
    }

    xml.push_str("    </Group>\n");
    xml.push_str("  </Root>\n");
    xml.push_str("</KeePassFile>\n");
    xml
}

fn write_entry(xml: &mut String, entry: &VaultEntry, stream: &mut Salsa20) {
    let (uuid_b64, custom_id) = match Uuid::parse_str(&entry.id) {
        Ok(u) => (BASE64.encode(u.as_bytes()), None),
        Err(_) => (BASE64.encode(Uuid::new_v4().as_bytes()), Some(entry.id.as_str())),
    };

    let mut pw_bytes = entry.password.as_bytes().to_vec();
    stream.apply_keystream(&mut pw_bytes);
    let pw_b64 = BASE64.encode(pw_bytes);
    let ts = entry.updated_at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true);

    xml.push_str("      <Entry>\n");
    xml.push_str(&format!("        <UUID>{uuid_b64}</UUID>\n"));
    push_string_field(xml, "Title", &entry.title);
    push_string_field(xml, "URL", &entry.url);
    push_string_field(xml, "UserName", &entry.username);
    xml.push_str(&format!(
        "        <String><Key>Password</Key><Value Protected=\"True\">{pw_b64}</Value></String>\n"
    ));
    push_string_field(xml, "Notes", &entry.notes);
    if let Some(pid) = entry.profile_id.as_deref().filter(|s| !s.is_empty()) {
        push_string_field(xml, "MimicProfileId", pid);
    }
    if let Some(raw_id) = custom_id.filter(|s| !s.is_empty()) {
        push_string_field(xml, "MimicEntryId", raw_id);
    }
    xml.push_str("        <Times>\n");
    xml.push_str(&format!("          <LastModificationTime>{ts}</LastModificationTime>\n"));
    xml.push_str(&format!("          <CreationTime>{ts}</CreationTime>\n"));
    xml.push_str("        </Times>\n");
    xml.push_str("      </Entry>\n");
}

fn push_string_field(xml: &mut String, key: &str, value: &str) {
    let escaped = escape_xml(value);
    xml.push_str(&format!(
        "        <String><Key>{key}</Key><Value>{escaped}</Value></String>\n"
    ));
}

pub fn escape_xml(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

pub fn unescape_xml(input: &str) -> String {
    if !input.contains('&') {
        return input.to_string();
    }
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        let tail = &rest[pos + 1..];
        if let Some(semi) = tail.find(';') {
            let entity = &tail[..semi];
            match entity {
                "amp" => out.push('&'),
                "lt" => out.push('<'),
                "gt" => out.push('>'),
                "quot" => out.push('"'),
                "apos" => out.push('\''),
                _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                    if let Ok(code) = u32::from_str_radix(&entity[2..], 16)
                        && let Some(ch) = char::from_u32(code)
                    {
                        out.push(ch);
                    }
                }
                _ if entity.starts_with('#') => {
                    if let Ok(code) = entity[1..].parse::<u32>()
                        && let Some(ch) = char::from_u32(code)
                    {
                        out.push(ch);
                    }
                }
                _ => {
                    out.push('&');
                    out.push_str(entity);
                    out.push(';');
                }
            }
            rest = &tail[semi + 1..];
        } else {
            out.push('&');
            rest = tail;
        }
    }
    out.push_str(rest);
    out
}
