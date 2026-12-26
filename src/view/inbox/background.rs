//! Refresh cached pages and status totals without replacing a newer list.
use super::*;
use crate::reads::Read;
use navigation::edit;
use serde_json::Value;

impl Inbox {
    pub(super) fn tickets(&self) -> [Option<u32>; 2] {
        let refresh = self.refreshing.as_ref().map(|r| r.id);
        let counts = self
            .list
            .count_ticket
            .filter(|_| refresh.is_none() && self.connection_error.is_none());
        [counts, refresh]
    }

    pub(super) fn accepts(&self, action: &Action) -> bool {
        let [counts, refresh] = self.tickets();
        match action {
            Action::Counts(ticket) => counts == Some(*ticket),
            Action::Revalidate(ticket) => refresh == Some(*ticket),
            _ => false,
        }
    }
}

pub(super) async fn load(key: &PaneId, io: &Read, action: Action) -> ResultOf<Value> {
    let api = edit(key, |i| Ok(i.api.clone()))?;
    if let Action::Revalidate(ticket) = action {
        let (query, page) = edit(key, |i| {
            let next = i.refreshing.as_ref().ok_or_else(crate::actions::stale)?;
            Ok((next.query.clone(), next.next_page()))
        })?;
        let current = || {
            edit(key, |i| {
                Ok(i.refreshing
                    .as_ref()
                    .is_some_and(|r| r.id == ticket && r.next_page() == page))
            })
        };
        let failed = |error| {
            Owner::Inbox(key.clone()).cancel(&[
                Lane::Monitor,
                Lane::Association,
                Lane::WarmPage,
                Lane::WarmDetail,
                Lane::Picker,
                Lane::Worktree,
            ]);
            navigation::disconnect(key, Some(error))?;
            let state = key.state().ok_or_else(crate::actions::stale)?;
            Ok(json!({"review":snapshot(&state)}))
        };
        if page == 1 {
            let identity = api.verify_list_account(io).await;
            if !current()? {
                return Ok(Value::Null);
            }
            if let Err(error) = identity {
                return failed(error.into());
            }
        }
        let result = api.read_list(io, &query, page).await;
        if !current()? {
            return Ok(Value::Null);
        }
        let rows = match result {
            Ok(rows) => rows,
            Err(error) => return failed(error),
        };
        return edit(key, |i| {
            let next = i.refreshing.as_mut().ok_or_else(crate::actions::stale)?;
            let result = next.finish_refresh(rows, &i.list);
            if matches!(result, Ok(true)) {
                // A refresh keeps the list id for scroll restoration. Old
                // preloads and branch checks must not repopulate its caches.
                Owner::Inbox(key.clone()).cancel(&[
                    Lane::Association,
                    Lane::Monitor,
                    Lane::WarmPage,
                    Lane::WarmDetail,
                ]);
            }
            i.finish_revalidation(result)
        });
    }

    let task = if api.demo() {
        None
    } else {
        io.task(tr("Count merge requests", "统计合并请求"))?
    };
    loop {
        let Some((query, state)) = edit(key, |i| {
            Ok(i.list.missing_count().map(|s| (i.list.query.clone(), s)))
        })?
        else {
            return edit(key, |i| {
                i.list.count_ticket = None;
                Ok(i.badges())
            });
        };
        let mut result = api.read_state_total(io, &query, state).await;
        if task.as_ref().is_some_and(|t| t.is_cancelled()) {
            result = Err(tr("Count cancelled", "已取消统计").into());
        }
        if let Some(reply) = edit(key, |i| {
            if !i.accepts(&action) {
                return Ok(Some(Value::Null));
            }
            i.list.record_total(state, result);
            Ok(i.list.count_ticket.is_none().then(|| i.badges()))
        })? {
            return Ok(reply);
        }
    }
}

impl Inbox {
    fn badges(&self) -> Value {
        json!({"states":self.list.state_tabs(),"status":self.status()})
    }
}

