//! One session per keyed editor. Review commands are bound to its current revision.
mod diff;
use super::{
    inbox::{InboxResult, InboxState},
    *,
};
pub(crate) use diff::diff_action;
use openidea_plugin::views::{TabBadge, ViewEvent as TabEvent, WebTab, WebTabPatch};
use serde_json::{Value, json};
use std::{collections::HashMap, rc::Weak};

pub(crate) const TAB: &str = "mr-detail";
struct Editor {
    api: Api,
    request: Mr,
    tab_title: String,
    badge_count: Option<u64>,
    tab_key: String,
    diff_session: u64,
    choices: creation::Session,
    review: Option<ReviewState>,
    commits: Option<Vec<Commit>>,
    revision: u32,
    list: Weak<RefCell<InboxResult>>,
}
type Session = Rc<RefCell<Editor>>;
thread_local! {
    // None records a mounted tab that asked to load after a plugin reload.
    static EDITORS: RefCell<HashMap<String, Option<Session>>> = RefCell::new(HashMap::new());
}

fn tab_title(mr: &Mr) -> String {
    format!(
        "!{} · {}",
        mr.local_id,
        mr.title
            .replace(char::is_control, " ")
            .chars()
            .take(52)
            .collect::<String>()
    )
}

pub(super) fn open(api: &Api, mr: Mr, inbox: &InboxState, session: &str) -> ResultOf<()> {
    let key = format!("{session}:{}", api.request_key(&mr));
    let title = tab_title(&mr);
    let diff_session = getrandom::u64().map_err(|e| e.to_string())?;
    let mut tab = WebTab::new(TAB, &key, &title);
    tab.params = Some(json!({"locale":host::locale(),"sample":api.demo()}).to_string());
    host::open_web_tab(&tab).map_err(|e| e.to_string())?;
    let reconnect = EDITORS.with(|tabs| {
        let mut tabs = tabs.borrow_mut();
        let waiting = matches!(tabs.get(&key), Some(None));
        let editor = tabs.entry(key.clone()).or_default().get_or_insert_with(|| {
            let mut scoped = api.clone();
            scoped.repo = mr.target_project_id;
            Rc::new(RefCell::new(Editor {
                choices: creation::Session::new(scoped.clone()),
                api: scoped,
                request: mr,
                tab_title: String::new(),
                badge_count: None,
                tab_key: key.clone(),
                diff_session,
                review: None,
                commits: None,
                revision: 0,
                list: Weak::new(),
            }))
        });
        let mut editor = editor.borrow_mut();
        editor.tab_title = title;
        // Opening an existing keyed tab replaces its badge even when the page stays mounted.
        editor.badge_count = None;
        editor.sync_badge();
        editor.list = Rc::downgrade(inbox);
        waiting
    });
    if reconnect && let Err(error) = host::post_tab_message(TAB, &key, r#"{"event":"reconnected"}"#)
    {
        EDITORS.with(|tabs| tabs.borrow_mut().insert(key, None));
        return Err(error.to_string());
    }
    Ok(())
}

#[derive(Deserialize)]
struct Request {
    id: u32,
    revision: u32,
    #[serde(flatten)]
    action: Action,
}
#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "camelCase")]
enum Action {
    Load,
    Review {
        command: ReviewCommand,
    },
    Compare {
        left: String,
        right: String,
    },
    Files {
        locate: Option<String>,
    },
    Commits,
    Commit {
        sha: String,
    },
    Checks,
    CommitDetails {
        sha: String,
    },
    CopySha {
        sha: String,
    },
    Markdown {
        text: String,
    },
    StepThread {
        unresolved: bool,
        backward: bool,
    },
    Comments {
        unresolved: bool,
    },
    Activity,
    Drafts,
    EditComment {
        key: String,
        draft: bool,
        edit: crate::api::CommentEdit,
    },
    Web,
    ResolveConflicts,
    Archive {
        file: crate::actions::Archive,
    },
    Description,
    AttachedLabels,
    KnownWorkItems,
    LinkedItem {
        #[serde(rename = "itemId")]
        item_id: String,
    },
    WorkItemRelation {
        #[serde(rename = "itemId")]
        item_id: String,
    },
    Picker {
        picker: creation::Action,
    },
    Change {
        change: crate::actions::Change,
    },
    Comment {
        content: String,
        patch: String,
        publication: crate::api::Publication,
    },
}

impl Editor {
    fn set_visible(&self, visible: bool) {
        if let Some(state) = self.list.upgrade()
            && let Ok(Some(inbox)) = &mut *state.borrow_mut()
        {
            inbox.tab_visibility(&self.api, &self.request, visible);
        }
    }

    fn sync_badge(&mut self) {
        let count = self
            .review
            .as_ref()
            .and_then(|r| r.mr.un_resolved_comment_count)
            .filter(|&n| n > 0);
        if count == self.badge_count {
            return;
        }
        let result = match count {
            Some(n) => {
                let label = if n > 99 {
                    "99+".to_owned()
                } else {
                    n.to_string()
                };
                let tooltip = format!("{} {n}", tr("Unresolved comments", "待解决评论"));
                host::set_web_tab_badge(
                    TAB,
                    &self.tab_key,
                    TabBadge::Warning,
                    Some(&label),
                    Some(&tooltip),
                )
            }
            None => host::set_web_tab_badge(TAB, &self.tab_key, TabBadge::None, None, None),
        };
        match result {
            Ok(()) => self.badge_count = count,
            Err(error) => host::log(openidea_plugin::LogLevel::Warn, &error.to_string()),
        }
    }

    fn sync_summary(&mut self) {
        self.sync_badge();
        let Some(review) = &self.review else { return };
        if let Some(state) = self.list.upgrade() {
            if let Ok(Some(inbox)) = &mut *state.borrow_mut() {
                inbox.sync_detail(&self.api, &self.request, &review.mr);
            }
            inbox::publish(&state);
        }
    }

    fn discussion_changed(&mut self) {
        let Some(r) = &self.review else {
            return;
        };
        let event = json!({"event":"discussionChanged","revision":self.revision,
                        "comments":r.mr.total_comment_count,"unresolved":r.mr.un_resolved_comment_count});
        self.sync_summary();
        host::refresh_view(NATIVE);
        if host::post_tab_message(TAB, &self.tab_key, &event.to_string()).is_err() {
            host::notify(
                NotificationLevel::Warning,
                "Codeup",
                tr(
                    "Discussion saved. Refresh the request.",
                    "讨论已保存，请刷新合并请求。",
                ),
            );
        }
    }

    fn run(&mut self, request: Request) -> ResultOf<Value> {
        let api = &self.api;
        if matches!(request.action, Action::Web) {
            host::open_url(self.request.url()?).map_err(|e| e.to_string())?;
            return Ok(Value::Null);
        }
        if matches!(request.action, Action::Load) {
            let mut review = ReviewState::new(api, &self.request)?;
            if review.mr.state().is_none() {
                review.mr.status = self.request.state().map(str::to_owned);
            }
            if review.mr.labels.is_none() {
                review.mr.labels.clone_from(&self.request.labels);
            }
            let title = tab_title(&review.mr);
            if title != self.tab_title {
                let patch = WebTabPatch {
                    title: Some(title.clone()),
                    ..Default::default()
                };
                match host::update_web_tab(TAB, &self.tab_key, &patch) {
                    Ok(()) => self.tab_title = title,
                    Err(error) => host::log(openidea_plugin::LogLevel::Warn, &error.to_string()),
                }
            }
            self.review = Some(review);
            self.commits = None;
        } else if request.revision != self.revision {
            return Err(tr(
                "Comparison changed. Refresh the request.",
                "对比已变更，请刷新合并请求。",
            )
            .into());
        }
        let r = self.review.as_mut().ok_or("Review is not loaded")?;
        let compare = matches!(request.action, Action::Compare { .. });
        let snapshot = matches!(
            request.action,
            Action::Load | Action::Compare { .. } | Action::Comment { .. }
        );
        let find_commit = |sha: &str| {
            self.commits
                .iter()
                .flatten()
                .find(|c| c.id == sha)
                .ok_or("Unknown commit")
        };
        match request.action {
            Action::Load => {}
            Action::Review {
                command: ReviewCommand::Native,
            } => {
                return inbox::show_native(
                    &self.list,
                    api,
                    Target::Detail(self.tab_key.clone(), self.revision),
                );
            }
            Action::Review {
                command: ReviewCommand::Open { ref key },
            } if r.open_review(api, self.diff_session, self.revision, key)? => {
                return Ok(Value::Null);
            }
            Action::Review { command } => {
                let (data, wrote) = r.run(api, command)?;
                if wrote {
                    self.discussion_changed();
                }
                return Ok(data);
            }
            Action::Markdown { text } => {
                return crate::markdown::render(&text).map(|html| json!({"html":html}));
            }
            Action::CopySha { sha } if crate::api::is_full_sha(&sha) => {
                find_commit(&sha)?;
                host::copy_to_clipboard(&sha).map_err(|e| e.to_string())?;
                return Ok(Value::Null);
            }
            Action::CommitDetails { sha } => {
                let c = find_commit(&sha)?;
                return Ok(
                    json!({"message":crate::api::commit_body(Some(&c.title), c.message.as_deref())}),
                );
            }
            Action::StepThread {
                unresolved,
                backward,
            } => {
                if !matches!(&r.mode, Mode::Comments(d) if d.unresolved == unresolved) {
                    r.load_discussion(api, unresolved)?;
                }
                if let Mode::Comments(d) = &mut r.mode {
                    r.selected_thread = d.step(r.selected_thread.as_deref(), backward);
                }
            }
            Action::Compare { left, right } => r.compare(api, &left, &right)?,
            Action::Files { locate } => {
                if let Some(key) = locate {
                    if !r.files.keys.contains(&key) {
                        return Err("Unknown comparison".into());
                    }
                } else if matches!(r.mode, Mode::Files) {
                    return Ok(json!({"revision":self.revision}));
                }
                r.mode = Mode::Files;
                r.cache = None;
            }
            Action::Commits => {
                let commits = api.commits(&r.mr, &r.patches)?;
                let data = commits.iter().map(crate::detail::commit_row).collect();
                self.commits = Some(commits);
                return Ok(Value::Array(data));
            }
            Action::Commit { sha } => {
                r.commit(api, find_commit(&sha)?.clone())?;
            }
            Action::Activity => {
                let comments = api.comments(&r.mr, false)?;
                return Ok(Value::Array(
                    comments
                        .iter()
                        .map(|c| crate::detail::comment_row(c, &api.uid))
                        .collect(),
                ));
            }
            Action::Drafts => {
                let drafts = api.drafts(&r.mr)?;
                return Ok(Value::Array(
                    drafts
                        .iter()
                        .map(|c| crate::detail::comment_row(c, &api.uid))
                        .collect(),
                ));
            }
            Action::EditComment { key, draft, edit } => {
                api.edit_comment(&r.mr, &key, draft, &edit)?;
                self.revision += 1;
                host::refresh_view(NATIVE);
                return Ok(json!({"saved":true}));
            }
            Action::Checks => {
                return Ok(crate::report::overview(api, &r.mr, &r.pair));
            }
            Action::Comments { unresolved } => r.load_discussion(api, unresolved)?,
            Action::ResolveConflicts if !matches!(r.mode, Mode::Commit(..)) => {
                let opened = crate::conflict::resolve(api, &r.mr, &r.pair)?;
                return Ok(json!({"opened":opened}));
            }
            Action::Archive { file } => {
                host::open_url(&file.url(&r.mr, &r.pair)?).map_err(|e| e.to_string())?;
                return Ok(Value::Null);
            }
            Action::Description => return Ok(json!(r.mr.description)),
            Action::KnownWorkItems => return Ok(json!(api.known_items(&r.mr)?)),
            Action::LinkedItem { item_id } => {
                let Some((row, relation)) = api.linked_item(&r.mr, &item_id)? else {
                    return Ok(Value::Null);
                };
                self.choices.work_items.insert(item_id);
                return Ok(json!({"row":row,"relation":relation}));
            }
            Action::WorkItemRelation { item_id }
                if r.mr.active() && self.choices.work_items.contains(&item_id) =>
            {
                let relation = api.relation(&r.mr, &item_id)?;
                if relation.is_some() {
                    api.remember_items(&r.mr, std::slice::from_ref(&item_id), None);
                }
                return Ok(json!({"relation":relation}));
            }
            Action::AttachedLabels => {
                let labels = api.attached_labels(&r.mr)?;
                if !r
                    .mr
                    .labels
                    .iter()
                    .flatten()
                    .map(|l| &l.id)
                    .eq(labels.iter().map(|l| &l.id))
                {
                    r.mr.labels = Some(
                        labels
                            .iter()
                            .map(|l| LabelRef { id: l.id.clone() })
                            .collect(),
                    );
                    self.request.labels.clone_from(&r.mr.labels);
                    self.sync_summary();
                }
                return Ok(json!(labels));
            }
            Action::Picker { picker } if r.mr.active() => {
                use creation::Action as Pick;
                match picker {
                    Pick::Reviewers { .. }
                    | Pick::Projects { .. }
                    | Pick::ProjectWorkItems { .. }
                    | Pick::Labels { .. }
                    | Pick::SaveLabel { .. }
                    | Pick::WorkItem { .. }
                    | Pick::OpenProjex => return self.choices.handle_in(picker, None),
                    _ => return Err("Unknown picker".into()),
                }
            }
            Action::Change { change } if !matches!(r.mode, Mode::Commit(..)) => {
                if !change.confirm(&r.mr, &r.pair)? {
                    return Ok(json!({"cancelled":true}));
                }
                change.apply(api, &r.mr, &r.pair, &self.choices)?;
                // Acknowledge the write separately. Never repeat it if the subsequent read fails.
                self.revision += 1;
                host::refresh_view(NATIVE);
                return Ok(json!({"saved":true}));
            }
            Action::Comment {
                content,
                patch,
                publication,
            } if r.pair.right.related_merge_item_type == Side::MergeSource => {
                if r.pair.right.patch_set_biz_id != patch {
                    return Err(tr("Comment version changed", "评论对应的版本已变更").into());
                }
                api.post_comment(
                    &r.mr,
                    CommentAnchor {
                        patch: &r.pair.right.patch_set_biz_id,
                        file: None,
                        parent: None,
                    },
                    &content,
                    publication,
                )?;
                if publication == crate::api::Publication::Publish {
                    r.record_comment();
                }
            }
            _ => return Err("Action unavailable".into()),
        }
        self.revision += 1;
        host::refresh_view(NATIVE);
        let data = if snapshot {
            crate::detail::overview(api, &r.mr, &r.patches, &r.pair, &r.files)
        } else {
            Value::Null
        };
        if snapshot && !compare {
            let updated = r.mr.clone();
            self.sync_summary();
            self.request = updated;
        }
        Ok(json!({"revision":self.revision,"overview":data}))
    }
}

#[cfg(target_arch = "wasm32")]
fn with_editor<T>(key: &str, revision: u32, f: impl FnOnce(&mut Editor) -> Option<T>) -> Option<T> {
    let session = EDITORS.with(|tabs| tabs.borrow().get(key).cloned().flatten())?;
    let mut editor = session.borrow_mut();
    if editor.revision != revision {
        return None;
    }
    f(&mut editor)
}

#[cfg(target_arch = "wasm32")]
pub(super) fn with_review<T>(
    key: &str,
    revision: u32,
    f: impl FnOnce(&mut ReviewState, &Api) -> T,
) -> Option<T> {
    with_editor(key, revision, |editor| {
        Some(f(editor.review.as_mut()?, &editor.api))
    })
}

#[cfg(target_arch = "wasm32")]
pub(super) fn open_review(key: &str, revision: u32, row: &str) -> Option<ResultOf<bool>> {
    with_editor(key, revision, |editor| {
        Some(
            editor
                .review
                .as_mut()?
                .open_review(&editor.api, editor.diff_session, revision, row),
        )
    })
}

#[cfg(target_arch = "wasm32")]
pub(super) fn discussion_event(
    key: &str,
    revision: u32,
    event: super::native::DiscussionEvent,
) -> Option<ResultOf<()>> {
    with_editor(key, revision, |editor| {
        let r = editor.review.as_mut()?;
        let command = match event {
            super::native::DiscussionEvent::Select(key) if matches!(r.mode, Mode::Comments(_)) => {
                ReviewCommand::Select { key }
            }
            super::native::DiscussionEvent::Select(_) => return Some(Ok(())),
            super::native::DiscussionEvent::Button(id) => ReviewCommand::Button {
                id,
                key: r.selected_thread.clone(),
            },
        };
        let result = r.apply(&editor.api, command);
        Some(result.map(|wrote| {
            if wrote {
                editor.discussion_changed();
            }
        }))
    })
}

pub(crate) fn handle(event: TabEvent) -> Result<(), openidea_plugin::Error> {
    if let Some(tab) = event.tab_visibility() {
        if let Some(editor) = EDITORS.with(|tabs| tabs.borrow().get(&tab.key).cloned().flatten()) {
            editor.borrow().set_visible(tab.visible);
        }
    } else if let Some(key) = event.tab_closed()
        && let Some(editor) = EDITORS.with(|tabs| tabs.borrow_mut().remove(&key).flatten())
    {
        editor.borrow().set_visible(false);
        host::refresh_view(NATIVE);
    }
    if let Some(message) = event.tab_message() {
        let req: Request = serde_json::from_str(&message.text)
            .map_err(|e| openidea_plugin::Error::Failed(e.to_string()))?;
        let id = req.id;
        let editor = EDITORS.with(|tabs| {
            let mut tabs = tabs.borrow_mut();
            if matches!(req.action, Action::Load) {
                tabs.entry(message.key.clone()).or_default().clone()
            } else {
                tabs.get(&message.key).cloned().flatten()
            }
        });
        let result = editor
            .ok_or_else(|| {
                tr(
                    "Reopen this request from the list.",
                    "请从列表重新打开合并请求。",
                )
                .to_owned()
            })
            .and_then(|editor| editor.borrow_mut().run(req));
        let reply = match result {
            Ok(data) => json!({"id":id,"data":data}),
            Err(error) => json!({"id":id,"error":error}),
        };
        super::send_reply(TAB, &message.key, id, reply)?;
    }
    Ok(())
}
