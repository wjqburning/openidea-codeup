//! One web inbox per window. Re-resolve the project on each refresh.
use super::{Button, Review, button, detail, group, mr_key};
use crate::{
    ResultOf,
    api::Api,
    creation,
    inbox::RequestList,
    model::{Filter, ListQuery, Mr},
    tr,
};
use openidea_plugin::{Error, Invocation, host, views::ViewEvent};
use serde::Deserialize;
use serde_json::json;
use std::{cell::RefCell, collections::HashMap, rc::Rc};

pub(crate) type InboxResult = ResultOf<Option<Inbox>>;
pub(crate) type InboxState = Rc<RefCell<InboxResult>>;
struct InboxPane {
    scope: Filter,
    state: InboxState,
}

pub(super) const VIEW: &str = "codeup";
const SCOPES: [(&str, Filter); 3] = [
    ("mine", Filter::Mine),
    ("pending", Filter::Pending),
    ("all", Filter::All),
];
const LOAD_MORE: &str = "openidea.loadMore";

pub(crate) struct Inbox {
    pub(super) active: Option<super::Target>,
    creation_key: String,
    api: Api,
    list: RequestList,
    picker: Option<crate::filters::Picker>,
    saved_queries: Vec<ListQuery>,
    created_to_open: Option<Mr>,
    visible_requests: Vec<String>,
    error: Option<String>,
}
thread_local! {
    static PANES: RefCell<HashMap<(String,[u32;4]), InboxPane>> = RefCell::new(HashMap::new());
}
impl Inbox {
    fn switch_scope(&mut self, scope: Filter) -> ResultOf<()> {
        if self.list.query.scope == scope {
            return Ok(());
        }
        let list = if let Some(query) = self.saved_queries.iter().find(|query| query.scope == scope)
        {
            RequestList::fetch(&self.api, query.clone())?
        } else {
            RequestList::restore(&self.api, scope)?
        };
        self.saved_queries.retain(|query| query.scope != scope);
        self.saved_queries
            .push(std::mem::replace(&mut self.list, list).query);
        self.picker = None;
        self.error = None;
        Ok(())
    }

    fn new(api: Option<Api>, scope: Filter) -> InboxResult {
        let Some(api) = api else { return Ok(None) };
        Ok(Some(Self {
            creation_key: creation::new_key(),
            active: None,
            picker: None,
            saved_queries: vec![],
            list: RequestList::restore(&api, scope)?,
            api,
            created_to_open: None,
            visible_requests: Vec::new(),
            error: None,
        }))
    }
}

fn refresh_button() -> Button {
    button("refresh", tr("Refresh", "刷新"), Some("refresh"))
}
fn scope_label(scope: Filter) -> &'static str {
    match scope {
        Filter::All => tr("All merge requests", "全部合并请求"),
        Filter::Pending => tr("Needs my review", "待我评审"),
        Filter::Mine => tr("Created by me", "我发起的"),
    }
}

impl Inbox {
    pub(super) fn sync_detail(&mut self, api: &Api, previous: &Mr, mr: &Mr) {
        if !self.api.same_scope(api) {
            return;
        }
        self.list.update_row(mr.clone(), &api.uid);
        if previous.state() == Some("CLOSED") && mr.active() {
            let query = &self.list.query;
            if !query.matches_basic(mr, &api.uid) || !query.matches_kind(mr) {
                return;
            }
            // Codeup evaluates title searches and may omit labels from the detail response.
            if !query.search.is_empty() || !query.labels.is_empty() && mr.labels.is_none() {
                if let Err(error) = self.list.apply(api, query.clone()) {
                    self.error = Some(error);
                }
            } else {
                self.list.include_matching(mr, &api.uid);
            }
        }
    }

    pub(super) fn tab_visibility(&mut self, api: &Api, mr: &Mr, visible: bool) {
        if self.api.same_scope(api) && self.track_visibility(mr_key(mr), visible) {
            notify(json!({"event":"selection","selected":self.visible_requests.last()}));
        }
    }

