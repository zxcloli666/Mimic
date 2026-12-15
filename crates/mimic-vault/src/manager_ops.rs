use crate::manager::{normalize_entry, persist_locked, refresh_if_modified};
use crate::url_match::extract_host;
use crate::{VaultEntry, VaultError, VaultManager};

impl VaultManager {
    pub fn search_entries(
        &self,
        query: Option<&str>,
        profile_id: Option<&str>,
    ) -> Result<Vec<VaultEntry>, VaultError> {
        let mut guard = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
        let state = guard.as_mut().ok_or(VaultError::Locked)?;
        refresh_if_modified(&self.inner.path, state)?;

        let wanted_profile = profile_id.map(str::trim).filter(|s| !s.is_empty());
        let needle = query
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty());

        let mut scored: Vec<(u8, VaultEntry)> = Vec::new();
        for entry in &state.entries {
            let rank = match (wanted_profile, entry.profile_id.as_deref()) {
                (Some(wanted), Some(ep)) if ep == wanted => 0u8,
                (Some(_), None) => 1u8,
                (Some(_), Some(_)) => continue,
                (None, None) => 0u8,
                (None, Some(_)) => 1u8,
            };

            if let Some(q) = needle.as_deref() {
                let matched = entry.title.to_lowercase().contains(q)
                    || entry.url.to_lowercase().contains(q)
                    || entry.username.to_lowercase().contains(q)
                    || entry.notes.to_lowercase().contains(q);
                if !matched {
                    continue;
                }
            }
            scored.push((rank, entry.clone()));
        }

        scored.sort_by(|a, b| {
            a.0.cmp(&b.0)
                .then_with(|| b.1.updated_at.cmp(&a.1.updated_at))
                .then_with(|| a.1.title.cmp(&b.1.title))
        });
        Ok(scored.into_iter().map(|(_, e)| e).collect())
    }

    pub fn upsert_entry(&self, entry: VaultEntry) -> Result<(VaultEntry, bool), VaultError> {
        let mut guard = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
        let state = guard.as_mut().ok_or(VaultError::Locked)?;
        refresh_if_modified(&self.inner.path, state)?;

        let explicit_id = !entry.id.trim().is_empty();
        let raw_title_empty = entry.title.trim().is_empty();
        let mut normalized = normalize_entry(entry);

        if explicit_id {
            if let Some(pos) = state.entries.iter().position(|e| e.id == normalized.id) {
                if normalized.notes.is_empty() {
                    normalized.notes = state.entries[pos].notes.clone();
                }
                if raw_title_empty && !state.entries[pos].title.is_empty() {
                    normalized.title = state.entries[pos].title.clone();
                }
                state.entries[pos] = normalized.clone();
                persist_locked(&self.inner.path, state)?;
                return Ok((normalized, true));
            }
            state.entries.push(normalized.clone());
            persist_locked(&self.inner.path, state)?;
            return Ok((normalized, false));
        }

        let new_host = extract_host(&normalized.url);
        let existing_pos = state.entries.iter().position(|e| {
            e.profile_id == normalized.profile_id
                && e.username == normalized.username
                && same_host_or_url(new_host.as_deref(), &normalized.url, &e.url)
        });

        if let Some(pos) = existing_pos {
            let prev = &state.entries[pos];
            normalized.id = prev.id.clone();
            if normalized.notes.is_empty() {
                normalized.notes = prev.notes.clone();
            }
            if raw_title_empty && !prev.title.is_empty() {
                normalized.title = prev.title.clone();
            }
            if normalized.url.is_empty() {
                normalized.url = prev.url.clone();
            }
            state.entries[pos] = normalized.clone();
            persist_locked(&self.inner.path, state)?;
            return Ok((normalized, true));
        }

        state.entries.push(normalized.clone());
        persist_locked(&self.inner.path, state)?;
        Ok((normalized, false))
    }
}

fn same_host_or_url(new_host: Option<&str>, new_url: &str, existing_url: &str) -> bool {
    match (new_host, extract_host(existing_url)) {
        (Some(nh), Some(eh)) => nh == eh,
        _ => !new_url.is_empty() && existing_url.eq_ignore_ascii_case(new_url),
    }
}
