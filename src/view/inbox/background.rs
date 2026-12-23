//! Refresh cached pages and status totals without replacing a newer list.
use super::*;
use crate::reads::Read;
use navigation::edit;
use serde_json::Value;

impl Inbox {
    pub(super) fn tickets(&self) -> [Option<u32>; 2] {
        [
            self.list.count_ticket,
            self.refreshing.as_ref().map(|r| r.id),
        ]
    }

    pub(super) fn accepts(&self, action: &Action) -> bool {
        match action {
            Action::Counts(ticket) => self.list.count_ticket == Some(*ticket),
            Action::Revalidate(ticket) => self.refreshing.as_ref().is_some_and(|r| r.id == *ticket),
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
        let result = api.read_list(io, &query, page).await;
        return edit(key, |i| {
            let Some(next) = i
                .refreshing
                .as_mut()
                .filter(|r| r.id == ticket && r.next_page() == page)
            else {
                return Ok(Value::Null);
            };
            let result = result.and_then(|rows| next.finish_refresh(rows, &i.list));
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
