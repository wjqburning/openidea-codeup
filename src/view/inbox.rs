//! One web inbox per window. Re-resolve the project on each refresh.
pub(super) mod activity;
mod background;
mod branch;
pub(crate) mod commands;
pub(crate) mod monitor;
mod navigation;
use super::{Button, Review, button, detail, group, mr_key};
use crate::reads::{Lane, Owner};
use crate::workspace::Workspace;
use crate::{
    ResultOf,
    api::Api,
    creation,
    inbox::RequestList,
    model::{Filter, ListQuery, Mr},
    tr,
};

use openidea_plugin::views::TabPlacement;
use openidea_plugin::{Error, Invocation, host, views::ViewEvent};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{cell::RefCell, collections::HashMap, rc::Rc};

pub(crate) type InboxResult = ResultOf<Option<Inbox>>;
pub(crate) type InboxState = Rc<RefCell<InboxResult>>;
#[derive(Clone, Hash, PartialEq, Eq)]
pub(crate) struct PaneId {
    project: String,
    pub window: [u32; 4],
}

impl PaneId {
    pub fn new(ctx: &Invocation, window: [u32; 4]) -> Result<Self, Error> {
        let root = if cfg!(feature = "preview") {
            String::new()
        } else {
            ctx.project()
                .map(|p| p.root())
                .transpose()?
                .unwrap_or_default()
        };
        Ok(Self {
            project: format!("{:x}", Sha256::digest(root)),
            window,
        })
    }

    // The WebViews outlive the Wasm instance. Bind their keys to the actual
    // project, window and authenticated repository, never an activation counter.
    pub fn session(&self, api: &Api) -> String {
        let mut bytes =
            serde_json::to_vec(&(&self.project, self.window, &api.org, &api.uid, api.repo))
                .unwrap();
        if let Some(id) = api.checkout_id() {
            bytes.extend_from_slice(id.as_bytes());
        }
        format!("{:x}", Sha256::digest(bytes))
    }

    pub(super) fn state_for(&self, api: &Api) -> Option<InboxState> {
        PANES.with_borrow(|panes| {
            let pane = panes.get(self)?;
            std::iter::once(&pane.state)
                .chain(pane.parked.values())
                .find(|s| matches!(&*s.borrow(), Ok(Some(i)) if i.api.same_scope(api)))
                .cloned()
        })
    }

    #[cfg(not(feature = "preview"))]
    pub(crate) fn refresh_after_write(&self, api: &Api) {
        if let Some(state) = self.state_for(api)
            && let Ok(Some(inbox)) = &mut *state.borrow_mut()
        {
            // Keep the visible pages, but retire any ticket issued before the write.
            inbox.invalidate_related_lists();
            inbox.list.invalidate_other_counts();
            inbox.refreshing = Some(RequestList::empty(inbox.list.query.clone()));
        }
    }

    pub fn state(&self) -> Option<InboxState> {
        PANES.with(|panes| panes.borrow().get(self).map(|pane| pane.state.clone()))
    }
}

#[derive(Serialize, Deserialize)]
pub(super) struct Resume {
    query: ListQuery,
    tag: String,
}

impl Resume {
    fn tag(session: &str, query: &ListQuery) -> String {
        format!(
            "{:x}",
            Sha256::digest(serde_json::to_vec(&(session, query)).unwrap())
        )
    }
}

struct InboxPane {
    workspace: Workspace,
    parked: HashMap<String, InboxState>,
    scope: Filter,
    state: InboxState,
}

pub(crate) const VIEW: &str = "codeup";
const SCOPES: [(&str, Filter); 3] = [
    ("mine", Filter::Mine),
    ("pending", Filter::Pending),
    ("all", Filter::All),
];
const LOAD_MORE: &str = "openidea.loadMore";

// At most one list per status per scope, ordered by last use. All lists
// belong to this window's current repository and signed-in user.
struct SavedList {
    list: RequestList,
    error: Option<String>,
    needs_refresh: bool,
}

