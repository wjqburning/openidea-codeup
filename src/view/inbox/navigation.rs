//! Keep the visible list usable until the next page or selection is complete.
use super::*;
use crate::api::ConnectError;
use crate::reads::Read;
use serde_json::Value;

pub(super) struct Restore {
    pub project: ResultOf<Option<crate::api::Project>>,
    pub resume: Option<Resume>,
    pub context_changed: bool,
    pub intent: Option<Action>,
    pub remotes: Vec<(String, String)>,
}
pub(super) enum Plan {
    Refresh(Box<Restore>),
    Action(Action),
}

fn access<T>(key: &PaneId, f: impl FnOnce(&mut InboxPane) -> ResultOf<T>) -> ResultOf<T> {
    PANES.with_borrow_mut(|panes| f(panes.get_mut(key).ok_or_else(crate::actions::stale)?))
}

pub(super) fn edit<T>(key: &PaneId, f: impl FnOnce(&mut Inbox) -> ResultOf<T>) -> ResultOf<T> {
    access(key, |pane| {
        let mut slot = pane.state.borrow_mut();
        let inbox = slot
            .as_mut()
            .map_err(|e| e.clone())?
            .as_mut()
            .ok_or_else(crate::actions::stale)?;
        f(inbox)
    })
}

impl Plan {
    pub(super) fn handles(action: &Action) -> bool {
        match action {
            Action::Preload { .. }
            | Action::Revalidate(_)
            | Action::Counts(_)
            | Action::Options(_)
            | Action::Scope(_)
            | Action::Apply(_)
            | Action::Recall(_)
            | Action::Search(_)
            | Action::OpenReview { .. }
            | Action::Filter(_)
            | Action::Lookup { .. } => true,
            Action::Button(id) => {
                matches!(
                    id.as_str(),
                    LOAD_MORE
                        | "retry-page"
                        | "reset"
                        | "current-branch"
                        | "current-files"
                        | "current-unresolved"
                ) || id.starts_with("openidea.choice.")
                    || matches!(
                        id.as_str(),
                        "clear-source"
                            | "clear-author"
                            | "clear-reviewer"
                            | "clear-kinds"
                            | "clear-target"
                            | "clear-label"
                    )
            }
            _ => false,
        }
    }

    pub(super) fn start(self, owner: Owner, id: u32, scope_key: String) {
        let Owner::Inbox(key) = owner.clone() else {
            unreachable!()
        };
        if let Self::Action(Action::Preload { list, row }) = self {
            let lane = if row.is_some() {
                Lane::WarmDetail
            } else {
                Lane::WarmPage
            };
            owner.start(lane, id, |io| async move {
                background::preload(&key, &io, list, row).await
            });
            return;
        }
        if let Self::Action(action @ (Action::Filter(_) | Action::Lookup { .. })) = self {
            owner.start(Lane::Picker, id, |io| async move {
                picker(&key, &io, action).await
            });
            return;
        }
        if let Self::Action(action @ (Action::Counts(ticket) | Action::Revalidate(ticket))) = self {
            if !edit(&key, |i| Ok(i.accepts(&action))).unwrap_or(false) {
                owner.reply(id, Ok(Value::Null));
                return;
            }
            owner.start(Lane::Background(ticket), id, |io| async move {
                background::load(&key, &io, action).await
            });
            return;
        }
        owner.cancel(&[Lane::Picker, Lane::WarmPage, Lane::WarmDetail]);
        let previous = edit(&key, |i| Ok(i.tickets())).ok();
        owner.start(Lane::List, id, |io| async move {
            let next = match self {
                Self::Action(action) => Some(action),
                Self::Refresh(plan) => {
                    Owner::Inbox(key.clone()).cancel(&[
                        Lane::Monitor,
                        Lane::Association,
                        Lane::Worktree,
                    ]);
                    let Restore {
                        project,
                        resume,
                        context_changed,
                        intent,
                        remotes,
                    } = *plan;
                    let previous = resume.as_ref().map(|s| s.tag.clone());
                    let visible = edit(&key, |i| {
                        // A prior recovery must not unlock the list during a new identity check.
                        if i.connection_error.is_some()
                            && let Some(old) = i.refreshing.take()
                        {
                            Owner::Inbox(key.clone()).cancel(&[Lane::Background(old.id)]);
                        }
                        Ok(((i.active || i.connection_error.is_some())
                            && i.created_to_open.is_none())
                        .then(|| i.api.clone()))
                    })
                    .ok()
                    .flatten();
                    let api = match project {
                        Ok(project) => Api::reconnect(&io, project, visible.as_ref()).await,
                        Err(e) => Err(ConnectError::Failed(e)),
                    };
                    refresh(&key, &io, api, resume, context_changed).await?;
                    if let Some(action) = intent
                        && access(&key, |pane| Ok(pane.can_resume(previous.as_deref())))?
                    {
                        let placement = action.placement();
                        match action {
                            Action::Filter(_) | Action::Lookup { .. } => {
                                return picker(&key, &io, action).await;
                            }
                            Action::Select(row) | Action::Beside(row) => {
                                restore_selection(&key, &io, &row, placement).await?;
                                None
                            }
                            action if Self::handles(&action) => Some(action),
                            other => {
                                return access(&key, |p| {
                                    p.dispatch(other, &remotes).map_err(|e| e.to_string())
                                });
                            }
                        }
                    } else {
                        None
                    }
                }
            };
            if let Some(action) = next {
                let button = matches!(action, Action::Button(_));
                if let Err(e) = navigate(&key, &io, action, &scope_key).await {
                    if !button {
                        return Err(e);
                    }
                    edit(&key, |i| {
                        i.error = Some(e);
                        Ok(())
                    })?;
                }
            }
            let current = edit(&key, |i| Ok(i.tickets())).unwrap_or_default();
            for ticket in previous.into_iter().flatten().flatten() {
                if !current.contains(&Some(ticket)) {
                    Owner::Inbox(key.clone()).cancel(&[Lane::Background(ticket)]);
                }
            }
            access(&key, |pane| Ok(pane.response()))
        })
    }
}