use crate::{api::RequestPage, view::ReviewState};
use std::time::{Duration, Instant};

struct Speculative<T> {
    list: u32,
    epoch: u64,
    started: Instant,
    data: T,
}
impl<T> Speculative<T> {
    fn current(&self, list: u32) -> bool {
        self.list == list
            && self.epoch == Api::review_epoch()
            && self.started.elapsed() < Duration::from_secs(30)
    }
}

// Never publish speculative results to the regular cache or mark a row as read
// until the user selects the exact list snapshot they were fetched for.
struct Detail {
    shown: Mr,
    review: ReviewState,
}
#[derive(Default)]
pub(super) struct Preload {
    page: Option<Speculative<(usize, RequestPage)>>,
    detail: Option<Box<Speculative<Detail>>>,
}
impl Preload {
    pub(super) fn page(&mut self, list: u32, page: usize) -> Option<RequestPage> {
        let warm = self.page.take()?;
        (warm.current(list) && warm.data.0 == page).then_some(warm.data.1)
    }
    pub(super) fn detail(&mut self, api: &Api, list: u32, shown: &Mr) -> Option<Mr> {
        let warm = self.detail.take()?;
        if !warm.current(list) || warm.data.shown != *shown {
            return None;
        }
        let review = warm.data.review;
        api.remember_review(&review.mr, Some(&review.patches));
        Some(review.mr)
    }
}

pub(super) async fn preload(
    key: &PaneId,
    io: &Read,
    list: u32,
    row: Option<String>,
) -> ResultOf<Value> {
    let epoch = Api::review_epoch();
    let started = Instant::now();
    let eligible = |i: &Inbox| {
        i.active
            && !i.api.demo()
            && i.list.id == list
            && i.refreshing.is_none()
            && i.created_to_open.is_none()
            && i.error.is_none()
            && epoch == Api::review_epoch()
    };
    if let Some(row) = row {
        let candidate = |i: &Inbox| {
            if !eligible(i) || i.visible_requests.contains(&row) {
                return None;
            }
            let mr = i.current_row(&row).ok()?;
            if i.warm
                .detail
                .as_ref()
                .is_some_and(|w| w.current(list) && w.data.shown == *mr)
            {
                return None;
            }
            Some((i.api.clone(), mr.clone()))
        };
        let Some((api, mr)) = edit(key, |i| Ok(candidate(i)))? else {
            return Ok(Value::Null);
        };
        let detail = api.fetch_detail(io, &mr).await?;
        let patches = api.read_patches(io, &mr).await?;
        let review = ReviewState::complete_snapshot(&mr, detail, patches)?;
        edit(key, |i| {
            if candidate(i).is_some_and(|(other, current)| other.same_scope(&api) && current == mr)
            {
                i.warm.detail = Some(Box::new(Speculative {
                    list,
                    epoch,
                    started,
                    data: Detail { shown: mr, review },
                }));
            }
            Ok(())
        })?;
    } else {
        let Some((api, query, page)) = edit(key, |i| {
            // Review-type filters can fan out into one detail lookup per row.
            Ok((eligible(i)
                && i.list.can_load_more()
                && i.list.query.kinds.is_empty()
                && !i
                    .warm
                    .page
                    .as_ref()
                    .is_some_and(|w| w.current(list) && w.data.0 == i.list.next_page()))
            .then(|| (i.api.clone(), i.list.query.clone(), i.list.next_page())))
        })?
        else {
            return Ok(Value::Null);
        };
        let rows = api.read_list(io, &query, page).await?;
        edit(key, |i| {
            if eligible(i) && i.api.same_scope(&api) && i.list.next_page() == page {
                i.warm.page = Some(Speculative {
                    list,
                    epoch,
                    started,
                    data: (page, rows),
                });
            }
            Ok(())
        })?;
    }
    Ok(Value::Null)
}