    fn track_visibility(&mut self, key: String, visible: bool) -> bool {
        // Split panes can show more than one MR. A late hide must not clear a newer selection.
        let was_selected = self.visible_requests.last() == Some(&key);
        self.visible_requests.retain(|item| item != &key);
        if visible {
            self.visible_requests.push(key);
        }
        visible != was_selected
    }

    fn open_detail(&mut self, mr: Mr, state: &InboxState) -> ResultOf<()> {
        let key = mr_key(&mr);
        detail::open(&self.api, mr, state, &self.creation_key)?;
        // Focusing an already visible tab does not emit another visibility event.
        self.track_visibility(key, true);
        Ok(())
    }

    fn render(&self) -> Review {
        let mut r = Review {
            selected: self.visible_requests.last().cloned(),
            search: self.list.query.search.clone(),
            ..Review::default()
        };
        if let Some(e) = &self.error {
            r.rows.push(group("error", e, None, None));
        }
        if let Some(mr) = &self.created_to_open {
            r.rows.push(group(
                "created",
                &format!("!{}  {}", mr.local_id, mr.title),
                None,
                Some("branch"),
            ));
            r.toolbar = vec![
                button(
                    "leave-creation",
                    tr("Back to merge requests", "返回列表"),
                    Some("arrow-left"),
                ),
                button(
                    "open-created",
                    tr("Retry opening the new request", "重试打开新合并请求"),
                    Some("refresh"),
                ),
            ];
            if mr.url().is_ok() {
                r.toolbar.push(button(
                    "created-web",
                    tr("Open in Codeup", "在云效打开"),
                    Some("external-link"),
                ));
            }
            r.status = Some(tr("Merge request created", "合并请求已创建").into());
        } else {
            r.toolbar.push(refresh_button());
            r.toolbar.push(button(
                "new-mr",
                tr("New merge request", "新建 MR"),
                Some("plus"),
            ));
            r.toolbar
                .push(button("search", tr("Search", "搜索"), Some("search")));
            for (id, label, enabled) in self.list.controls() {
                r.toolbar.push(Button {
                    enabled,
                    icon: (id == "reset").then(|| "undo".into()),
                    id,
                    label,
                });
            }
            if self.list.can_load_more() {
                r.toolbar.push(if self.error.is_some() {
                    button("retry-page", tr("Retry", "重试"), None)
                } else {
                    button(LOAD_MORE, tr("Load more", "加载更多"), None)
                });
            }
            for m in &self.list.rows {
                r.rows.push(group(
                    &mr_key(m),
                    &format!("!{}  {}", m.local_id, m.title),
                    Some(format!(
                        "{} · {} · {} → {}",
                        crate::report::summary(m),
                        m.author.name,
                        m.source_branch,
                        m.target_branch
                    )),
                    Some("branch"),
                ));
            }
            if self.list.more && !self.list.can_load_more() {
                r.rows.push(group(
                    "limit",
                    tr(
                        "View limit reached. Narrow your search.",
                        "已达到列表上限，请缩小搜索范围。",
                    ),
                    None,
                    None,
                ));
            } else if self.list.rows.is_empty() && !self.list.more && self.error.is_none() {
                r.rows.push(group(
                    "empty",
                    tr("No matching merge requests", "没有符合条件的合并请求"),
                    None,
                    None,
                ))
            }
            let project = self.api.repo;
            let list = &self.list;
            let mut status = format!(
                "Codeup · #{project} · {} · {} {}",
                scope_label(list.query.scope),
                tr("Loaded", "已加载"),
                list.rows.len()
            );
            if self.api.demo() {
                status.push_str(tr(" · Sample", " · 示例"));
            }
            if !list.query.search.is_empty() {
                status.push_str(&format!(" · {}", list.query.search));
            }
            if list.query.local_filter() && list.more {
                status.push_str(&format!(" · {} {}", tr("Checked", "已检查"), list.scanned));
            }
            if let Some(error) = &list.count_error {
                status.push_str(&format!(
                    " · {} · {error}",
                    tr("Counts unavailable", "计数不可用")
                ));
            }
            r.status = Some(status);
        }
        r
    }
    fn handle_button(&mut self, id: &str, state: &InboxState) -> ResultOf<()> {
        self.picker = None;
        self.error = None;
        match id {
            "leave-creation" => {
                self.created_to_open = None;
                Ok(())
            }
            "open-created" => self.open_created(state),
            "created-web" => host::open_url(
                self.created_to_open
                    .as_ref()
                    .ok_or("No created merge request")?
                    .url()?,
            )
            .map_err(|e| e.to_string()),
            LOAD_MORE | "retry-page" if self.created_to_open.is_none() => {
                self.list.load_more(&self.api)
            }
            action if self.created_to_open.is_none() => {
                if let Some(query) = self.list.choose(action) {
                    self.list.apply(&self.api, query)?;
                }
                Ok(())
            }
            _ => Err("Unknown action".into()),
        }
    }

