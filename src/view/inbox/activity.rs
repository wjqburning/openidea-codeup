//! Device-local inbox preferences. Never send reading history to Codeup.
use super::*;
use crate::model::ListState;
use openidea_plugin::LogLevel;
use std::collections::HashMap;

fn storage_key(api: &Api, name: &str) -> String {
    let scope = (&api.org, &api.uid, api.repo, api.checkout_id());
    format!(
        "inbox.{name}.v1.{:x}",
        Sha256::digest(serde_json::to_vec(&scope).unwrap())
    )
}

fn load<T: serde::de::DeserializeOwned + Default>(key: &str) -> ResultOf<T> {
    match host::storage::get(key).map_err(|e| e.to_string())? {
        Some(value) => serde_json::from_str(&value).map_err(|e| e.to_string()),
        None => Ok(T::default()),
    }
}

fn save(key: &str, value: &impl Serialize) -> ResultOf<()> {
    let data = serde_json::to_string(value).map_err(|e| e.to_string())?;
    host::storage::set(key, &data).map_err(|e| e.to_string())
}

fn warn(e: String) {
    host::log(LogLevel::Warn, &format!("Codeup inbox preferences: {e}"));
}

impl Inbox {
    fn history(&self) -> ResultOf<Vec<ListQuery>> {
        load(&storage_key(&self.api, "history"))
    }

    pub(super) fn remember(&self) {
        let query = &self.list.query;
        if self.list.same_filters(&ListQuery::opened(query.scope)) {
            return;
        }
        let result = self.history().and_then(|mut recent| {
            if recent.first() == Some(query) {
                return Ok(());
            }
            recent.retain(|q| q != query);
            recent.insert(0, query.clone());
            recent.truncate(10);
            save(&storage_key(&self.api, "history"), &recent)
        });
        if let Err(e) = result {
            warn(e);
        }
    }

    pub(super) fn recall(&self, tag: &str) -> ResultOf<ListQuery> {
        let query = self
            .history()?
            .into_iter()
            .find(|q| Resume::tag(&self.session, q) == tag)
            .ok_or_else(crate::actions::stale)?;
        query.options.validate()?;
        Ok(query)
    }

    pub(super) fn clear_history(&self) -> ResultOf<()> {
        save(&storage_key(&self.api, "history"), &Vec::<ListQuery>::new())
    }

    pub(super) fn activity(&self, review: &mut Review) {
        match self.history() {
            Ok(history) => {
                for q in history {
                    let mut parts = vec![
                        scope_label(q.scope).to_owned(),
                        crate::filters::caption(q.state.key()).into(),
                    ];
                    if !q.search.is_empty() {
                        parts.push(q.search.clone());
                    }
                    if let Some(source) = &q.source {
                        parts.push(format!("{} {source}", tr("Source", "源分支")));
                    }
                    for (id, value) in q.fields() {
                        if let Some(value) = value {
                            parts.push(format!("{} {value}", crate::filters::caption(id)));
                        }
                    }
                    review.history.push(json!({
                        "tag": Resume::tag(&self.session, &q),
                        "label": parts.join(" · "),
                        "options": q.options,
                    }));
                }
            }
            Err(e) => warn(e),
        }
        match load::<Vec<(u64, Stamp)>>(&storage_key(&self.api, "read")) {
            Ok(entries) => {
                let read: HashMap<_, _> = entries.into_iter().collect();
                for mr in &self.list.rows {
                    if read.get(&mr.local_id).is_none_or(|stamp| stamp.changed(mr)) {
                        review.unread.push(mr_key(mr));
                    }
                }
            }
            Err(e) => warn(e),
        }
    }
}

// List and detail responses do not always include the same optional fields.
#[derive(Serialize, Deserialize, PartialEq)]
pub(super) struct Stamp {
    updated: Option<String>,
    pub(super) comments: Option<u64>,
    unresolved: Option<u64>,
    summary: String,
}

impl Stamp {
    pub(super) fn new(mr: &Mr) -> Self {
        let summary = (
            &mr.title,
            &mr.source_branch,
            &mr.target_branch,
            ListState::of(mr),
        );
        Self {
            updated: mr.update_time.as_ref().map(|t| {
                chrono::DateTime::parse_from_rfc3339(t)
                    .map(|d| d.timestamp_millis().to_string())
                    .unwrap_or_else(|_| t.clone())
            }),
            comments: mr.total_comment_count,
            unresolved: mr.un_resolved_comment_count,
            summary: format!(
                "{:x}",
                Sha256::digest(serde_json::to_vec(&summary).unwrap())
            ),
        }
    }

    pub(super) fn differs(&self, other: &Self) -> bool {
        self.summary != other.summary
            || self
                .updated
                .as_ref()
                .zip(other.updated.as_ref())
                .is_some_and(|(a, b)| a != b)
            || self
                .comments
                .zip(other.comments)
                .is_some_and(|(a, b)| a != b)
            || self
                .unresolved
                .zip(other.unresolved)
                .is_some_and(|(a, b)| a != b)
    }

    fn changed(&self, mr: &Mr) -> bool {
        self.differs(&Self::new(mr))
    }
}

pub(super) fn mark(api: &Api, mr: &Mr, read: bool) -> ResultOf<bool> {
    if mr.target_project_id != api.repo {
        return Err(crate::actions::stale());
    }
    let key = storage_key(api, "read");
    let mut entries: Vec<(u64, Stamp)> = load(&key)?;
    let stamp = Stamp::new(mr);
    if entries
        .iter()
        .find(|(n, _)| *n == mr.local_id)
        .map(|(_, s)| s)
        == read.then_some(&stamp)
    {
        return Ok(false);
    }
    entries.retain(|(n, _)| *n != mr.local_id);
    if read {
        entries.insert(0, (mr.local_id, stamp));
        entries.truncate(256);
    }
    save(&key, &entries)?;
    Ok(true)
}

pub(in crate::view) fn seen(api: &Api, mr: &Mr) -> bool {
    match mark(api, mr, true) {
        Ok(changed) => changed,
        Err(e) => {
            warn(e);
            false
        }
    }
}
