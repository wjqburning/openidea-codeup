//! Each inbox advances the server page independently of locally filtered rows.
use crate::{
    ResultOf,
    api::{Api, PAGE},
    model::{Filter, ListQuery, ListState, Mr},
    tr,
};
use openidea_plugin::{LogLevel, host};
use std::{
    collections::HashSet,
    time::{Duration, Instant},
};

pub(crate) const FRESH_FOR: Duration = Duration::from_secs(60);

// Reserve space for a diagnostic and a locally created MR in the review snapshot.
const MAX_REQUESTS: usize = 20_000 - 2;

fn next_ticket() -> u32 {
    thread_local! {
        static NEXT: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    }
    NEXT.with(|next| {
        next.set(next.get().wrapping_add(1));
        next.get()
    })
}

pub struct RequestList {
    pub id: u32,
    pub query: ListQuery,
    pub rows: Vec<Mr>,
    pub more: bool,
    pub scanned: usize,
    pub counts: [Option<usize>; 4],
    pub count_error: Option<String>,
    pub count_ticket: Option<u32>,
    loaded_at: Instant,
    // A retained badge can remain visible without being eligible for reuse.
    observed: [Option<Instant>; 4],
    page: usize,
    previous: Option<(u64, u64)>,
}

fn status_key(api: &Api, scope: Filter) -> Option<String> {
    let list = match scope {
        Filter::Mine => "mine",
        Filter::All => "all",
        Filter::Pending => return None,
    };
    let identity = match api.checkout_id() {
        Some(id) => serde_json::json!([api.org, api.uid, api.repo, id]),
        None => serde_json::json!([api.org, api.uid, api.repo]),
    };
    Some(format!("inbox.status.v1.{list}.{identity}"))
}

impl RequestList {
    #[cfg(test)]
    pub fn restore(api: &Api, scope: Filter) -> ResultOf<Self> {
        Self::fetch(api, Self::restored_query(api, scope))
    }

    pub fn restored_query(api: &Api, scope: Filter) -> ListQuery {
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
        query
    }

    pub fn apply(&mut self, api: &Api, query: ListQuery) -> ResultOf<()> {
        let next = Self::fetch(api, query)?;
        self.replace(api, next);
        Ok(())
    }

    pub fn same_filters(&self, query: &ListQuery) -> bool {
        self.query
            == ListQuery {
                state: self.query.state,
                ..query.clone()
            }
    }

    pub fn replace(&mut self, api: &Api, next: Self) -> Self {
        if self.query.scope == next.query.scope
            && self.query.state != next.query.state
            && let Some(key) = status_key(api, next.query.scope)
            && let Err(e) = host::storage::set(&key, next.query.state.key())
        {
            host::log(
                LogLevel::Warn,
                &format!("Cannot save Codeup list status: {e}"),
            );
        }
        let previous = std::mem::replace(self, next);
        if self.same_filters(&previous.query) {
            if self.query.state != previous.query.state && !self.expired() {
                self.reuse_counts(&previous);
            }
            self.keep_pending_counts(previous.counts);
        }
        previous
    }

    pub(crate) fn empty(query: ListQuery) -> Self {
        Self {
            id: next_ticket(),
            query,
            rows: vec![],
            more: true,
            scanned: 0,
            counts: [None; 4],
            count_error: None,
            count_ticket: None,
            loaded_at: Instant::now(),
            observed: [None; 4],
            page: 0,
            previous: None,
        }
    }

    pub async fn read(api: &Api, io: &crate::reads::Read, query: ListQuery) -> ResultOf<Self> {
        let mut list = Self::empty(query);
        list.append(api.read_list(io, &list.query, 1).await?)?;
        list.complete();
        Ok(list)
    }

    // Public lists support a target filter but no source filter. Never infer
    // uniqueness (or absence) from the first few pages of a large repository.
    pub(crate) async fn branch_matches(
        api: &Api,
        io: &crate::reads::Read,
        source: &str,
        target: Option<&str>,
    ) -> ResultOf<Self> {
        let query = ListQuery {
            source: Some(source.into()),
            target: target.map(str::to_owned),
            ..ListQuery::opened(Filter::All)
        };
        let mut result = Self::read(api, io, query).await?;
        while result.can_load_more()
            && result.next_page() <= 5
            && (target.is_none() || result.rows.is_empty())
        {
            result.append(api.read_list(io, &result.query, result.next_page()).await?)?;
        }
        Ok(result)
    }