    fn select_request(&mut self, key: &str, state: &InboxState) -> ResultOf<()> {
        self.picker = None;
        self.error = None;
        if self.created_to_open.is_none()
            && let Some(mr) = self.list.rows.iter().find(|m| mr_key(m) == key)
        {
            self.open_detail(mr.clone(), state)?;
        }
        Ok(())
    }

    fn accept_created(&mut self, mr: Mr, state: &InboxState) -> ResultOf<()> {
        if self.list.query.search.is_empty() && self.list.query.scope != Filter::Pending {
            self.list.include_matching(&mr, &self.api.uid);
        }
        self.created_to_open = Some(mr);
        self.open_created(state)
    }

    fn open_created(&mut self, state: &InboxState) -> ResultOf<()> {
        let mr = self
            .created_to_open
            .as_ref()
            .ok_or("No created merge request")?;
        let number = mr.local_id;
        self.open_detail(mr.clone(), state).map_err(|error| {
            format!(
                "{} !{} · {error}",
                tr("Created, but could not load", "已创建，但暂时无法加载"),
                number
            )
        })?;
        self.created_to_open = None;
        Ok(())
    }
}

fn unlinked_project() -> Review {
    Review {
        rows: vec![group(
            "no-repository",
            tr(
                "No Codeup repository linked to this project",
                "当前项目未关联 Codeup 代码库",
            ),
            None,
            None,
        )],
        toolbar: vec![refresh_button()],
        ..Review::default()
    }
}

fn snapshot(state: &InboxState) -> Review {
    match &*state.borrow() {
        Ok(Some(inbox)) => inbox.render(),
        Ok(None) => unlinked_project(),
        Err(e) => Review {
            rows: vec![group("error", e, None, None)],
            toolbar: vec![
                refresh_button(),
                button("login", tr("Sign in to Yunxiao", "登录云效"), None),
            ],
            ..Review::default()
        },
    }
}
pub(super) fn publish(state: &InboxState) {
    notify(json!({"event":"updated","review":snapshot(state)}));
}

fn notify(event: serde_json::Value) {
    if let Err(error) = host::post_view_message(VIEW, &event.to_string()) {
        host::log(openidea_plugin::LogLevel::Warn, &error.to_string());
    }
}

#[derive(Deserialize)]
#[serde(tag = "action", content = "key", rename_all = "camelCase")]
enum Action {
    Load,
    #[cfg(target_arch = "wasm32")]
    Bind(String),
    Release,
    Scope(String),
    Button(String),
    Search(String),
    Select(String),
    Filter(String),
    Lookup {
        query: String,
        page: usize,
    },
    Apply(Vec<String>),
    Label(bool),
}
#[derive(Deserialize)]
struct Request {
    id: u32,
    window: [u32; 4],
    #[serde(flatten)]
    command: Action,
}