pub(crate) struct Inbox {
    active: bool,
    connection_error: Option<String>,
    creation_key: String,
    session: String,
    window: [u32; 4],
    pub(super) api: Api,
    list: RequestList,
    picker: Option<crate::filters::Picker>,
    saved: Vec<SavedList>,
    refreshing: Option<RequestList>,
    warm: background::Preload,
    association: Option<branch::Match>,
    pending_label: Option<String>,

    created_to_open: Option<Mr>,
    visible_requests: Vec<String>,
    error: Option<String>,
}
thread_local! {
    static PANES: RefCell<HashMap<PaneId, InboxPane>> = RefCell::new(HashMap::new());
}
impl Inbox {
    // A refresh covers one query, not its siblings. Keep their filters for
    // navigation, but don't serve old results or derive a branch from them.
    fn invalidate_related_lists(&mut self) {
        for saved in &mut self.saved {
            saved.needs_refresh = true;
        }
        self.warm = Default::default();
        self.association = None;
    }

    pub(super) fn revisit(&self) {
        if self.active {
            notify(json!({"event":"revisit","window":self.window}));
        }
    }

    fn schedule_revalidation(&mut self) {
        if self.refreshing.is_none() && self.created_to_open.is_none() && self.error.is_none() {
            self.refreshing = self.list.revalidation();
        }
    }

    fn activate(&mut self, list: RequestList, error: Option<String>) {
        let needs_refresh = self.refreshing.is_some();
        self.refreshing = list.revalidation();
        self.saved.push(SavedList {
            list: self.list.replace(&self.api, list),
            error: std::mem::replace(&mut self.error, error),
            needs_refresh,
        });
        self.picker = None;
    }

    fn mark_connected(&mut self) {
        self.active = true;
        self.connection_error = None;
    }

    fn finish_revalidation(&mut self, result: ResultOf<bool>) -> ResultOf<serde_json::Value> {
        match result {
            Ok(false) => return Ok(json!({"more":true})),
            Err(error) => {
                self.refreshing = None;
                return Err(error);
            }
            Ok(true) => self.list = self.refreshing.take().ok_or("Missing refresh")?,
        }
        self.mark_connected();
        self.invalidate_related_lists();
        self.error = None;
        Ok(json!({"review":self.render()}))
    }

    fn initial_query(
        api: &Api,
        pane: &PaneId,
        scope: Filter,
        resume: Option<Resume>,
    ) -> ResultOf<ListQuery> {
        match resume {
            Some(saved) if saved.tag == Resume::tag(&pane.session(api), &saved.query) => {
                saved.query.options.validate()?;
                Ok(saved.query)
            }
            _ => Ok(RequestList::restored_query(api, scope)),
        }
    }
    fn with_list(api: Api, pane: &PaneId, list: RequestList) -> Self {
        let session = pane.session(&api);
        Self {
            creation_key: creation::new_key(&session),
            session,
            active: true,
            connection_error: None,
            window: pane.window,
            picker: None,
            saved: vec![],
            refreshing: None,
            warm: Default::default(),
            association: None,
            pending_label: None,
            list,
            api,
            created_to_open: None,
            visible_requests: Vec::new(),
            error: None,
        }
    }
}

