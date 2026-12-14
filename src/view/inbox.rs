//! One list mount per scope. Re-resolve the project on each refresh.
use super::{button, detail, group, mr_key};
use crate::{
    ResultOf,
    api::Api,
    creation,
    inbox::RequestList,
    model::{Filter, Mr},
    tr,
};
use openidea_plugin::{change_review::*, host};
use std::{cell::RefCell, rc::Rc};

pub(super) type InboxResult = ResultOf<Option<Inbox>>;
pub(super) type InboxState = Rc<RefCell<InboxResult>>;
pub(super) struct InboxPane {
    view: &'static str,
    filter: Filter,
    state: InboxState,
}

const MINE_VIEW: &str = "codeup-mine";
const REVIEW_SCOPES: [(&str, Filter); 3] = [
    (MINE_VIEW, Filter::Mine),
    ("codeup-pending", Filter::Pending),
    ("codeup", Filter::All),
];
const LOAD_MORE: &str = "openidea.loadMore";

pub(super) struct Inbox {
    creation_key: String,
    api: Api,
    list: RequestList,
    created_to_open: Option<Mr>,
    seen_creation: Option<(u64, u64)>,
    error: Option<String>,
}
// The grouped tabs are separate mounts. Share the most recent confirmed
// creation with lists for the same account and repository.
struct CreationNotice {
    org: String,
    user: String,
    mr: Mr,
}
thread_local! {
    static LAST_CREATED: RefCell<Option<CreationNotice>> = const { RefCell::new(None) };
}

fn load_inbox(ctx: &Invocation, filter: Filter) -> InboxResult {
    let api = Api::for_project(&openidea_plugin::Invocation::__new(ctx))?;
    Inbox::new(api, filter)
}

impl Inbox {
    fn new(api: Option<Api>, filter: Filter) -> InboxResult {
        let Some(api) = api else { return Ok(None) };
        Ok(Some(Self {
            creation_key: creation::new_key(),
            list: RequestList::restore(&api, filter)?,
            api,
            created_to_open: None,
            seen_creation: LAST_CREATED.with(|slot| {
                slot.borrow()
                    .as_ref()
                    .map(|notice| (notice.mr.target_project_id, notice.mr.local_id))
            }),
            error: None,
        }))
    }
}