impl Inbox {
    fn handle_picker(&mut self, command: Action) -> ResultOf<serde_json::Value> {
        use Action::*;
        if let Filter(field) = command {
            let mut picker = crate::filters::Picker::start(&self.list, &field)?;
            let data = picker.initial(&self.api)?;
            self.picker = Some(picker);
            return Ok(data);
        }
        let picker = self.picker.as_mut().ok_or("Reopen the filter")?;
        match command {
            Lookup { query, page } => picker.page(&self.api, &query, page),
            Apply(ids) => {
                if let Some(q) = picker.apply(&self.list, &ids)? {
                    self.list.apply(&self.api, q)?;
                    self.error = None;
                }
                self.picker = None;
                Ok(json!({"review":self.render()}))
            }
            Label(create) => picker.label_action(&self.api, create),
            _ => Err("Unexpected command".into()),
        }
    }
}

impl InboxPane {
    fn refresh(&self, ctx: &Invocation) {
        let mut slot = self.state.borrow_mut();
        let next = Api::for_project(ctx);
        match (next, slot.as_mut()) {
            (Ok(Some(api)), Ok(Some(inbox))) if inbox.api.same_scope(&api) => {
                inbox.picker = None;
                inbox.api = api;
                match RequestList::fetch(&inbox.api, inbox.list.query.clone()) {
                    Ok(list) => {
                        inbox.list = list;
                        inbox.error = None;
                    }
                    Err(e) => inbox.error = Some(e),
                }
            }
            // Never leave the previous repository actionable after a switch or lookup failure.
            (result, previous) => {
                let had_review = matches!(previous, Ok(Some(inbox)) if inbox.active.is_some());
                *slot = result.and_then(|api| Inbox::new(api, self.scope));
                if had_review {
                    host::refresh_view(super::NATIVE);
                }
            }
        }
    }

    fn open_creation(&self, inbox: &Inbox) -> Result<(), Error> {
        let pane = Rc::downgrade(&self.state);
        let api = inbox.api.clone();
        creation::open(
            &inbox.creation_key,
            &inbox.api,
            Rc::downgrade(&self.state),
            move |mr| {
                let state = pane.upgrade().ok_or(Error::Stale)?;
                let mut borrowed = state.borrow_mut();
                let Ok(Some(inbox)) = &mut *borrowed else {
                    return Err(Error::Stale);
                };
                if !inbox.api.same_scope(&api) {
                    return Err(Error::Stale);
                }
                let result = inbox.accept_created(mr, &state);
                inbox.error = result.as_ref().err().cloned();
                drop(borrowed);
                publish(&state);
                if result.is_err() {
                    host::reveal_view(VIEW)?;
                }
                result.map_err(Error::Failed)
            },
        )
        .map_err(|e| Error::Failed(e.to_string()))
    }