pub(crate) fn run_command(id: &str, ctx: &Invocation) -> Result<(), Error> {
    let (action, key) = match id {
        "open" => return host::reveal_view(VIEW),
        "new-mr" | "current-branch" | "current-files" | "current-unresolved" => {
            ("button", json!(id))
        }
        name if SCOPES.iter().any(|(key, _)| *key == name) => ("scope", json!(id)),
        _ => return Err(Error::NotFound(id.into())),
    };
    let Some(selection) = ctx.git_action_context() else {
        return send_to(action, key, None);
    };
    let project = ctx.project().ok_or(Error::Stale)?;
    let workspace = Workspace::discover(ctx).map_err(Error::Failed)?;
    let [root] = selection.repositories.as_slice() else {
        // The top-level Git popup supplies all roots, even with a repository submenu open.
        if selection.branch.is_some() || selection.repositories.is_empty() {
            return Err(Error::Stale);
        }
        let items: Vec<_> = workspace
            .entries
            .iter()
            .filter(|entry| selection.repositories.contains(&entry.root))
            .map(|entry| openidea_plugin::PickItem {
                key: entry.id.clone(),
                label: entry.caption(),
                description: Some(entry.root.clone()),
            })
            .collect();
        let checkout = match items.as_slice() {
            [] => return Err(Error::Stale),
            [item] => Some(item.key.clone()),
            _ => host::pick(
                tr("Select a Codeup repository", "选择 Codeup 代码库"),
                &items,
            )?,
        };
        return match checkout {
            Some(id) => send_to(action, key, Some(&id)),
            None => Ok(()),
        };
    };
    let route = workspace.entries.iter().find(|r| &r.root == root);
    if route.is_none()
        && (!workspace.entries.is_empty()
            || project
                .vcs_repository_at(".")?
                .is_none_or(|r| &r.root != root))
    {
        return Err(Error::Stale);
    }
    let (action, key) = match (id, selection.branch) {
        ("new-mr", Some(branch)) => (
            "fromBranch",
            json!({"name":branch.name,"remote":branch.remote}),
        ),
        _ => (action, key),
    };
    send_to(action, key, route.map(|entry| entry.id.as_str()))
}
pub(crate) fn send_to(
    action: &str,
    key: serde_json::Value,
    checkout: Option<&str>,
) -> Result<(), Error> {
    // OpenIDEA queues messages for a cold view in the invoking window.
    host::reveal_view(VIEW)?;
    host::post_view_message(VIEW, &{
        let mut event = json!({"event":"command","action":action,"key":key});
        if let Some(id) = checkout {
            event["checkout"] = json!(id);
        }
        event.to_string()
    })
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
        if let Some(branch) = &mut self.association
            && branch
                .mr
                .as_ref()
                .is_some_and(|m| m.identity() == mr.identity())
        {
            branch.mr = (mr.active() && mr.source_branch == branch.name).then(|| mr.clone());
            if self.active {
                monitor::status(self.pending_label.as_deref(), branch.mr.as_ref());
            }
        }
        self.warm = Default::default();
        self.refreshing = None;
        for saved in &mut self.saved {
            // A suspended list can defer its server-side search until it is visible.
            saved.needs_refresh |= saved.list.sync_detail(previous, mr, &api.uid);
        }
        if self.list.sync_detail(previous, mr, &api.uid) {
            self.error = self.list.apply(api, self.list.query.clone()).err();
            if self.error.is_none() {
                self.picker = None;
            }
        }
    }

    pub(super) fn tab_visibility(&mut self, api: &Api, mr: &Mr, visible: bool) {
        if self.api.same_scope(api) && self.track_visibility(mr_key(mr), visible) && self.active {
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

    fn open_detail(
        &mut self,
        mr: Mr,
        state: &InboxState,
        placement: TabPlacement,
        destination: Option<Destination>,
    ) -> ResultOf<()> {
        let key = mr_key(&mr);
        detail::open(
            &self.api,
            mr,
            state,
            &self.session,
            self.window,
            placement,
            destination,
        )?;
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
            self.activity(&mut r);
            r.states = self.list.state_tabs();
            for (id, label) in self.list.filter_controls() {
                let icon = (id == "reset").then_some("undo");
                r.toolbar.push(button(&id, &label, icon));
            }
            if self.list.can_load_more() {
                r.toolbar.push(if self.error.is_some() {
                    button("retry-page", tr("Retry", "重试"), None)
                } else {
                    button(LOAD_MORE, tr("Load more", "加载更多"), None)
                });
            }
            for m in &self.list.rows {
                r.rows.push(super::Row::Request {
                    item: super::group_item(
                        &mr_key(m),
                        &format!("!{}  {}", m.local_id, m.title),
                        Some(crate::report::summary(m)),
                        Some("branch"),
                    ),
                    state: crate::report::state_label(m).into(),
                    author: m.author.name.clone(),
                    source: m.source_branch.clone(),
                    target: m.target_branch.clone(),
                    updated: m.update_time.clone(),
                    conflict: m.active()
                        && m.conflict_check_status.as_deref() == Some("HAS_CONFLICT"),
                    unresolved: m.un_resolved_comment_count,
                    worktree: !self.api.demo()
                        && m.source_project_id == self.api.repo
                        && m.target_project_id == self.api.repo,
                });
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
            r.resume = Some(Resume {
                query: self.list.query.clone(),
                tag: Resume::tag(&self.session, &self.list.query),
            });
            r.list_id = Some(self.list.id);
            [r.count_ticket, r.refresh_ticket] = self.tickets();
            r.status = Some(self.status());
        }
        r.connection_error = self.connection_error.clone();
        r
    }

    fn status(&self) -> String {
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
        status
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
            _ if self.created_to_open.is_none() => Ok(()),
            _ => Err("Unknown action".into()),
        }
    }

    fn current_row(&self, row: &str) -> Result<&Mr, Error> {
        if self.created_to_open.is_some() {
            return Err(Error::Stale);
        }
        self.list
            .rows
            .iter()
            .find(|m| m.target_project_id == self.api.repo && mr_key(m) == row)
            .ok_or(Error::Stale)
    }

    fn select_request(
        &mut self,
        key: &str,
        state: &InboxState,
        placement: TabPlacement,
    ) -> ResultOf<()> {
        self.picker = None;
        self.error = None;
        if self.created_to_open.is_none()
            && let Some(mr) = self.list.rows.iter().find(|m| mr_key(m) == key)
        {
            let mr = self
                .warm
                .detail(&self.api, self.list.id, mr)
                .unwrap_or_else(|| mr.clone());
            self.open_detail(mr, state, placement, None)?;
        }
        Ok(())
    }

    fn accept_created(&mut self, mr: Mr, state: &InboxState) -> ResultOf<()> {
        self.refreshing = None;
        self.association = None;
        for list in
            std::iter::once(&mut self.list).chain(self.saved.iter_mut().map(|s| &mut s.list))
        {
            if list.query.scope != Filter::Pending && list.query.search.is_empty() {
                list.invalidate_other_counts();
                list.include_matching(&mr, &self.api.uid);
            }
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
        self.open_detail(mr.clone(), state, TabPlacement::Active, None)
            .map_err(|error| {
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
                "No Codeup remote found in this project",
                "当前项目未检测到 Codeup 远端",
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
    if matches!(&*state.borrow(), Ok(Some(i)) if !i.active) {
        return;
    }
    notify(json!({"event":"updated","review":snapshot(state)}));
}

pub(super) fn notify(event: serde_json::Value) {
    if let Err(error) = host::post_view_message(VIEW, &event.to_string()) {
        host::log(openidea_plugin::LogLevel::Warn, &error.to_string());
    }
}

#[derive(Deserialize)]
#[serde(tag = "action", content = "key", rename_all = "camelCase")]
enum Action {
    Load,
    Tick,
    Revisit,
    Repository(String),
    Context,
    Arm,
    #[cfg(not(feature = "preview"))]
    ConfirmMcp(String),
    Attach([u32; 4]),
    Check(Option<monitor::Snapshot>),
    Association,
    ReviewWorktree {
        list: u32,
        row: String,
    },
    Release,
    Preload {
        list: u32,
        row: Option<String>,
    },
    Counts(u32),
    Revalidate(u32),
    Scope(String),
    Button(String),
    FromBranch {
        name: String,
        remote: bool,
    },
    Options(crate::model::ListOptions),
    Search(String),
    OpenReview {
        url: String,
        destination: Destination,
    },
    Recall(String),
    Mark {
        row: String,
        read: bool,
    },
    Select(String),
    Beside(String),
    Reference {
        row: String,
        operation: commands::Reference,
    },
    Filter(String),
    Lookup {
        query: String,
        page: usize,
    },
    Apply(Vec<String>),
    SaveLabel {
        name: String,
        description: String,
        color: String,
    },
    ManageLabels,
}
impl Action {
    fn refreshes_context(&self) -> bool {
        matches!(self, Self::Load | Self::Context | Self::Repository(_))
            || matches!(self, Self::Button(id) if id == "refresh")
    }

    fn placement(&self) -> TabPlacement {
        if matches!(self, Self::Beside(_)) {
            TabPlacement::BesideRight
        } else {
            TabPlacement::Active
        }
    }
}
#[derive(Deserialize)]
struct Request {
    id: u32,
    window: [u32; 4],
    resume: Option<Resume>,
    checkout: Option<String>,
    #[serde(flatten)]
    command: Action,
}

impl Inbox {
    fn handle_picker(&mut self, command: Action) -> ResultOf<serde_json::Value> {
        use Action::*;
        if self.created_to_open.is_some() {
            return Err("Filter unavailable".into());
        }
        let picker = self.picker.as_mut().ok_or("Reopen the filter")?;
        match command {
            SaveLabel {
                name,
                description,
                color,
            } => picker.create_label(&self.api, &name, &description, &color),
            ManageLabels => {
                picker.manage_labels(&self.api)?;
                Ok(serde_json::Value::Null)
            }
            _ => Err("Unexpected command".into()),
        }
    }
}

impl InboxPane {
    // A pending intent belongs to the account, repository, window and query
    // that produced it, even when the host has reclaimed the WebView.
    fn can_resume(&self, previous: Option<&str>) -> bool {
        let slot = self.state.borrow();
        let Ok(Some(inbox)) = &*slot else {
            return false;
        };
        previous.is_none_or(|tag| tag == Resume::tag(&inbox.session, &inbox.list.query))
    }

    fn scope_key(&self, key: &PaneId) -> String {
        let mut name = format!("inbox.scope.{}", key.project);
        if let Some(id) = &self.workspace.selected {
            name.push('.');
            name.push_str(id);
        }
        name
    }

    // Editors hold weak references to their own inbox, including while another
    // checkout is visible. Reuse it only after revalidating the API identity.
    fn switch(&mut self, next: Workspace) -> bool {
        self.parked
            .retain(|id, _| next.entries.iter().any(|r| r.id == *id));
        let changed = self.workspace.selected != next.selected;
        if changed {
            if let Some(id) = &self.workspace.selected
                && next.entries.iter().any(|r| &r.id == id)
                && let Ok(Some(inbox)) = &mut *self.state.borrow_mut()
            {
                detail::inline::retire(inbox.window);
                inbox.association = None;
                inbox.active = false;
                inbox.picker = None;
                inbox.refreshing = None;
                self.parked.insert(id.clone(), self.state.clone());
            }
            self.state = next
                .selected
                .as_ref()
                .and_then(|id| self.parked.remove(id))
                .unwrap_or_else(|| Rc::new(RefCell::new(Ok(None))));
        }
        self.workspace = next;
        changed
    }

    fn branch_remotes(
        &self,
        ctx: &Invocation,
        action: &Action,
    ) -> Result<Vec<(String, String)>, Error> {
        if !matches!(action, Action::FromBranch { .. }) {
            return Ok(Vec::new());
        }
        let project = ctx.project().ok_or(Error::Stale)?;
        match self.workspace.current() {
            Some(entry) => Ok(entry.info(&project).map_err(Error::Failed)?.remotes),
            None => project.vcs_remotes(),
        }
    }

    fn open_creation(
        &self,
        inbox: &Inbox,
        source: Option<crate::api::Branch>,
    ) -> Result<(), Error> {
        let pane = Rc::downgrade(&self.state);
        let api = inbox.api.clone();
        creation::open(
            &inbox.creation_key,
            &inbox.api,
            source,
            move |mr, origin| {
                let state = pane.upgrade().ok_or(Error::Stale)?;
                let mut borrowed = state.borrow_mut();
                let Ok(Some(inbox)) = &mut *borrowed else {
                    return Err(Error::Stale);
                };
                if !inbox.api.same_scope(&api) {
                    return Err(Error::Stale);
                }
                if matches!(origin, creation::Origin::Existing) {
                    return inbox
                        .open_detail(mr, &state, TabPlacement::Active, None)
                        .map_err(Error::Failed);
                }
                if !cfg!(feature = "preview") {
                    commands::created(&mr);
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

    fn restore_scope(&mut self, scope_key: &str) -> Result<(), Error> {
        let saved = host::storage::get(scope_key)?;
        let default = if cfg!(feature = "preview") {
            Filter::All
        } else {
            Filter::Mine
        };
        self.scope = SCOPES
            .iter()
            .find(|(id, _)| Some(*id) == saved.as_deref())
            .map_or(default, |v| v.1);
        Ok(())
    }

    fn dispatch(
        &mut self,
        command: Action,
        remotes: &[(String, String)],
    ) -> Result<serde_json::Value, Error> {
        let placement = command.placement();
        match command {
            Action::Revalidate(_)
            | Action::Counts(_)
            | Action::Load
            | Action::Context
            | Action::Repository(_)
            | Action::Release => {
                unreachable!()
            }
            Action::Tick | Action::Revisit => {
                let revisit = matches!(command, Action::Revisit) && !cfg!(feature = "preview");
                if revisit {
                    detail::revisit(&self.state);
                }
                if (revisit || monitor::automatic())
                    && let Ok(Some(i)) = &mut *self.state.borrow_mut()
                    && i.refreshing.is_none()
                    && i.created_to_open.is_none()
                {
                    // A scheduled check must actually read the pending list,
                    // even if another tab just updated the cached summary.
                    i.refreshing = Some(RequestList::empty(i.list.query.clone()));
                }
            }
            Action::FromBranch { name, remote } => {
                let slot = self.state.borrow();
                if let Some(inbox) = slot.as_ref().map_err(|e| Error::Failed(e.clone()))? {
                    let source = inbox
                        .api
                        .selected_branch(remotes, &name, remote)
                        .map_err(Error::Failed)?;
                    self.open_creation(inbox, Some(source))?;
                }
            }
            Action::Button(id) if id == "clear-history" => {
                let slot = self.state.borrow();
                let Ok(Some(inbox)) = &*slot else {
                    return Err(Error::Stale);
                };
                inbox.clear_history().map_err(Error::Failed)?;
            }
            Action::Button(id) => {
                let mut slot = self.state.borrow_mut();
                if let Some(inbox) = slot.as_mut().map_err(|e| Error::Failed(e.clone()))? {
                    if id == "new-mr" && inbox.created_to_open.is_none() {
                        self.open_creation(inbox, None)?;
                    } else if let Err(e) = inbox.handle_button(&id, &self.state) {
                        inbox.error = Some(e);
                    }
                }
            }
            Action::Mark { row, read } => {
                let slot = self.state.borrow();
                let Ok(Some(inbox)) = &*slot else {
                    return Err(Error::Stale);
                };
                activity::mark(&inbox.api, inbox.current_row(&row)?, read)
                    .map_err(Error::Failed)?;
            }
            Action::Reference { row, operation } => {
                let slot = self.state.borrow();
                let Ok(Some(inbox)) = &*slot else {
                    return Err(Error::Stale);
                };
                if inbox.api.demo() || inbox.created_to_open.is_some() {
                    return Err(Error::Stale);
                }
                operation.run(inbox, &row)?;
                return Ok(serde_json::Value::Null);
            }
            Action::Select(key) | Action::Beside(key) => {
                let mut slot = self.state.borrow_mut();
                if let Some(inbox) = slot.as_mut().map_err(|e| Error::Failed(e.clone()))? {
                    inbox
                        .select_request(&key, &self.state, placement)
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
        Ok(self.response())
    }

    fn response(&self) -> serde_json::Value {
        let scopes = SCOPES.map(
            |(id, scope)| json!({"id":id,"label":scope_label(scope),"selected":scope==self.scope}),
        );
        let repositories: Vec<_> = self
            .workspace
            .entries
            .iter()
            .map(|r| json!({"id":r.id,"label":r.label(),"directory":r.directory(),"path":r.path}))
            .collect();
        json!({"review":snapshot(&self.state),"repositories":repositories,"checkout":self.workspace.selected,"locale":host::locale(),"scopes":scopes,"connected":!cfg!(feature="preview"),"automatic":monitor::automatic()})
    }
}

pub(super) fn handle(event: ViewEvent, ctx: &Invocation) -> Result<(), Error> {
    let ViewEvent::Message(text) = event else {
        return Ok(());
    };
    let Request {
        id,
        window,
        resume,
        checkout,
        command,
    } = serde_json::from_str(&text).map_err(|e| Error::Invalid(e.to_string()))?;
    let key = PaneId::new(ctx, window)?;
    let mut scope_key = String::new();

    let owner = Owner::Inbox(key.clone());
    #[cfg(not(feature = "preview"))]
    if let Action::ConfirmMcp(token) = command {
        return owner.send_reply(id, crate::mcp::confirm(ctx, &key, &token));
    }
    if let Action::Arm = command {
        return owner.send_reply(
            id,
            monitor::arm(window)
                .map(|()| serde_json::Value::Null)
                .map_err(|e| e.to_string()),
        );
    }
    if let Action::Attach(previous) = command {
        // A restored tab retains its original nonce. The host delivers its
        // handshake only to the inbox mounted in that same desktop window.
        let old = PaneId {
            window: previous,
            ..key.clone()
        };
        if old != key && old.state().is_none() {
            PANES.with_borrow(|panes| {
                if let Some(pane) = panes.get(&key) {
                    for state in std::iter::once(&pane.state).chain(pane.parked.values()) {
                        if let Ok(Some(inbox)) = &mut *state.borrow_mut() {
                            for selected in detail::bind(&old.session(&inbox.api), state) {
                                inbox.track_visibility(selected, true);
                            }
                            if inbox.active {
                                notify(json!({"event":"selection","selected":inbox.visible_requests.last()}));
                            }
                        }
                    }
                }
            });
        }
        return owner.send_reply(id, Ok(serde_json::Value::Null));
    }
    let disconnected = key.state().is_some_and(
        |state| matches!(&*state.borrow(), Ok(Some(i)) if i.connection_error.is_some()),
    );
    let command = if disconnected {
        match command {
            Action::Tick | Action::Revisit => Action::Context,
            Action::Release | Action::Revalidate(_) => command,
            _ if command.refreshes_context() => command,
            _ => return owner.send_reply(id, Err(crate::actions::stale())),
        }
    } else {
        command
    };
    if let Action::Association = command {
        if cfg!(feature = "preview") || key.state().is_none() {
            return owner.send_reply(id, Ok(serde_json::Value::Null));
        }
        let focused = ctx.editor().map(|e| e.path().to_owned());
        owner.start(Lane::Association, id, |io| async move {
            branch::associate(&key, &io, focused).await
        });
        return Ok(());
    }
    if let Action::ReviewWorktree { list, row } = command {
        owner.start(Lane::Worktree, id, |io| async move {
            let lookup = |i: &mut Inbox| {
                if i.list.id != list || i.api.demo() {
                    return Err(crate::actions::stale());
                }
                let mr = i.current_row(&row).map_err(|e| e.to_string())?;
                if mr.source_project_id != i.api.repo {
                    return Err(crate::actions::stale());
                }
                Ok((i.api.clone(), mr.clone()))
            };
            let (api, mr) = navigation::edit(&key, lookup)?;
            let review = super::ReviewState::read(&api, &io, &mr, false).await?;
            let (live, shown) = navigation::edit(&key, lookup)?;
            if !live.same_scope(&api) || shown.identity() != review.mr.identity() {
                return Err(crate::actions::stale());
            }
            crate::git::worktree::open(&api, &review.mr, &review.pair.right)?;
            Ok(serde_json::Value::Null)
        });
        return Ok(());
    }
    if let Action::Check(previous) = command {
        if !cfg!(feature = "preview") {
            monitor::check(key, id, previous);
            return Ok(());
        }
        return owner.send_reply(id, Ok(serde_json::Value::Null));
    }
    if matches!(command, Action::Release) {
        detail::inline::retire(window);
        monitor::cancel(window);
        owner.cancel(&[]);
    }

    let mut navigation = None;
    let result = PANES.with(|panes| {
        let mut panes = panes.borrow_mut();
        if matches!(command, Action::Release) {
            panes.remove(&key);
            return Ok(serde_json::Value::Null);
        }
        let cold = !panes.contains_key(&key);
        if cold
            && matches!(
                command,
                Action::Counts(_) | Action::Revalidate(_) | Action::Preload { .. }
            )
        {
            return Ok(serde_json::Value::Null);
        }
        let pane = panes.entry(key.clone()).or_insert_with(|| InboxPane {
            scope: Filter::Mine,
            workspace: Workspace::default(),
            parked: HashMap::new(),
            state: Rc::new(RefCell::new(Ok(None))),
        });
        if matches!(
            command,
            Action::Reference { .. } | Action::Mark { .. } | Action::Recall(_)
        ) || matches!(&command,Action::Button(id) if id=="clear-history")
        {
            let previous = resume.as_ref().ok_or(Error::Stale)?;
            if !cold && !pane.can_resume(Some(&previous.tag)) {
                return Err(Error::Stale);
            }
        }
        let switching = matches!(command, Action::Repository(_));
        let refresh = command.refreshes_context()
            || (cold && matches!(command, Action::Tick | Action::Revisit));
        let login =
            matches!(&command,Action::Button(s) if s=="login") && pane.state.borrow().is_err();
        if cold || refresh || login {
            if login && let Err(error) = super::login() {
                *pane.state.borrow_mut() = Err(error);
                return Ok(pane.response());
            }
            let workspace = Workspace::discover(ctx);
            let mut changed = false;
            let project = match workspace {
                Ok(mut workspace) => {
                    if cold
                        && !refresh
                        && !login
                        && let Some(id) = &checkout
                    {
                        workspace.select(id).map_err(Error::Failed)?;
                    } else if let Action::Repository(id) = &command {
                        if !id.is_empty() {
                            workspace.select(id).map_err(Error::Failed)?;
                        }
                    } else if let Some(id) = checkout.as_ref().or(pane.workspace.selected.as_ref())
                        && workspace.entries.iter().any(|r| &r.id == id)
                    {
                        workspace.select(id).map_err(Error::Failed)?;
                    }
                    if pane.workspace.selected != workspace.selected {
                        owner.cancel(&[
                            Lane::Monitor,
                            Lane::Picker,
                            Lane::List,
                            Lane::Association,
                            Lane::Worktree,
                        ]);
                        if let Ok(Some(inbox)) = &*pane.state.borrow() {
                            for ticket in inbox.tickets().into_iter().flatten() {
                                owner.cancel(&[Lane::Background(ticket)]);
                            }
                        }
                        monitor::status(None, None);
                    }
                    changed = pane.switch(workspace);
                    pane.workspace.project(ctx)
                }
                Err(error) => Err(error),
            };
            scope_key = pane.scope_key(&key);
            if changed || cold || matches!(command, Action::Load) {
                pane.restore_scope(&scope_key)?;
            }
            let remotes = pane.branch_remotes(ctx, &command)?;
            navigation = Some(navigation::Plan::Refresh(Box::new(navigation::Restore {
                project,
                resume,
                context_changed: switching || matches!(command, Action::Context),
                intent: (!refresh && !login).then_some(command),
                remotes,
            })));
            return Ok(serde_json::Value::Null);
        }
        if checkout != pane.workspace.selected {
            return Err(Error::Stale);
        }
        scope_key = pane.scope_key(&key);
        let remotes = pane.branch_remotes(ctx, &command)?;
        if navigation::Plan::handles(&command) {
            navigation = Some(navigation::Plan::Action(command));
            return Ok(serde_json::Value::Null);
        }
        if matches!(command, Action::Select(_) | Action::Beside(_)) {
            owner.cancel(&[Lane::WarmDetail]);
        }
        pane.dispatch(command, &remotes)
    });
    if let Some(plan) = navigation {
        plan.start(owner, id, scope_key);
        return Ok(());
    }

    owner.send_reply(id, result.map_err(|e| e.to_string()))
}

#[derive(Serialize, Deserialize, Clone)]
pub(crate) struct Destination {
    pub page: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<FileTarget>,
}

impl Destination {
    fn page(name: &str) -> Self {
        Self {
            page: name.into(),
            target: None,
        }
    }
}

#[derive(Serialize, Deserialize, Clone)]
pub(crate) struct FileTarget {
    pub path: String,
    pub line: Option<u32>,
    pub side: Option<openidea_plugin::ReviewSide>,
}
