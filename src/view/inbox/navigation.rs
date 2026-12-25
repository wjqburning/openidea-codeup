//! Keep the visible list usable until the next page or selection is complete.
use super::*;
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
            Action::Revalidate(_)
            | Action::Counts(_)
            | Action::Options(_)
            | Action::Scope(_)
            | Action::Apply(_)
            | Action::Search(_)
            | Action::Filter(_)
            | Action::Lookup { .. } => true,
            Action::Button(id) => {
                matches!(id.as_str(), LOAD_MORE | "retry-page" | "reset")
                    || id.starts_with("openidea.choice.")
            }
            _ => false,
        }
    }

    pub(super) fn start(self, owner: Owner, id: u32, scope_key: String) {
        let Owner::Inbox(key) = owner.clone() else {
            unreachable!()
        };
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
        owner.cancel(&[Lane::Picker]);
        let previous = edit(&key, |i| Ok(i.tickets())).ok();
        owner.start(Lane::List, id, |io| async move {
            let next = match self {
                Self::Action(action) => Some(action),
                Self::Refresh(plan) => {
                    Owner::Inbox(key.clone()).cancel(&[Lane::Monitor]);
                    let Restore {
                        project,
                        resume,
                        context_changed,
                        intent,
                        remotes,
                    } = *plan;
                    let previous = resume.as_ref().map(|s| s.tag.clone());
                    let api = match project {
                        Ok(project) => Api::resolve(&io, project).await,
                        Err(e) => Err(e),
                    };
                    refresh(&key, &io, api, resume, context_changed).await?;
                    if let Some(action) = intent
                        && can_resume(&key, previous.as_deref())?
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

// An intent from a reclaimed WebView only applies to the restored account,
// repository, window and query. A row can come from a later page.
fn can_resume(key: &PaneId, previous: Option<&str>) -> ResultOf<bool> {
    access(key, |p| {
        Ok(
            matches!(&*p.state.borrow(),Ok(Some(i)) if previous.is_none_or(|tag|tag==Resume::tag(&i.session,&i.list.query))),
        )
    })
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
        let mr = api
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
            i.open_detail(mr, &p.state, placement)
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

async fn refresh(
    key: &PaneId,
    io: &Read,
    api: ResultOf<Option<Api>>,
    resume: Option<Resume>,
    context_changed: bool,
) -> ResultOf<()> {
    let Some(api) = (match api {
        Ok(a) => a,
        Err(e) => {
            monitor::display(None);
            return access(key, |pane| {
                *pane.state.borrow_mut() = Err(e);
                Ok(())
            });
        }
    }) else {
        monitor::display(None);
        return access(key, |pane| {
            *pane.state.borrow_mut() = Ok(None);
            Ok(())
        });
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
                i.active = true;
                pane.scope = i.list.query.scope;
                i.schedule_revalidation();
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
            api.invalidate_reviews();
            return Ok((pane.scope, Some(i.list.query.clone())));
        }
        *slot = Ok(None);
        Ok((pane.scope, None))
    })?;
    if same.is_none() {
        monitor::display(None);
    }
    let result = async {
        let query = match same.as_ref() {
            Some(q) => q.clone(),
            None => Inbox::initial_query(&api, key, scope, resume)?,
        };
        RequestList::read(&api, io, query).await
    }
    .await;
    access(key, |pane| {
        let mut slot = pane.state.borrow_mut();
        if same.is_some()
            && let Ok(Some(i)) = &mut *slot
        {
            i.api = api;
            i.active = true;
            match result {
                Ok(list) => i.replace_query(list),
                Err(error) => i.error = Some(error),
            }
        } else {
            *slot = result.map(|list| {
                let mut i = Inbox::with_list(api, key, list);
                pane.scope = i.list.query.scope;
                for tab in detail::bind(&i.session, &pane.state) {
                    i.track_visibility(tab, true);
                }
                Some(i)
            });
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
            Action::Search(text) => self.list.search(text),
            Action::Button(id) => self.list.choose(id),
            _ => return Err(crate::actions::stale()),
        })
    }
}

async fn navigate(key: &PaneId, io: &Read, action: Action, scope_key: &str) -> ResultOf<()> {
    let more = matches!(&action,Action::Button(id) if matches!(id.as_str(),LOAD_MORE|"retry-page"));
    let (api, list, query, switch, page) = edit(key, |i| {
        let query = i.query_for(&action)?;
        let switch = query.as_ref().is_some_and(|q| {
            q.scope != i.list.query.scope
                || (q.state != i.list.query.state && i.list.same_filters(q))
        });
        let page = if more && i.list.can_load_more() {
            Some(i.list.next_page())
        } else {
            None
        };
        if more {
            i.refreshing = None;
        }
        Ok((i.api.clone(), i.list.id, query, switch, page))
    })?;
    if let Some(page) = page {
        let query = edit(key, |i| Ok(i.list.query.clone()))?;
        let result = api.read_list(io, &query, page).await;
        return edit(key, |i| {
            if i.list.id != list || i.list.next_page() != page {
                return Err(crate::actions::stale());
            }
            i.error = result.and_then(|page| i.list.append(page)).err();
            Ok(())
        });
    }
    let Some(query) = query else { return Ok(()) };
    if matches!(action, Action::Search(_))
        && let Some(mr) = api.read_reference(io, &query.search).await?
    {
        let state = key.state().ok_or_else(crate::actions::stale)?;
        return edit(key, |i| i.open_detail(mr, &state, TabPlacement::Active));
    }
    let cached = switch
        && edit(key, |i| {
            Ok(i.saved
                .iter()
                .any(|s| s.list.query == query && !s.needs_refresh))
        })?;
    let next = if cached {
        None
    } else {
        Some(RequestList::read(&api, io, query.clone()).await?)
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
        Ok(())
    })?;
    if let Action::Scope(name) = action {
        access(key, |pane| {
            pane.scope = query.scope;
            Ok(())
        })?;
        if let Err(e) = host::storage::set(scope_key, &name) {
            host::log(openidea_plugin::LogLevel::Warn, &e.to_string());
        }
    }
    Ok(())
}
