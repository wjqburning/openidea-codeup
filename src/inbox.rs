//! Each inbox advances the server page independently of locally filtered rows.
use crate::{
    ResultOf,
    api::{Api, PAGE},
    model::{Filter, ListQuery, ListState, Mr},
    tr,
};
use openidea_plugin::{LogLevel, host};
use std::collections::HashSet;

// Reserve space for a diagnostic and a locally created MR in the review snapshot.
const MAX_REQUESTS: usize = 20_000 - 2;

pub struct RequestList {
    pub query: ListQuery,
    pub rows: Vec<Mr>,
    pub more: bool,
    pub scanned: usize,
    pub counts: [Option<usize>; 4],
    pub count_error: Option<String>,
    page: usize,
    previous: Option<(u64, u64)>,
}

fn status_key(api: &Api, scope: Filter) -> Option<String> {
    let list = match scope {
        Filter::Mine => "mine",
        Filter::All => "all",
        Filter::Pending => return None,
    };
    let identity = serde_json::json!([api.org, api.uid, api.repo]);
    Some(format!("inbox.status.v1.{list}.{identity}"))
}

impl RequestList {
    pub fn restore(api: &Api, scope: Filter) -> ResultOf<Self> {
        let mut query = ListQuery::opened(scope);
        if let Some(key) = status_key(api, scope) {
            match host::storage::get(&key) {
                Ok(Some(value)) => {
                    if let Some(state) = ListState::OPTIONS.into_iter().find(|s| s.key() == value) {
                        query.state = state;
                    } else {
                        host::log(LogLevel::Warn, "Unknown saved Codeup list status");
                    }
                }
                Ok(None) => {}
                Err(e) => host::log(
                    LogLevel::Warn,
                    &format!("Cannot restore Codeup list status: {e}"),
                ),
            }
        }
        Self::fetch(api, query)
    }

    pub fn apply(&mut self, api: &Api, query: ListQuery) -> ResultOf<()> {
        let next = Self::fetch(api, query)?;
        if self.query.state != next.query.state
            && let Some(key) = status_key(api, next.query.scope)
            && let Err(e) = host::storage::set(&key, next.query.state.key())
        {
            host::log(
                LogLevel::Warn,
                &format!("Cannot save Codeup list status: {e}"),
            );
        }
        *self = next;
        Ok(())
    }

    pub fn fetch(api: &Api, query: ListQuery) -> ResultOf<Self> {
        let mut list = Self {
            query,
            rows: vec![],
            more: true,
            scanned: 0,
            counts: [None; 4],
            count_error: None,
            page: 0,
            previous: None,
        };
        // Keep the host task open across all pages and count requests for the longer I/O budget.
        let _task = host::begin_task(tr("Load merge requests", "加载合并请求"), false);
        list.append_page(api)?;
        if let Err(error) = list.fill_counts(api) {
            // Status badges are independent of a successful list request.
            list.count_error = Some(error);
        }
        Ok(list)
    }

    pub fn can_load_more(&self) -> bool {
        self.more && self.scanned.max(self.rows.len()) + PAGE <= MAX_REQUESTS
    }

    pub fn invalidate_counts(&mut self) {
        self.counts = [None; 4];
        if !self.more {
            self.counts[self.query.state as usize] = Some(self.rows.len());
        }
    }

    pub fn include_matching(&mut self, mr: &Mr, uid: &str) {
        if self.query.matches(mr, uid)
            && !self.rows.iter().any(|row| row.identity() == mr.identity())
        {
            self.rows.insert(0, mr.clone());
            self.invalidate_counts();
        }
    }

    pub fn update_row(&mut self, mut detail: Mr, uid: &str) {
        let Some(index) = self
            .rows
            .iter()
            .position(|mr| mr.identity() == detail.identity())
        else {
            return;
        };
        let previous = &mut self.rows[index];
        if detail.state().is_none() {
            detail.status = previous.state().map(str::to_owned);
        }
        if detail.labels.is_none() {
            detail.labels = previous.labels.take();
        }
        if !self.query.matches(&detail, uid) {
            self.rows.remove(index);
            self.invalidate_counts();
        } else {
            let changed = ListState::of(previous) != ListState::of(&detail);
            *previous = detail;
            if changed {
                self.invalidate_counts();
            }
        }
    }

    fn fill_counts(&mut self, api: &Api) -> ResultOf<()> {
        if self.query.local_filter()
            || self.more && self.counts[self.query.state as usize].is_none()
        {
            return Ok(());
        }
        if self.query.state == ListState::All && !self.more {
            let mut counts = [Some(0); 4];
            for mr in &self.rows {
                let Some(state) = ListState::of(mr) else {
                    return Ok(());
                };
                counts[state as usize] = counts[state as usize].map(|n| n + 1);
            }
            counts[ListState::All as usize] = Some(self.rows.len());
            self.counts = counts;
            return Ok(());
        }
        // Use the selected page total and query only the missing categories.
        for state in [ListState::Opened, ListState::Merged, ListState::Closed] {
            if self.counts[state as usize].is_none() {
                let total = api.state_total(&self.query, state)?;
                self.counts[state as usize] = total;
                if total.is_none() {
                    return Ok(());
                }
            }
        }
        if let [Some(opened), Some(merged), Some(closed), None] = self.counts {
            self.counts[ListState::All as usize] = opened
                .checked_add(merged)
                .and_then(|n| n.checked_add(closed));
        }
        Ok(())
    }

    pub fn load_more(&mut self, api: &Api) -> ResultOf<()> {
        if !self.can_load_more() {
            return Ok(());
        }
        let _task = host::begin_task(tr("Load more merge requests", "加载更多合并请求"), false);
        self.append_page(api)
    }

    fn append_page(&mut self, api: &Api) -> ResultOf<()> {
        let mut page = api.list(&self.query, self.page + 1)?;
        // A new update can move the same MR across page boundaries.
        let mut seen: HashSet<_> = self.rows.iter().map(Mr::identity).collect();
        let filtered_empty = page.rows.is_empty();
        page.rows.retain(|m| seen.insert(m.identity()));
        if page.more && (page.last == self.previous || !filtered_empty && page.rows.is_empty()) {
            return Err(tr(
                "Codeup repeated a page. Refresh the list.",
                "云效返回了重复页，请刷新列表。",
            )
            .into());
        }
        self.rows.extend(page.rows);
        self.page += 1;
        self.previous = page.last;
        self.scanned += page.scanned;
        self.more = page.more;
        self.counts[self.query.state as usize] = if !page.more {
            Some(self.rows.len())
        } else if !self.query.local_filter() {
            page.total
        } else {
            None
        };
        Ok(())
    }
}
