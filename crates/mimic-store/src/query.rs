use mimic_core::{
    EnginePreference, Profile, ProfileFilter, ProfileSort, ProxyProtocol, TargetBrowser, TargetOs,
};
use rusqlite::types::Value as SqlValue;

pub const PROFILE_COLUMNS: &str = "p.id, p.name, p.folder, p.notes, p.engine, \
    p.proxy_protocol, p.proxy_json, p.target_browser, p.target_os, \
    p.fingerprint_json, p.created_at, p.updated_at, p.last_launched_at, \
    (SELECT json_group_array(tag) FROM (SELECT tag FROM profile_tags pt WHERE pt.profile_id = p.id ORDER BY pt.rowid ASC))";

pub struct BuiltQuery {
    pub sql: String,
    pub params: Vec<SqlValue>,
}

pub fn needs_unicode_query_filter(filter: &ProfileFilter) -> bool {
    let trimmed = filter.query.trim();
    !trimmed.is_empty() && !trimmed.is_ascii()
}

pub fn build_list_query(filter: &ProfileFilter, with_query_and_page: bool) -> BuiltQuery {
    let mut sql = format!("SELECT {PROFILE_COLUMNS} FROM profiles p");
    let mut params = Vec::new();
    append_where_clause(&mut sql, &mut params, filter, with_query_and_page);
    sql.push_str(sort_clause(filter.sort));

    if with_query_and_page {
        match filter.limit {
            Some(limit) => {
                sql.push_str(" LIMIT ? OFFSET ?");
                params.push(SqlValue::Integer(usize_to_i64(limit)));
                params.push(SqlValue::Integer(usize_to_i64(filter.offset)));
            }
            None if filter.offset > 0 => {
                sql.push_str(" LIMIT -1 OFFSET ?");
                params.push(SqlValue::Integer(usize_to_i64(filter.offset)));
            }
            None => {}
        }
    }

    BuiltQuery { sql, params }
}

pub fn build_count_query(filter: &ProfileFilter) -> BuiltQuery {
    let mut sql = "SELECT COUNT(*) FROM profiles p".to_string();
    let mut params = Vec::new();
    append_where_clause(&mut sql, &mut params, filter, true);
    BuiltQuery { sql, params }
}

pub fn filter_profiles_unicode(
    profiles: Vec<Profile>,
    filter: &ProfileFilter,
    apply_page: bool,
) -> Vec<Profile> {
    let needle = filter.query.trim().to_lowercase();
    let mut matched: Vec<Profile> = profiles
        .into_iter()
        .filter(|p| profile_matches_needle(p, &needle))
        .collect();

    if !apply_page {
        return matched;
    }

    if filter.offset >= matched.len() {
        return Vec::new();
    }
    let mut sliced = matched.split_off(filter.offset);
    if let Some(limit) = filter.limit {
        sliced.truncate(limit);
    }
    sliced
}

fn profile_matches_needle(profile: &Profile, needle_lower: &str) -> bool {
    profile.name.to_lowercase().contains(needle_lower)
        || profile.notes.to_lowercase().contains(needle_lower)
        || profile.proxy.host.to_lowercase().contains(needle_lower)
        || profile
            .tags
            .iter()
            .any(|tag| tag.to_lowercase().contains(needle_lower))
}

fn append_where_clause(
    sql: &mut String,
    params: &mut Vec<SqlValue>,
    filter: &ProfileFilter,
    include_query: bool,
) {
    let mut clauses: Vec<&'static str> = Vec::new();

    let trimmed_query = filter.query.trim();
    if include_query && !trimmed_query.is_empty() {
        let pattern = format!("%{}%", escape_like(&trimmed_query.to_ascii_lowercase()));
        clauses.push(
            "(LOWER(p.name) LIKE ? ESCAPE '\\' \
             OR LOWER(p.notes) LIKE ? ESCAPE '\\' \
             OR LOWER(COALESCE(json_extract(p.proxy_json, '$.host'), '')) LIKE ? ESCAPE '\\' \
             OR EXISTS (SELECT 1 FROM profile_tags pt WHERE pt.profile_id = p.id \
             AND LOWER(pt.tag) LIKE ? ESCAPE '\\'))",
        );
        for _ in 0..4 {
            params.push(SqlValue::Text(pattern.clone()));
        }
    }

    if let Some(folder) = filter.folder.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        clauses.push("p.folder = ?");
        params.push(SqlValue::Text(folder.to_string()));
    }

    if let Some(tag) = filter.tag.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        clauses.push(
            "EXISTS (SELECT 1 FROM profile_tags pt WHERE pt.profile_id = p.id AND pt.tag = ?)",
        );
        params.push(SqlValue::Text(tag.to_string()));
    }

    if let Some(browser) = filter.browser {
        clauses.push("p.target_browser = ?");
        params.push(SqlValue::Text(browser.as_str().to_string()));
    }

    if let Some(os) = filter.os {
        clauses.push("p.target_os = ?");
        params.push(SqlValue::Text(os.as_str().to_string()));
    }

    if let Some(protocol) = filter.proxy_protocol {
        clauses.push("p.proxy_protocol = ?");
        params.push(SqlValue::Text(protocol.as_str().to_string()));
    }

    if !clauses.is_empty() {
        sql.push_str(" WHERE ");
        sql.push_str(&clauses.join(" AND "));
    }
}

fn sort_clause(sort: ProfileSort) -> &'static str {
    match sort {
        ProfileSort::Recent => {
            " ORDER BY COALESCE(p.last_launched_at, p.updated_at) DESC, p.updated_at DESC, p.name ASC"
        }
        ProfileSort::NameAsc => " ORDER BY p.name COLLATE NOCASE ASC, p.id ASC",
        ProfileSort::NameDesc => " ORDER BY p.name COLLATE NOCASE DESC, p.id ASC",
    }
}

fn escape_like(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        if matches!(ch, '\\' | '%' | '_') {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

fn usize_to_i64(value: usize) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

pub fn engine_to_str(engine: EnginePreference) -> &'static str {
    match engine {
        EnginePreference::Auto => "Auto",
        EnginePreference::Chromium => "Chromium",
        EnginePreference::Firefox => "Firefox",
    }
}

pub fn str_to_engine(raw: &str) -> Option<EnginePreference> {
    match raw {
        "Auto" => Some(EnginePreference::Auto),
        "Chromium" => Some(EnginePreference::Chromium),
        "Firefox" => Some(EnginePreference::Firefox),
        _ => None,
    }
}

pub fn str_to_browser(raw: &str) -> Option<TargetBrowser> {
    match raw {
        "Chrome" => Some(TargetBrowser::Chrome),
        "Safari" => Some(TargetBrowser::Safari),
        "Edge" => Some(TargetBrowser::Edge),
        "Firefox" => Some(TargetBrowser::Firefox),
        _ => None,
    }
}

pub fn str_to_os(raw: &str) -> Option<TargetOs> {
    match raw {
        "macOS" | "MacOs" => Some(TargetOs::MacOs),
        "Windows" => Some(TargetOs::Windows),
        "Linux" => Some(TargetOs::Linux),
        _ => None,
    }
}

pub fn str_to_proxy_protocol(raw: &str) -> Option<ProxyProtocol> {
    match raw {
        "Direct" => Some(ProxyProtocol::Direct),
        "Http" => Some(ProxyProtocol::Http),
        "Https" => Some(ProxyProtocol::Https),
        "Socks5" => Some(ProxyProtocol::Socks5),
        _ => None,
    }
}
