use crate::VaultEntry;
use std::net::IpAddr;
use url::Url;

const TWO_PART_TLDS: &[&str] = &[
    "co.uk", "org.uk", "ac.uk", "com.au", "net.au", "org.au", "co.jp", "ne.jp", "or.jp",
    "com.br", "com.mx", "com.cn", "com.tr", "co.in", "co.nz", "co.za", "com.ua", "com.ru",
];

pub fn extract_host(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let parsed = Url::parse(trimmed)
        .or_else(|_| Url::parse(&format!("https://{trimmed}")))
        .ok()?;
    parsed.host_str().map(|h| h.trim_end_matches('.').to_ascii_lowercase())
}

pub fn registrable_domain(host: &str) -> String {
    let lower = host.trim_end_matches('.').to_ascii_lowercase();
    if lower == "localhost" || lower.parse::<IpAddr>().is_ok() {
        return lower;
    }
    let labels: Vec<&str> = lower.split('.').filter(|s| !s.is_empty()).collect();
    if labels.len() <= 2 {
        return lower;
    }
    let tail2 = format!("{}.{}", labels[labels.len() - 2], labels[labels.len() - 1]);
    if TWO_PART_TLDS.contains(&tail2.as_str()) && labels.len() >= 3 {
        return format!("{}.{tail2}", labels[labels.len() - 3]);
    }
    tail2
}

pub fn rank_matching_entries(
    entries: &[VaultEntry],
    target_url: &str,
    profile_id: Option<&str>,
) -> Vec<VaultEntry> {
    let Some(target_host) = extract_host(target_url) else {
        return Vec::new();
    };
    let target_domain = registrable_domain(&target_host);
    let wanted_profile = profile_id.map(str::trim).filter(|s| !s.is_empty());

    let mut scored: Vec<(u8, &VaultEntry)> = Vec::new();
    for entry in entries {
        let Some(entry_host) = extract_host(&entry.url) else {
            continue;
        };
        let host_rank = if entry_host == target_host {
            0u8
        } else if is_domain_match(&target_host, &target_domain, &entry_host) {
            1u8
        } else {
            continue;
        };

        let profile_rank = match (wanted_profile, entry.profile_id.as_deref()) {
            (Some(wanted), Some(ep)) if ep == wanted => 0u8,
            (Some(_), None) => 1u8,
            (Some(_), Some(_)) => continue,
            (None, None) => 0u8,
            (None, Some(_)) => 1u8,
        };

        scored.push((profile_rank * 2 + host_rank, entry));
    }

    scored.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| b.1.updated_at.cmp(&a.1.updated_at))
            .then_with(|| a.1.title.cmp(&b.1.title))
    });
    scored.into_iter().map(|(_, e)| e.clone()).collect()
}

fn is_domain_match(target_host: &str, target_domain: &str, entry_host: &str) -> bool {
    if target_host == "localhost"
        || entry_host == "localhost"
        || target_host.parse::<IpAddr>().is_ok()
        || entry_host.parse::<IpAddr>().is_ok()
    {
        return false;
    }
    registrable_domain(entry_host) == target_domain
}