    pub fn fetch(api: &Api, query: ListQuery) -> ResultOf<Self> {
        let _task = api.task(tr("Load merge requests", "加载合并请求"));
        crate::reads::immediate(Self::read(api, &crate::reads::Read::Inline, query))
    }

    fn complete(&mut self) {
        self.loaded_at = Instant::now();
        self.prepare_counts();
    }

    pub(crate) fn expired(&self) -> bool {
        self.loaded_at.elapsed() >= FRESH_FOR
    }

    pub fn revalidation(&self) -> Option<Self> {
        self.expired().then(|| Self::empty(self.query.clone()))
    }

    // One page per invocation. Keep the visible snapshot intact until all
    // previously loaded pages have been refreshed successfully.
    #[cfg(test)]
    pub fn refresh_page(&mut self, api: &Api, current: &Self) -> ResultOf<bool> {
        self.finish_refresh(api.list(&self.query, self.next_page())?, current)
    }

    pub fn next_page(&self) -> usize {
        self.page + 1
    }

    pub fn finish_refresh(
        &mut self,
        page: crate::api::RequestPage,
        current: &Self,
    ) -> ResultOf<bool> {
        self.append(page)?;
        if self.page < current.page && self.can_load_more() {
            return Ok(false);
        }
        self.complete();
        self.id = current.id;
        self.keep_pending_counts(current.counts);
        Ok(true)
    }

    pub fn can_load_more(&self) -> bool {
        self.more && self.scanned.max(self.rows.len()) + PAGE <= MAX_REQUESTS
    }

    fn keep_pending_counts(&mut self, previous: [Option<usize>; 4]) {
        if self.count_ticket.is_none() {
            return;
        }
        for (count, old) in self.counts.iter_mut().zip(previous) {
            *count = count.or(old);
        }
    }

    fn reuse_counts(&mut self, previous: &Self) {
        if self.query.local_filter() || self.count_ticket.is_none() {
            return;
        }
        // A changed total invalidates the previous snapshot as a whole.
        for i in 0..4 {
            if self.observed[i].is_some()
                && previous.observed[i].is_some()
                && self.counts[i] != previous.counts[i]
            {
                return;
            }
        }
        for i in 0..4 {
            if let Some(at) = previous.observed[i]
                && at.elapsed() < FRESH_FOR
                && self.observed[i].is_none()
            {
                self.observed[i] = Some(at);
                self.counts[i] = previous.counts[i];
            }
        }
        self.sum_counts();
        if self.observed.iter().all(Option::is_some) {
            self.count_ticket = None;
        }
    }

    pub fn invalidate_other_counts(&mut self) {
        if self.query.state == ListState::All || self.query.local_filter() {
            return;
        }
        let selected = self.query.state as usize;
        for (i, at) in self.observed.iter_mut().enumerate() {
            if i != selected {
                *at = None;
            }
        }
        if self.observed[selected].is_some() {
            self.count_ticket = Some(next_ticket());
        }
    }

    fn invalidate_counts(&mut self) {
        let previous = self.counts;
        self.counts = [None; 4];
        if !self.more {
            self.counts[self.query.state as usize] = Some(self.rows.len());
        }
        self.prepare_counts();
        self.keep_pending_counts(previous);
    }

    pub fn include_matching(&mut self, mr: &Mr, uid: &str) {
        if self.query.matches(mr, uid)
            && !self.rows.iter().any(|row| row.identity() == mr.identity())
        {
            self.rows.insert(0, mr.clone());
            self.invalidate_counts();
        }
    }

