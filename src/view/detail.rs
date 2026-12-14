//! One session per keyed editor. Native mounts may outlive a comparison or the tab.
use super::{
    inbox::{InboxResult, InboxState},
    *,
};
use openidea_plugin::views::{ViewEvent as TabEvent, WebTab};
use serde_json::{Value, json};
use std::{collections::HashMap, rc::Weak};

pub(crate) const TAB: &str = "mr-detail";
struct Editor {
    api: Api,
    request: Mr,
    choices: creation::Session,
    review: Option<ReviewState>,
    commits: Option<Vec<Commit>>,
    revision: u32,
    lists: HashMap<&'static str, Weak<RefCell<InboxResult>>>,
}
type Session = Rc<RefCell<Editor>>;
thread_local! {
    static EDITORS: RefCell<HashMap<String, Session>> = RefCell::new(HashMap::new());
}

pub(super) fn open(api: &Api, mr: &Mr, view: &'static str, inbox: &InboxState) -> ResultOf<()> {
    let key = api.request_key(mr);
    let title = format!(
        "!{} · {}",
        mr.local_id,
        mr.title
            .replace(char::is_control, " ")
            .chars()
            .take(52)
            .collect::<String>()
    );
    let mut tab = WebTab::new(TAB, &key, &title);
    tab.params = Some(json!({"sample":api.demo(),"locale":host::locale()}).to_string());
    host::open_web_tab(&tab).map_err(|e| e.to_string())?;
    EDITORS.with(|tabs| {
        let mut tabs = tabs.borrow_mut();
        let editor = tabs.entry(key).or_insert_with(|| {
            let mut scoped = api.clone();
            scoped.repo = mr.target_project_id;
            Rc::new(RefCell::new(Editor {
                choices: creation::Session::new(scoped.clone()),
                api: scoped,
                request: mr.clone(),
                review: None,
                commits: None,
                revision: 0,
                lists: HashMap::new(),
            }))
        });
        editor.borrow_mut().lists.insert(view, Rc::downgrade(inbox));
    });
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
    fn sync_lists(&self) {
        let Some(review) = &self.review else { return };
        for (view, list) in &self.lists {
            if let Some(state) = list.upgrade()
                && let Ok(Some(inbox)) = &mut *state.borrow_mut()
            {
                inbox.sync_detail(&self.api, &review.mr);
                host::refresh_view(view);
            }
        }
    }

    fn run(&mut self, request: Request) -> ResultOf<Value> {
        let api = &self.api;
        if matches!(request.action, Action::Web) && !api.demo() {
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
            self.request = review.mr.clone();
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
            Action::Markdown { text } => {
                return crate::markdown::render(&text).map(|html| json!({"html":html}));
            }
            Action::CopySha { sha } if !api.demo() && crate::api::is_full_sha(&sha) => {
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
                // The host locates only on mount. Explicit file clicks need a fresh mount.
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
            Action::Drafts if !api.demo() => {
                let drafts = api.drafts(&r.mr)?;
                return Ok(Value::Array(
                    drafts
                        .iter()
                        .map(|c| crate::detail::comment_row(c, &api.uid))
                        .collect(),
                ));
            }
            Action::EditComment { key, draft, edit } if !api.demo() => {
                api.edit_comment(&r.mr, &key, draft, &edit)?;
                self.revision += 1;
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
            Action::Archive { file } if !api.demo() => {
                host::open_url(&file.url(&r.mr, &r.pair)?).map_err(|e| e.to_string())?;
                return Ok(Value::Null);
            }
            Action::Description => return Ok(json!(r.mr.description)),
            Action::KnownWorkItems if !api.demo() => return Ok(json!(api.known_items(&r.mr)?)),
            Action::LinkedItem { item_id } if !api.demo() => {
                let Some((row, relation)) = api.linked_item(&r.mr, &item_id)? else {
                    return Ok(Value::Null);
                };
                self.choices.work_items.insert(item_id);
                return Ok(json!({"row":row,"relation":relation}));
            }
            Action::WorkItemRelation { item_id }
                if !api.demo() && r.mr.active() && self.choices.work_items.contains(&item_id) =>
            {
                let relation = api.relation(&r.mr, &item_id)?;
                if relation.is_some() {
                    api.remember_items(&r.mr, std::slice::from_ref(&item_id), None);
                }
                return Ok(json!({"relation":relation}));
            }
            Action::AttachedLabels if !api.demo() => {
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
                    self.sync_lists();
                }
                return Ok(json!(labels));
            }
            Action::Picker { picker } if !api.demo() && r.mr.active() => {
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
            Action::Change { change } if !api.demo() && !matches!(r.mode, Mode::Commit(..)) => {
                if !change.confirm(&r.mr, &r.pair)? {
                    return Ok(json!({"cancelled":true}));
                }
                change.apply(api, &r.mr, &r.pair, &self.choices)?;
                // Acknowledge the write separately. Never repeat it if the subsequent read fails.
                self.revision += 1;
                return Ok(json!({"saved":true}));
            }
            Action::Comment {
                content,
                patch,
                publication,
            } if !api.demo() && r.pair.right.related_merge_item_type == Side::MergeSource => {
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
        let data = if snapshot {
            crate::detail::overview(api, &r.mr, &r.patches, &r.pair, &r.files)
        } else {
            Value::Null
        };
        if snapshot && !compare {
            self.sync_lists();
        }
        Ok(json!({"revision":self.revision,"overview":data}))
    }
}

pub(crate) fn handle(event: TabEvent) -> Result<(), openidea_plugin::Error> {
    if let Some(key) = event.tab_closed() {
        EDITORS.with(|tabs| tabs.borrow_mut().remove(&key));
    }
    if let Some(message) = event.tab_message() {
        let req: Request = serde_json::from_str(&message.text)
            .map_err(|e| openidea_plugin::Error::Failed(e.to_string()))?;
        let id = req.id;
        let editor = EDITORS.with(|tabs| tabs.borrow().get(&message.key).cloned());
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
        host::post_tab_message(TAB, &message.key, &reply.to_string())?;
    }
    Ok(())
}

pub(super) struct Mount {
    editor: Weak<RefCell<Editor>>,
    revision: u32,
}
pub(super) fn mount(key: &str, revision: u32) -> Result<Mount, Error> {
    let editor = EDITORS
        .with(|tabs| tabs.borrow().get(key).cloned())
        .ok_or(Error::Stale)?;
    if editor.borrow().revision != revision || revision == 0 {
        return Err(Error::Stale);
    }
    Ok(Mount {
        editor: Rc::downgrade(&editor),
        revision,
    })
}

impl Mount {
    fn with_review<T>(
        &self,
        f: impl FnOnce(&mut ReviewState, &Api) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let editor = self.editor.upgrade().ok_or(Error::Stale)?;
        let mut editor = editor.borrow_mut();
        if self.revision != editor.revision {
            return Err(Error::Stale);
        }
        let Editor { review, api, .. } = &mut *editor;
        f(review.as_mut().ok_or(Error::Stale)?, api)
    }

    pub(super) fn render(&self) -> Result<Review, Error> {
        self.with_review(|r, api| {
            let mut review = Review {
                rows: vec![],
                toolbar: vec![],
                status: None,
                grouping: Grouping::Directory,
            };
            r.render(
                &mut review,
                if api.demo() {
                    tr("Sample", "示例")
                } else {
                    "Codeup"
                },
                api,
            );
            Ok(review)
        })
    }
    pub(super) fn diff(&self, key: &str) -> Result<ResultOf<(FileDiff, String)>, Error> {
        self.with_review(|r, api| {
            if r.index(key).is_none() {
                return Err(Error::Stale);
            }
            Ok(r.diff(api, key))
        })
    }
    pub(super) fn handle(&self, event: Event) -> Result<(), Error> {
        let mut wrote = false;
        self.with_review(|r, api| match event {
            Event::Tree(ViewEvent::Select(k)) => {
                if matches!(r.mode, Mode::Comments(_)) {
                    r.selected_thread = Some(k);
                    host::refresh_view(TAB);
                }
                Ok(())
            }
            Event::Tree(ViewEvent::Activate(k)) => {
                let (diff, name) = r.diff(api, &k).map_err(Error::Failed)?;
                open_diff(
                    &Target {
                        row_key: k.clone(),
                        comparison_key: k,
                    },
                    &diff,
                    Some(&name),
                )
            }
            Event::Tree(ViewEvent::Message(text)) => {
                let comment = serde_json::from_str(&text)
                    .map_err(|_| Error::Failed("Invalid line comment target".into()))?;
                wrote = r.line_comment(api, comment).map_err(Error::Failed)?;
                Ok(())
            }
            Event::Tree(ViewEvent::Button(id))
                if !api.demo() && matches!(id.as_str(), "reply" | "resolve" | "reopen") =>
            {
                wrote = r.discuss(api, &id).map_err(Error::Failed)?;
                Ok(())
            }
            Event::Tree(ViewEvent::Button(id)) if id == "transcript" => {
                r.open_transcript(api).map_err(Error::Failed)
            }
            Event::Tree(ViewEvent::Button(_)) => Err(Error::Stale),
            event => r.navigate(event).map_err(Error::Failed),
        })?;
        if wrote && let Some(editor) = self.editor.upgrade() {
            let editor = editor.borrow();
            editor.sync_lists();
            let review = editor.review.as_ref().ok_or(Error::Stale)?;
            let key = editor.api.request_key(&editor.request);
            let event = json!({
                "event": "discussionChanged", "revision": self.revision,
                "comments": review.mr.total_comment_count, "unresolved": review.mr.un_resolved_comment_count
            });
            if host::post_tab_message(TAB, &key, &event.to_string()).is_err() {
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
        Ok(())
    }
}