fn refresh() -> Button {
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
    pub(super) fn sync_detail(&mut self, api: &Api, mr: &Mr) {
        if self.api.same_scope(api) {
            self.list.update_row(mr.clone(), &api.uid);
        }
    }

    fn render(&self) -> Review {
        let mut r = Review {
            rows: vec![],
            toolbar: vec![],
            status: None,
            grouping: Grouping::Directory,
        };
        let scope = if self.api.demo() {
            tr("Sample", "示例")
        } else {
            "Codeup"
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
            if mr.url().is_ok() && !self.api.demo() {
                r.toolbar.push(button(
                    "created-web",
                    tr("Open in Codeup", "在云效打开"),
                    Some("external-link"),
                ));
            }
            r.status = Some(tr("Merge request created", "合并请求已创建").into());
        } else {
            r.toolbar.push(refresh());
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
                "{scope} · #{project} · {} · {} {}",
                scope_label(list.query.scope),
                tr("Loaded", "已加载"),
                list.rows.len()
            );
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
    fn act(&mut self, event: Event, pane: &InboxPane) -> ResultOf<()> {
        self.error = None;
        match event {
            Event::Tree(ViewEvent::Button(id)) => match id.as_str() {
                "leave-creation" => {
                    self.created_to_open = None;
                    Ok(())
                }
                "open-created" => self.open_created(pane.view, &pane.state),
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
                    if let Some(query) = self.list.choose(&self.api, action)? {
                        if action == "search"
                            && let Some(mr) = self.api.request_reference(&query.search)?
                        {
                            return detail::open(&self.api, &mr, pane.view, &pane.state);
                        }
                        self.list.apply(&self.api, query)?;
                    }
                    Ok(())
                }
                _ => Err("Unknown action".into()),
            },
            Event::Tree(ViewEvent::Select(key)) if self.created_to_open.is_none() => {
                if let Some(mr) = self.list.rows.iter().find(|m| mr_key(m) == key) {
                    detail::open(&self.api, mr, pane.view, &pane.state)?;
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn sync_created(&mut self) {
        if !self.list.query.search.is_empty() || self.list.query.scope == Filter::Pending {
            return;
        }
        LAST_CREATED.with(|slot| {
            let latest = slot.borrow();
            let Some(notice) = latest.as_ref().filter(|latest| {
                latest.org == self.api.org
                    && latest.user == self.api.uid
                    && self.api.repo == latest.mr.target_project_id
            }) else {
                return;
            };
            let identity = (notice.mr.target_project_id, notice.mr.local_id);
            if self.seen_creation == Some(identity) {
                return;
            }
            self.seen_creation = Some(identity);
            if self
                .list
                .rows
                .iter()
                .any(|row| (row.target_project_id, row.local_id) == identity)
            {
                return;
            }
            if self.list.query.matches(&notice.mr, &self.api.uid) {
                self.list.rows.insert(0, notice.mr.clone());
                self.list.invalidate_counts();
            }
        });
    }

    fn accept_created(&mut self, mr: Mr, view: &'static str, state: &InboxState) -> ResultOf<()> {
        LAST_CREATED.with(|slot| {
            *slot.borrow_mut() = Some(CreationNotice {
                org: self.api.org.clone(),
                user: self.api.uid.clone(),
                mr: mr.clone(),
            })
        });
        self.created_to_open = Some(mr);
        self.sync_created();
        host::refresh_view(MINE_VIEW);
        self.open_created(view, state)
    }

    fn open_created(&mut self, view: &'static str, state: &InboxState) -> ResultOf<()> {
        let mr = self
            .created_to_open
            .as_ref()
            .ok_or("No created merge request")?;
        detail::open(&self.api, mr, view, state).map_err(|error| {
            format!(
                "{} !{} · {error}",
                tr("Created, but could not load", "已创建，但暂时无法加载"),
                mr.local_id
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
        toolbar: vec![refresh()],
        status: None,
        grouping: Grouping::Directory,
    }
}

impl InboxPane {
    pub(super) fn open(id: String, ctx: &Invocation) -> Result<Self, Error> {
        let (view, filter) = REVIEW_SCOPES
            .into_iter()
            .find(|(name, _)| *name == id)
            .ok_or(Error::NotFound(id))?;
        Ok(Self {
            view,
            filter,
            state: Rc::new(RefCell::new(load_inbox(ctx, filter))),
        })
    }

    pub(super) fn render(&self) -> Review {
        match &mut *self.state.borrow_mut() {
            Ok(None) => unlinked_project(),
            Ok(Some(s)) => {
                s.sync_created();
                s.render()
            }
            Err(e) => Review {
                rows: vec![group("error", e, None, None)],
                toolbar: vec![
                    refresh(),
                    #[cfg(not(feature = "preview"))]
                    button("login", tr("Sign in to Yunxiao", "登录云效"), None),
                ],
                status: None,
                grouping: Grouping::Directory,
            },
        }
    }

    pub(super) fn handle(&self, event: Event, ctx: &Invocation) -> Result<(), Error> {
        let mut slot = self.state.borrow_mut();
        #[cfg(not(feature = "preview"))]
        if slot.is_err() && matches!(&event, Event::Tree(ViewEvent::Button(id)) if id == "login") {
            *slot = crate::auth::login().and_then(|()| load_inbox(ctx, self.filter));
            return Ok(());
        }
        if matches!(&event, Event::Tree(ViewEvent::Button(id)) if id == "refresh") {
            let next = Api::for_project(&openidea_plugin::Invocation::__new(ctx));
            match (next, slot.as_mut()) {
                (Ok(Some(api)), Ok(Some(inbox))) if inbox.api.same_scope(&api) => {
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
                (result, _) => *slot = result.and_then(|api| Inbox::new(api, self.filter)),
            }
            return Ok(());
        }
        let Some(s) = slot.as_mut().map_err(|e| Error::Failed(e.clone()))? else {
            return Ok(());
        };
        if matches!(&event, Event::Tree(ViewEvent::Button(id)) if id == "new-mr")
            && s.created_to_open.is_none()
        {
            let pane = Rc::downgrade(&self.state);
            let view = self.view;
            let api = s.api.clone();
            return creation::open(&s.creation_key, &s.api, move |mr| {
                let state = pane.upgrade().ok_or(openidea_plugin::Error::Stale)?;
                let mut borrowed = state.borrow_mut();
                let Ok(Some(inbox)) = &mut *borrowed else {
                    return Err(openidea_plugin::Error::Stale);
                };
                if !inbox.api.same_scope(&api) {
                    return Err(openidea_plugin::Error::Stale);
                }
                let result = inbox.accept_created(mr, view, &state);
                inbox.error = result.as_ref().err().cloned();
                drop(borrowed);
                host::refresh_view(view);
                if result.is_err() {
                    host::reveal_view(view)?;
                }
                result.map_err(openidea_plugin::Error::Failed)
            })
            .map_err(|e| Error::Failed(e.to_string()));
        }
        let selected = matches!(&event, Event::Tree(ViewEvent::Select(_)));
        if let Err(e) = s.act(event, self) {
            if selected {
                return Err(Error::Failed(e));
            }
            s.error = Some(e);
        }
        Ok(())
    }
}