    /// Return true when only Codeup can decide whether the updated MR belongs here.
    pub fn sync_detail(&mut self, previous: &Mr, detail: &Mr, uid: &str) -> bool {
        if ListState::of(previous) != ListState::of(detail)
            || (detail.labels.is_some()
                && self.query.matches_labels(previous) != self.query.matches_labels(detail))
        {
            self.invalidate_other_counts();
        }
        self.update_row(detail, uid);
        let query = &self.query;
        if !query.matches_basic(detail, uid) || !query.matches_kind(detail) {
            return false;
        }
        if !query.labels.is_empty() && detail.labels.is_none() {
            return !query.matches_basic(previous, uid)
                || !query.matches_kind(previous)
                || (!query.search.is_empty() && previous.title != detail.title);
        }
        let entered = !query.matches(previous, uid);
        if !query.search.is_empty() {
            return query.matches(detail, uid) && (entered || previous.title != detail.title);
        }
        if entered {
            self.include_matching(detail, uid);
        }
        false
    }

    fn update_row(&mut self, detail: &Mr, uid: &str) {
        let Some(index) = self
            .rows
            .iter()
            .position(|mr| mr.identity() == detail.identity())
        else {
            return;
        };
        let mut detail = detail.clone();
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

    fn prepare_counts(&mut self) {
        self.count_ticket = None;
        self.count_error = None;
        self.observed = self.counts.map(|count| count.map(|_| Instant::now()));
        if self.query.local_filter()
            || self.more && self.counts[self.query.state as usize].is_none()
        {
            return;
        }
        if self.query.state == ListState::All && !self.more {
            let mut counts = [Some(0); 4];
            for mr in &self.rows {
                let Some(state) = ListState::of(mr) else {
                    return;
                };
                counts[state as usize] = counts[state as usize].map(|n| n + 1);
            }
            counts[ListState::All as usize] = Some(self.rows.len());
            self.counts = counts;
            self.observed = [Some(Instant::now()); 4];
            return;
        }
        // A late badge request must never query a replacement list.
        self.count_ticket = Some(next_ticket());
    }

    #[cfg(test)]
    pub fn finish_counts(&mut self, api: &Api, ticket: u32) -> bool {
        if self.count_ticket != Some(ticket) {
            return false;
        }
        let task = (!api.demo())
            .then(|| host::begin_task(tr("Count merge requests", "统计合并请求"), true));
        while let Some(state) = self.missing_count() {
            let total = if task.as_ref().is_some_and(|t| t.is_cancelled()) {
                Err(tr("Count cancelled", "已取消统计").into())
            } else {
                api.state_total(&self.query, state)
            };
            self.record_total(state, total);
            if self.count_ticket.is_none() {
                break;
            }
        }
        self.count_ticket = None;
        true
    }

    pub fn missing_count(&self) -> Option<ListState> {
        [ListState::Opened, ListState::Merged, ListState::Closed]
            .into_iter()
            .find(|state| self.observed[*state as usize].is_none())
    }

    pub fn record_total(&mut self, state: ListState, total: ResultOf<Option<usize>>) {
        self.count_error = None;
        match total {
            Ok(Some(n)) => {
                self.counts[state as usize] = Some(n);
                self.observed[state as usize] = Some(Instant::now());
                if self.missing_count().is_some() {
                    return;
                }
                self.sum_counts();
            }
            result => {
                self.count_error = result.err();
                for (count, at) in self.counts.iter_mut().zip(self.observed) {
                    if at.is_none() {
                        *count = None;
                    }
                }
            }
        }
        self.count_ticket = None;
    }

    fn sum_counts(&mut self) {
        if let [Some(opened), Some(merged), Some(closed), _] = self.counts
            && let [Some(a), Some(b), Some(c), None] = self.observed
            && let Some(sum) = opened
                .checked_add(merged)
                .and_then(|n| n.checked_add(closed))
        {
            self.counts[ListState::All as usize] = Some(sum);
            self.observed[ListState::All as usize] = Some(a.min(b).min(c));
        }
    }

    #[cfg(test)]
    pub fn load_more(&mut self, api: &Api) -> ResultOf<()> {
        if !self.can_load_more() {
            return Ok(());
        }
        let _task = api.task(tr("Load more merge requests", "加载更多合并请求"));
        self.append(api.list(&self.query, self.next_page())?)
    }

    pub fn append(&mut self, mut page: crate::api::RequestPage) -> ResultOf<()> {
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
        if self.page == 1 && !self.query.local_filter() {
            self.counts = page.totals;
        }
        let selected = self.query.state as usize;
        self.counts[selected] = if !page.more {
            Some(self.rows.len())
        } else if !self.query.local_filter() {
            page.totals[selected]
        } else {
            None
        };
        self.observed[selected] = self.counts[selected].map(|_| Instant::now());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{sample, tests::wire};
    use openidea_plugin::HttpResponse;

    #[test]
    fn background_page_uses_the_same_query_and_only_replaces_a_complete_snapshot() {
        let (host, api) = wire();
        let mut current = RequestList::fetch(&api, ListQuery::default()).unwrap();
        let url = host.requests().last().unwrap().url.clone();
        current.loaded_at -= FRESH_FOR;
        current.rows[0].title = "cached".into();
        let mut next = current.revalidation().unwrap();
        let page = {
            use crate::reads::{Read, poll};
            let io = Read::deferred("page".into());
            let mut read = std::pin::pin!(api.read_list(&io, &next.query, next.next_page()));
            assert!(poll(read.as_mut()).is_pending());
            assert_eq!(host.requests().last().unwrap().url, url);
            assert_eq!(host.finish_fetches().len(), 1);
            let std::task::Poll::Ready(Ok(page)) = poll(read) else {
                panic!("page not ready")
            };
            page
        };
        assert!(next.finish_refresh(page, &current).unwrap());
        assert_eq!(current.rows[0].title, "cached");
        assert_ne!(next.rows[0].title, "cached");
        assert_eq!(next.id, current.id);
    }

    #[test]
    fn stale_pages_are_replaced_as_one_snapshot_and_keep_the_list_identity() {
        let (host, api) = wire();
        host.on_fetch(|req| {
            let mut rows = sample::response("/changeRequests?state=merged", None).unwrap();
            if req.url.contains("?page=2&") {
                rows[0]["localId"] = 99.into();
            }
            Ok(HttpResponse {
                status: 200,
                headers: vec![("X-Total".into(), "21".into())],
                body: serde_json::to_vec(&rows).unwrap(),
            })
        });
        let mut list = RequestList::fetch(
            &api,
            ListQuery {
                state: ListState::Merged,
                ..Default::default()
            },
        )
        .unwrap();
        list.load_more(&api).unwrap();
        assert!(list.revalidation().is_none());
        list.loaded_at -= FRESH_FOR;
        list.rows[0].title = "cached".into();
        let mut next = list.revalidation().unwrap();
        assert_ne!(next.id, list.id);
        assert!(!next.refresh_page(&api, &list).unwrap());
        assert_eq!(list.rows[0].title, "cached");
        assert!(next.refresh_page(&api, &list).unwrap());
        assert_eq!(next.id, list.id);
        assert_ne!(next.rows[0].title, "cached");
        assert_eq!(next.rows.last().unwrap().local_id, 99);
        assert!(next.revalidation().is_none());
        host.set_call_budget(Some(0), 60000);
        assert!(
            list.revalidation()
                .unwrap()
                .refresh_page(&api, &list)
                .is_err()
        );
        assert_eq!(list.rows[0].title, "cached");
        assert_eq!(list.rows.len(), 2);
    }

    #[test]
    fn state_lookup_totals_do_not_need_another_badge_request() {
        let (host, api) = wire();
        host.on_fetch(|req| {
            let (rows, total) =
                if req.url.contains("state=opened") || req.url.contains("state=closed") {
                    (serde_json::json!([]), 0)
                } else {
                    let mut rows = sample::response("/changeRequests?state=merged", None).unwrap();
                    rows[0]["status"] = serde_json::Value::Null;
                    rows[0]["mergedRevision"] = serde_json::Value::Null;
                    (rows, 30)
                };
            Ok(HttpResponse {
                status: 200,
                headers: vec![("X-Total".into(), total.to_string())],
                body: serde_json::to_vec(&rows).unwrap(),
            })
        });
        let mut list = RequestList::fetch(&api, ListQuery::default()).unwrap();
        assert_eq!(list.counts, [Some(0), None, Some(0), Some(30)]);
        let before = host.requests().len();
        assert!(list.finish_counts(&api, list.count_ticket.unwrap()));
        assert_eq!(host.requests().len(), before + 1);
        assert!(host.requests().last().unwrap().url.contains("state=merged"));
        assert_eq!(list.counts, [Some(0), Some(30), Some(0), Some(30)]);
    }
}
