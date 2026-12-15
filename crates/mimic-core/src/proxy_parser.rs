use crate::types::{ProxyConfig, ProxyProtocol, strip_ipv6_brackets};
use crate::validation::validate_proxy_config;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedProxyLine {
    pub line: usize,
    pub label: String,
    pub config: ProxyConfig,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProxyParseError {
    pub line: usize,
    pub input: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct BulkProxyParseResult {
    pub entries: Vec<ParsedProxyLine>,
    pub errors: Vec<ProxyParseError>,
    pub skipped_empty: usize,
}

pub fn format_proxy_label(config: &ProxyConfig) -> String {
    if config.protocol == ProxyProtocol::Direct {
        return "Прямое".to_string();
    }
    let proto = match config.protocol {
        ProxyProtocol::Direct => "DIRECT",
        ProxyProtocol::Http => "HTTP",
        ProxyProtocol::Https => "HTTPS",
        ProxyProtocol::Socks5 => "SOCKS5",
    };
    let host = config.stripped_host();
    if host.contains(':') {
        format!("{proto} [{host}]:{}", config.port)
    } else {
        format!("{proto} {host}:{}", config.port)
    }
}

pub fn parse_proxy_str(raw: &str, default_protocol: ProxyProtocol) -> Result<ProxyConfig, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Пустая строка прокси".to_string());
    }
    if trimmed.eq_ignore_ascii_case("direct") || trimmed.eq_ignore_ascii_case("none") {
        return Ok(ProxyConfig::direct());
    }

    let fallback_proto = match default_protocol {
        ProxyProtocol::Direct => ProxyProtocol::Http,
        other => other,
    };

    let (protocol, body, has_scheme) = split_scheme(trimmed, fallback_proto)?;
    let authority = body.split('/').next().unwrap_or(body).trim();
    if authority.is_empty() {
        return Err("Отсутствует хост и порт".to_string());
    }

    let (host, port, username, password) = if let Some((creds, host_port)) = authority.rsplit_once('@')
    {
        let (host, port) = split_host_port(host_port)?;
        let (user, pass) = split_credentials(creds, has_scheme);
        (host, port, user, pass)
    } else if let Some(parsed) = try_parse_host_port_user_pass(authority, has_scheme) {
        parsed
    } else {
        let (host, port) = split_host_port(authority)?;
        (host, port, None, None)
    };

    let config = ProxyConfig {
        protocol,
        host,
        port,
        username,
        password,
        tls_mitm: true,
    };

    if let Err(err) = validate_proxy_config(&config) {
        return Err(sanitize_text(&err.to_string(), config.password.as_deref()));
    }
    Ok(config)
}

pub fn parse_proxy_list(text: &str, default_protocol: ProxyProtocol) -> BulkProxyParseResult {
    let mut out = BulkProxyParseResult::default();

    for (idx, raw_line) in text.lines().enumerate() {
        let line_no = idx + 1;
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with("//") {
            out.skipped_empty += 1;
            continue;
        }

        match parse_proxy_str(trimmed, default_protocol) {
            Ok(config) => {
                let label = format_proxy_label(&config);
                out.entries.push(ParsedProxyLine {
                    line: line_no,
                    label,
                    config,
                });
            }
            Err(message) => {
                out.errors.push(ProxyParseError {
                    line: line_no,
                    input: redact_proxy_line(trimmed),
                    message,
                });
            }
        }
    }

    out
}

fn split_scheme(
    raw: &str,
    fallback: ProxyProtocol,
) -> Result<(ProxyProtocol, &str, bool), String> {
    let Some((scheme, rest)) = raw.split_once("://") else {
        return Ok((fallback, raw, false));
    };
    let lower = scheme.trim().to_ascii_lowercase();
    let proto = match lower.as_str() {
        "http" => ProxyProtocol::Http,
        "https" => ProxyProtocol::Https,
        "socks5" | "socks5h" | "socks" => ProxyProtocol::Socks5,
        _ => return Err(format!("Неподдерживаемый протокол: {scheme}")),
    };
    Ok((proto, rest, true))
}

fn split_credentials(raw: &str, decode: bool) -> (Option<String>, Option<String>) {
    let (u, p) = match raw.split_once(':') {
        Some((user, pass)) => (user, Some(pass)),
        None => (raw, None),
    };
    let user = if decode {
        percent_decode(u)
    } else {
        u.to_string()
    };
    let pass = p.map(|val| {
        if decode {
            percent_decode(val)
        } else {
            val.to_string()
        }
    });
    let user_opt = if user.is_empty() && pass.is_none() {
        None
    } else {
        Some(user)
    };
    (user_opt, pass)
}

fn try_parse_host_port_user_pass(
    raw: &str,
    decode: bool,
) -> Option<(String, u16, Option<String>, Option<String>)> {
    let (host, rest) = if let Some(after_open) = raw.strip_prefix('[') {
        let (ipv6, tail) = after_open.split_once("]:")?;
        (ipv6.trim().to_string(), tail)
    } else {
        let (h, tail) = raw.split_once(':')?;
        (h.trim().to_string(), tail)
    };

    if host.is_empty() {
        return None;
    }

    let (port_str, creds) = rest.split_once(':')?;
    let port = port_str.trim().parse::<u16>().ok()?;
    if port == 0 {
        return None;
    }

    let (user_raw, pass_raw) = creds.split_once(':')?;
    let user = if decode {
        percent_decode(user_raw)
    } else {
        user_raw.to_string()
    };
    let pass = if decode {
        percent_decode(pass_raw)
    } else {
        pass_raw.to_string()
    };
    Some((host, port, Some(user), Some(pass)))
}

fn split_host_port(raw: &str) -> Result<(String, u16), String> {
    let trimmed = raw.trim();
    let (host_part, port_str) = if let Some(after_open) = trimmed.strip_prefix('[') {
        let (ipv6, tail) = after_open
            .split_once(']')
            .ok_or_else(|| "Некорректный IPv6-адрес".to_string())?;
        let port_tail = tail
            .strip_prefix(':')
            .ok_or_else(|| "Укажите порт после IPv6-адреса".to_string())?;
        (ipv6, port_tail)
    } else {
        trimmed
            .rsplit_once(':')
            .ok_or_else(|| "Ожидается формат host:port".to_string())?
    };

    let host = strip_ipv6_brackets(host_part.trim()).to_string();
    if host.is_empty() {
        return Err("Хост не может быть пустым".to_string());
    }
    let port = port_str
        .trim()
        .parse::<u16>()
        .map_err(|_| format!("Некорректный порт: {}", port_str.trim()))?;
    if port == 0 {
        return Err("Порт должен быть от 1 до 65535".to_string());
    }
    Ok((host, port))
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| input.to_string())
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn sanitize_text(message: &str, secret: Option<&str>) -> String {
    match secret {
        Some(pw) if !pw.is_empty() => message.replace(pw, "***"),
        _ => message.to_string(),
    }
}

fn redact_proxy_line(raw: &str) -> String {
    if let Some((prefix, host_part)) = raw.rsplit_once('@') {
        let masked_prefix = if let Some((scheme_user, _)) = prefix.rsplit_once(':') {
            format!("{scheme_user}:***")
        } else {
            prefix.to_string()
        };
        return format!("{masked_prefix}@{host_part}");
    }
    let parts: Vec<&str> = raw.splitn(4, ':').collect();
    if parts.len() == 4 && !raw.contains("://") {
        return format!("{}:{}:{}:***", parts[0], parts[1], parts[2]);
    }
    raw.to_string()
}