async fn restore_selection(
    key: &PaneId,
    io: &Read,
    row: &str,
    placement: TabPlacement,
) -> ResultOf<()> {
    let missing = access(key, |p| {
        let mut slot = p.state.borrow_mut();
        let Ok(Some(i)) = &mut *slot else {
            return Err(crate::actions::stale());
        };
        if !i.list.rows.iter().any(|mr| mr_key(mr) == row)
            && let Some(number) = row.strip_prefix(&format!("mr:{}:", i.api.repo))
        {
            return Ok(Some((i.api.clone(), i.list.id, format!("!{number}"))));
        }
        i.select_request(row, &p.state, placement)?;
        Ok(None)
    })?;
    if let Some((api, list, reference)) = missing {
        let (mr, _) = api
            .read_reference(io, &reference)
            .await?
            .ok_or_else(crate::actions::stale)?;
        access(key, |p| {
            let mut slot = p.state.borrow_mut();
            let Ok(Some(i)) = &mut *slot else {
                return Err(crate::actions::stale());
            };
            if i.list.id != list || !i.api.same_scope(&api) {
                return Err(crate::actions::stale());
            }
            i.open_detail(mr, &p.state, placement, None)
        })?;
    }
    Ok(())
}

async fn picker(key: &PaneId, io: &Read, action: Action) -> ResultOf<Value> {
    let (api, list, mut picker) = edit(key, |i| {
        if i.created_to_open.is_some() {
            return Err("Filter unavailable".into());
        }
        let picker = match &action {
            Action::Filter(field) => {
                i.picker = None;
                crate::filters::Picker::start(&i.list, field)?
            }
            _ => i.picker.clone().ok_or("Reopen the filter")?,
        };
        Ok((i.api.clone(), i.list.id, picker))
    })?;
    let data = match action {
        Action::Lookup { query, page } => picker.read_page(&api, io, &query, page).await?,
        _ => picker.read_initial(&api, io).await?,
    };
    edit(key, |i| {
        if i.list.id != list {
            return Err(crate::actions::stale());
        }
        i.picker = Some(picker);
        Ok(data)
    })
}

pub(super) fn disconnect(key: &PaneId, error: Option<ConnectError>) -> ResultOf<()> {
    monitor::status(None, None);
    detail::inline::retire(key.window);
    access(key, |pane| {
        let mut slot = pane.state.borrow_mut();
        match (error, &mut *slot) {
            (Some(ConnectError::Offline(message)), Ok(Some(i))) => {
                i.active = false;
                i.connection_error = Some(message);
                i.invalidate_related_lists();
                i.pending_label = None;
                i.refreshing = None;
                i.picker = None;
            }
            (Some(error), _) => *slot = Err(error.into()),
            (None, _) => *slot = Ok(None),
        }
        Ok(())
    })
}

