//! A bounded, window-local association. Never pick the first of several MRs.
use super::*;
use crate::reads::Read;
use serde_json::Value;
use std::time::Instant;

pub(super) struct Match {
    pub name: String,
    path: String,
    head: Option<String>,
    pub mr: Option<Mr>,
    checked: Instant,
    epoch: u64,
}

impl Match {
    fn row(&self) -> Value {
        json!(self.mr.as_ref().map(mr_key))
    }
}

fn unique(list: &RequestList, api: &Api, name: &str) -> Option<Mr> {
    let mut hits = list.rows.iter().filter(|mr| {
        mr.source_project_id == api.repo
            && mr.target_project_id == api.repo
            && mr.source_branch == name
            && mr.active()
    });
    let first = hits.next()?;
    (!list.more && hits.next().is_none()).then(|| first.clone())
}

pub(super) async fn associate(key: &PaneId, io: &Read, focused: Option<String>) -> ResultOf<Value> {
    let api = navigation::edit(key, |i| Ok(i.api.clone()))?;
    let epoch = Api::review_epoch();
    let checkout = navigation::branch(&api);
    let cached = navigation::edit(key, |i| {
        if let (Ok((path, name, head)), Some(hit)) = (&checkout, &i.association)
            && hit.epoch == epoch
            && hit.name == *name
            && hit.path == *path
            && hit.head == *head
            && hit.checked.elapsed() < crate::inbox::FRESH_FOR
        {
            monitor::status(i.pending_label.as_deref(), hit.mr.as_ref());
            return Ok(Some(hit.row()));
        }
        i.association = None;
        monitor::status(i.pending_label.as_deref(), None);
        Ok(None)
    })?;
    if let Some(row) = cached {
        return Ok(row);
    }
    detail::inline::retire(key.window);
    let Ok((path, name, head)) = checkout else {
        return Ok(Value::Null);
    };
    if api.demo() || (api.checkout.is_none() && api.read_repository_path(io).await? != path) {
        return Ok(Value::Null);
    }
    let cached = navigation::edit(key, |i| {
        let all = ListQuery::opened(Filter::All);
        Ok(std::iter::once(&i.list)
            .chain(i.saved.iter().filter(|s| !s.needs_refresh).map(|s| &s.list))
            .find(|list| list.query == all && !list.more && !list.expired())
            .map(|list| unique(list, &api, &name)))
    })?;
    let mr = match cached {
        Some(found) => found,
        None => unique(
            &RequestList::branch_matches(&api, io, &name, None).await?,
            &api,
            &name,
        ),
    };
    let valid = || {
        if epoch != Api::review_epoch()
            || navigation::branch(&api)? != (path.clone(), name.clone(), head.clone())
            || !navigation::edit(key, |i| Ok(i.active && i.api.same_scope(&api)))?
        {
            return Err(crate::workspace::stale());
        }
        Ok(())
    };
    valid()?;
    let hit = Match {
        name: name.clone(),
        path: path.clone(),
        head: head.clone(),
        mr: mr.clone(),
        checked: Instant::now(),
        epoch,
    };
    let row = hit.row();
    let checked = hit.checked;
    navigation::edit(key, |i| {
        monitor::status(i.pending_label.as_deref(), hit.mr.as_ref());
        i.association = Some(hit);
        Ok(())
    })?;
    let still_associated = || {
        valid()?;
        navigation::edit(key, |i| {
            if i.association
                .as_ref()
                .is_some_and(|hit| hit.checked == checked && hit.row() == row)
            {
                Ok(())
            } else {
                Err(crate::workspace::stale())
            }
        })
    };
    if let (Some(mr), Some(sha)) = (mr, head.as_deref())
        && mr.un_resolved_comment_count != Some(0)
        && let Err(error) = detail::inline::prepare(
            key,
            &api,
            &mr,
            sha,
            io,
            focused.as_deref(),
            still_associated,
        )
        .await
    {
        host::log(openidea_plugin::LogLevel::Warn, &error);
    }
    still_associated()?;
    Ok(row)
}