    fn dispatch(
        &mut self,
        command: Action,
        ctx: &Invocation,
        scope_key: &str,
    ) -> Result<serde_json::Value, Error> {
        match command {
            #[cfg(target_arch = "wasm32")]
            Action::Bind(token) => {
                super::native::bind(&token, &self.state)?;
                return Ok(serde_json::Value::Null);
            }
            Action::Load => {
                let saved = host::storage::get(scope_key)?;
                self.scope = SCOPES
                    .iter()
                    .find(|(id, _)| Some(*id) == saved.as_deref())
                    .map_or(
                        if cfg!(feature = "preview") {
                            Filter::All
                        } else {
                            Filter::Mine
                        },
                        |v| v.1,
                    );
                self.refresh(ctx);
            }
            Action::Scope(name) => {
                let scope = SCOPES
                    .iter()
                    .find(|(id, _)| *id == name)
                    .ok_or(Error::Invalid(name.clone()))?
                    .1;
                if let Ok(Some(inbox)) = &mut *self.state.borrow_mut() {
                    inbox.switch_scope(scope).map_err(Error::Failed)?;
                }
                self.scope = scope;
                if let Err(e) = host::storage::set(scope_key, &name) {
                    host::log(openidea_plugin::LogLevel::Warn, &e.to_string());
                }
            }
            Action::Button(id) if id == "refresh" => self.refresh(ctx),
            Action::Button(id) => {
                let mut slot = self.state.borrow_mut();
                if id == "login" && slot.is_err() {
                    *slot = crate::auth::login()
                        .and_then(|()| Inbox::new(Api::for_project(ctx)?, self.scope));
                } else if let Some(inbox) = slot.as_mut().map_err(|e| Error::Failed(e.clone()))? {
                    if id == "new-mr" && inbox.created_to_open.is_none() {
                        self.open_creation(inbox)?;
                    } else if let Err(e) = inbox.handle_button(&id, &self.state) {
                        inbox.error = Some(e);
                    }
                }
            }
            Action::Search(text) => {
                let mut slot = self.state.borrow_mut();
                let Ok(Some(inbox)) = &mut *slot else {
                    return Err(Error::Stale);
                };
                if inbox.created_to_open.is_some() {
                    return Err(Error::Stale);
                }
                inbox.picker = None;
                inbox.error = None;
                if let Some(query) = inbox.list.search(&text) {
                    if let Some(mr) = inbox
                        .api
                        .request_reference(&query.search)
                        .map_err(Error::Failed)?
                    {
                        inbox.open_detail(mr, &self.state).map_err(Error::Failed)?;
                    } else {
                        inbox.list.apply(&inbox.api, query).map_err(Error::Failed)?;
                    }
                }
            }
            Action::Select(key) => {
                let mut slot = self.state.borrow_mut();
                if let Some(inbox) = slot.as_mut().map_err(|e| Error::Failed(e.clone()))? {
                    inbox
                        .select_request(&key, &self.state)
                        .map_err(Error::Failed)?;
                }
            }
            other => {
                let mut slot = self.state.borrow_mut();
                let Ok(Some(inbox)) = &mut *slot else {
                    return Err(Error::Stale);
                };
                return inbox.handle_picker(other).map_err(Error::Failed);
            }
        }
        let scopes = SCOPES.map(
            |(id, scope)| json!({"id":id,"label":scope_label(scope),"selected":scope==self.scope}),
        );
        Ok(json!({"review":snapshot(&self.state),"locale":host::locale(),"scopes":scopes}))
    }
}

pub(super) fn handle(event: ViewEvent, ctx: &Invocation) -> Result<(), Error> {
    use sha2::{Digest, Sha256};
    let ViewEvent::Message(text) = event else {
        return Ok(());
    };
    let Request {
        id,
        window,
        command,
    } = serde_json::from_str(&text).map_err(|e| Error::Invalid(e.to_string()))?;
    let project = if cfg!(feature = "preview") {
        String::new()
    } else {
        ctx.project()
            .map(|p| p.root())
            .transpose()?
            .unwrap_or_default()
    };
    let scope_key = format!("inbox.scope.{:x}", Sha256::digest(&project));
    let result = PANES.with(|panes| {
        let mut panes = panes.borrow_mut();
        let key = (project, window);
        if matches!(command, Action::Release) {
            panes.remove(&key);
            return Ok(serde_json::Value::Null);
        }
        let pane = panes.entry(key).or_insert_with(|| InboxPane {
            scope: Filter::Mine,
            state: Rc::new(RefCell::new(Ok(None))),
        });
        pane.dispatch(command, ctx, &scope_key)
    });
    let reply = match result {
        Ok(data) => json!({"id":id,"data":data}),
        Err(error) => json!({"id":id,"error":error.to_string()}),
    };
    host::post_view_message(VIEW, &reply.to_string())
}

pub(crate) type InboxLink = std::rc::Weak<RefCell<InboxResult>>;

pub(crate) fn show_native(
    link: &InboxLink,
    api: &Api,
    target: super::Target,
) -> ResultOf<serde_json::Value> {
    let state = link.upgrade().ok_or_else(crate::actions::stale)?;
    let mut slot = state.borrow_mut();
    let Ok(Some(inbox)) = &mut *slot else {
        return Err(crate::actions::stale());
    };
    if !inbox.api.same_scope(api) {
        return Err(crate::actions::stale());
    }
    host::reveal_view(super::NATIVE).map_err(|e| e.to_string())?;
    inbox.active = Some(target);
    host::refresh_view(super::NATIVE);
    Ok(serde_json::Value::Null)
}