async fn refresh(
    key: &PaneId,
    io: &Read,
    api: Result<Option<Api>, ConnectError>,
    resume: Option<Resume>,
    context_changed: bool,
) -> ResultOf<()> {
    let api = match api {
        Ok(Some(api)) => api,
        other => return disconnect(key, other.err()),
    };
    // Git events also arrive during ordinary edits. Keep pages and selection
    // when the resolved account and repository still match this window.
    if context_changed
        && access(key, |pane| {
            let mut slot = pane.state.borrow_mut();
            if let Ok(Some(i)) = &mut *slot
                && i.api.same_scope(&api)
            {
                i.api = api.clone();
                pane.scope = i.list.query.scope;
                if i.connection_error.is_some() {
                    // Keep the snapshot locked until every visible page is authorized.
                    i.refreshing = Some(RequestList::empty(i.list.query.clone()));
                } else {
                    i.active = true;
                    i.schedule_revalidation();
                }
                return Ok(true);
            }
            Ok(false)
        })?
    {
        return Ok(());
    }
    let (scope, same) = access(key, |pane| {
        let mut slot = pane.state.borrow_mut();
        if let Ok(Some(i)) = &mut *slot
            && i.api.same_scope(&api)
        {
            i.refreshing = None;
            i.picker = None;
            i.invalidate_related_lists();
            detail::inline::retire(key.window);
            api.invalidate_reviews();
            return Ok((pane.scope, Some(i.list.query.clone())));
        }
        *slot = Ok(None);
        Ok((pane.scope, None))
    })?;
    if same.is_none() {
        monitor::status(None, None);
        detail::inline::retire(key.window);
    }
    let result = async {
        let query = match same.as_ref() {
            Some(q) => q.clone(),
            None => Inbox::initial_query(&api, key, scope, resume)?,
        };
        api.current_read(|| RequestList::read(&api, io, query.clone()))
            .await
    }
    .await;
    let list = match result {
        Ok(list) => list,
        Err(error) => return disconnect(key, Some(error)),
    };
    access(key, |pane| {
        let mut slot = pane.state.borrow_mut();
        if same.is_some()
            && let Ok(Some(i)) = &mut *slot
        {
            i.api = api;
            i.replace_query(list);
            i.mark_connected();
        } else {
            let mut i = Inbox::with_list(api, key, list);
            pane.scope = i.list.query.scope;
            for tab in detail::bind(&i.session, &pane.state) {
                i.track_visibility(tab, true);
            }
            *slot = Ok(Some(i));
        }
        Ok(())
    })
}

impl Inbox {
    fn replace_query(&mut self, list: RequestList) {
        self.list.replace(&self.api, list);
        self.saved
            .retain(|s| s.list.query.scope != self.list.query.scope);
        self.error = None;
        self.refreshing = None;
        self.picker = None;
    }

    fn query_for(&self, action: &Action) -> ResultOf<Option<ListQuery>> {
        if self.created_to_open.is_some() {
            return Err(crate::actions::stale());
        }
        Ok(match action {
            Action::Scope(name) => {
                let scope = SCOPES
                    .iter()
                    .find(|(id, _)| id == name)
                    .ok_or("Unknown scope")?
                    .1;
                (self.list.query.scope != scope).then(|| {
                    self.saved
                        .iter()
                        .rev()
                        .find(|s| s.list.query.scope == scope)
                        .map(|s| s.list.query.clone())
                        .unwrap_or_else(|| RequestList::restored_query(&self.api, scope))
                })
            }
            Action::Options(options) => {
                options.validate()?;
                (self.list.query.options != *options).then(|| ListQuery {
                    options: options.clone(),
                    ..self.list.query.clone()
                })
            }
            Action::Apply(ids) => self
                .picker
                .as_ref()
                .ok_or("Reopen the filter")?
                .apply(&self.list, ids)?,
            Action::Search(text) | Action::OpenReview { url: text, .. } => self.list.search(text),
            Action::Recall(tag) => Some(self.recall(tag)?),
            Action::Button(id) => self.list.choose(id),
            _ => return Err(crate::actions::stale()),
        })
    }
}

pub(super) use crate::workspace::branch;

async fn navigate(key: &PaneId, io: &Read, action: Action, scope_key: &str) -> ResultOf<()> {
    let more = matches!(&action,Action::Button(id) if matches!(id.as_str(),LOAD_MORE|"retry-page"));
    let destination = match &action {
        Action::Button(id) if id == "current-branch" => Some("overview"),
        Action::Button(id) if id == "current-files" => Some("files"),
        Action::Button(id) if id == "current-unresolved" => Some("unresolved"),
        _ => None,
    };
    let current = destination.is_some();
    let (api, list, query, switch, page, checkout) = edit(key, |i| {
        let checkout = current.then(|| branch(&i.api)).transpose()?;
        let query = if let Some((_, name, _)) = &checkout {
            if i.created_to_open.is_some() {
                return Err(crate::actions::stale());
            }
            Some(ListQuery {
                source: Some(name.clone()),
                ..ListQuery::opened(Filter::All)
            })
        } else {
            i.query_for(&action)?
        };
        let switch = query.as_ref().is_some_and(|q| {
            q.scope != i.list.query.scope
                || (q.state != i.list.query.state && i.list.same_filters(q))
        });
        let page = if more && i.refreshing.is_none() && i.list.can_load_more() {
            Some(i.list.next_page())
        } else {
            None
        };
        Ok((i.api.clone(), i.list.id, query, switch, page, checkout))
    })?;
    if let Some(page) = page {
        let invalidated = api.watch_reviews();
        let (query, warm) = edit(key, |i| Ok((i.list.query.clone(), i.warm.page(list, page))))?;
        let result = match warm {
            Some(rows) => Ok(rows),
            None => api.read_list(io, &query, page).await.map_err(String::from),
        };
        return edit(key, |i| {
            // A write may have shifted every page boundary. Keep its refresh
            // ticket and discard the old page, including any late failure.
            if invalidated.get() || i.refreshing.is_some() {
                return Ok(());
            }
            if i.list.id != list || i.list.next_page() != page {
                return Err(crate::actions::stale());
            }
            i.error = result.and_then(|page| i.list.append(page)).err();
            Ok(())
        });
    }
    let Some(query) = query else { return Ok(()) };
    if matches!(action, Action::Search(_) | Action::OpenReview { .. })
        && let Some((mr, page)) = api.read_reference(io, &query.search).await?
    {
        let state = key.state().ok_or_else(crate::actions::stale)?;
        return edit(key, |i| {
            if i.list.id != list || !i.api.same_scope(&api) {
                return Err(crate::actions::stale());
            }
            let destination = match action {
                Action::OpenReview { destination, .. } => Some(destination),
                _ => page.map(Destination::page),
            };
            i.open_detail(mr, &state, TabPlacement::Active, destination)
        });
    }
    // Verify the single root still points to the resolved repository before matching a branch.
    if let Some((path, _, _)) = &checkout
        && api.checkout.is_none()
        && api.read_repository_path(io).await? != *path
    {
        return Err(crate::workspace::stale());
    }
    let cached = !current
        && switch
        && edit(key, |i| {
            Ok(i.saved
                .iter()
                .any(|s| s.list.query == query && !s.needs_refresh))
        })?;
    let next = if cached {
        None
    } else {
        let result = match &checkout {
            Some((_, name, _)) => {
                api.current_read(|| RequestList::branch_matches(&api, io, name, None))
                    .await?
            }
            None => {
                api.current_read(|| RequestList::read(&api, io, query.clone()))
                    .await?
            }
        };
        if current {
            if Some(branch(&api)?) != checkout {
                return Err(crate::workspace::stale());
            }
            if !result.more
                && let [mr] = result.rows.as_slice()
            {
                let state = key.state().ok_or_else(crate::actions::stale)?;
                return edit(key, |i| {
                    if i.list.id != list || !i.api.same_scope(&api) {
                        return Err(crate::actions::stale());
                    }
                    i.open_detail(
                        mr.clone(),
                        &state,
                        TabPlacement::Active,
                        destination.map(Destination::page),
                    )
                });
            }
        }
        Some(result)
    };
    edit(key, |i| {
        if i.list.id != list {
            return Err(crate::actions::stale());
        }
        if switch {
            let saved = i
                .saved
                .iter()
                .position(|s| s.list.query == query)
                .map(|n| i.saved.remove(n));
            match (next, saved) {
                (Some(list), _) => i.activate(list, None),
                (None, Some(saved)) => i.activate(saved.list, saved.error),
                _ => return Err(crate::actions::stale()),
            }
        } else if let Some(list) = next {
            i.replace_query(list);
        }
        if !matches!(action, Action::Scope(_)) {
            i.remember();
        }
        Ok(())
    })?;
    if matches!(action, Action::Scope(_) | Action::Recall(_)) || current {
        let name = SCOPES
            .iter()
            .find(|(_, scope)| *scope == query.scope)
            .ok_or_else(crate::actions::stale)?
            .0;
        access(key, |pane| {
            pane.scope = query.scope;
            Ok(())
        })?;
        if let Err(e) = host::storage::set(scope_key, name) {
            host::log(openidea_plugin::LogLevel::Warn, &e.to_string());
        }
    }
    Ok(())
}
