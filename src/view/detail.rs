//! One session per keyed editor. Review commands are bound to its current revision.
mod diff;
mod loading;
pub(super) mod reading;
use super::{
    inbox::{InboxResult, InboxState},
    *,
};
pub(crate) use diff::diff_action;
pub(crate) use loading::end_task;
use loading::{Destination, DiscussionLoad};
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
    check_links: Vec<String>,
    anchors: HashMap<String, (usize, openidea_plugin::ReviewSide, u32)>,
    loading: Option<DiscussionLoad>,
    revision: u32,
    list: Weak<RefCell<InboxResult>>,
    visible: bool,
}
type Session = Rc<RefCell<Editor>>;
thread_local! {
    // None records a mounted tab that asked to load after a plugin reload.
    static EDITORS: RefCell<HashMap<String, Option<Session>>> = RefCell::new(HashMap::new());
    // OpenIDEA replaces review frames when the activation generation changes.
    // Hand off presentation only, never a command or an old comparison row.
    static REMOUNTS: RefCell<HashMap<String, Value>> = RefCell::new(HashMap::new());
}

impl Action {
    fn remount(&self) -> Option<Value> {
        Some(match self {
            Self::Files { .. } => json!({"page":"files"}),
            Self::Commits => json!({"page":"commits"}),
            Self::Checks => json!({"page":"checks"}),
            Self::Comments { unresolved } => {
                json!({"page":if *unresolved { "unresolved" } else { "comments" }})
            }
            Self::Comment { content, patch, .. } => {
                json!({"interrupted":true,"draft":content,"patch":patch})
            }
            Self::EditComment { .. } | Self::Change { .. } | Self::ResolveConflicts => {
                json!({"interrupted":true})
            }
            _ => return None,
        })
    }
}

fn valid_check_link(url: &str) -> bool {
    let Some(https) = url.strip_prefix("https://") else {
        return false;
    };
    let authority = https.split(['/', '?', '#']).next().unwrap_or_default();
    !authority.is_empty()
        && authority
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-:".contains(&b))
        && !url.contains(['\\', '\n', '\r'])
        && !url.chars().any(char::is_control)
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

fn tab_key(session: &str, repo: u64, number: u64) -> String {
    format!("{session}:{repo}:{number}")
}

pub(super) fn bind(session: &str, inbox: &InboxState) -> Vec<String> {
    EDITORS.with_borrow(|tabs| {
        let mut selected = Vec::new();
        for (key, tab) in tabs {
            if let Some(editor) = tab
                && key
                    .split_once(':')
                    .is_some_and(|(scope, _)| scope == session)
            {
                let mut editor = editor.borrow_mut();
                editor.list = Rc::downgrade(inbox);
                if editor.visible {
                    selected.push(mr_key(&editor.request));
                }
            }
        }
        selected
    })
}

pub(super) fn open(
    api: &Api,
    mr: Mr,
    inbox: &InboxState,
    session: &str,
    window: [u32; 4],
) -> ResultOf<()> {
    let key = tab_key(session, mr.target_project_id, mr.local_id);
    let title = tab_title(&mr);
    let diff_session = getrandom::u64().map_err(|e| e.to_string())?;
    let mut tab = WebTab::new(TAB, &key, &title);
    tab.params =
        Some(json!({"locale":host::locale(),"sample":api.demo(),"window":window}).to_string());
    host::open_web_tab(&tab).map_err(|e| e.to_string())?;
    let reconnect = EDITORS.with(|tabs| {
        let mut tabs = tabs.borrow_mut();
        let waiting = matches!(tabs.get(&key), Some(None));
        let editor = tabs
            .entry(key.clone())
            .or_default()
            .get_or_insert_with(|| Editor::new(api.clone(), mr, key.clone(), diff_session));
        let mut editor = editor.borrow_mut();
        editor.visible = true;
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
    window: Option<[u32; 4]>,
    #[serde(default)]
    visible: bool,
    revision: u32,
    #[serde(flatten)]
    action: Action,
}
#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "camelCase")]
enum Action {
    Load,
    FileTree,
    SaveReading {
        update: reading::Update,
    },
    JumpComment {
        key: String,
    },
    SourceExists,
    CopyReference {
        field: String,
        key: Option<String>,
    },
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
    CheckSource,
    OpenCheck {
        index: usize,
    },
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
    ContinueDiscussion {
        ticket: String,
    },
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

#[test]
fn failed_refresh_keeps_actions_for_the_visible_revision() {
    let (host, api) = crate::tests::wire();
    let mr = api.list(&ListQuery::default(), 1).unwrap().rows.remove(0);
    let session = Editor::new(api, mr, "test".into(), 1);
    let mut editor = session.borrow_mut();
    let load = |revision| Request {
        id: 1,
        window: None,
        visible: true,
        revision,
        action: Action::Load,
    };
    editor.run(load(0)).unwrap();
    let revision = editor.revision;
    editor
        .anchors
        .insert("comment".into(), (0, openidea_plugin::ReviewSide::Right, 1));
    editor.check_links.push("https://example.org/check".into());
    host.on_fetch(|_| Err(openidea_plugin::Error::Failed("offline".into())));
    assert!(editor.run(load(revision)).is_err());
    assert_eq!(editor.revision, revision);
    assert!(editor.anchors.contains_key("comment"));
    assert_eq!(editor.check_links, ["https://example.org/check"]);
}

impl Editor {
    fn new(mut api: Api, mr: Mr, key: String, diff_session: u64) -> Session {
        api.repo = mr.target_project_id;
        Rc::new(RefCell::new(Self {
            choices: creation::Session::new(api.clone()),
            api,
            request: mr,
            tab_title: String::new(),
            badge_count: None,
            tab_key: key,
            diff_session,
            review: None,
            commits: None,
            check_links: Vec::new(),
            anchors: HashMap::new(),
            loading: None,
            revision: 0,
            list: Weak::new(),
            visible: false,
        }))
    }

    fn set_visible(&mut self, visible: bool) {
        self.visible = visible;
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
        self.loading = None;
        let Some(r) = &self.review else {
            return;
        };
        let event = json!({"event":"discussionChanged","revision":self.revision,
                        "comments":r.mr.total_comment_count,"unresolved":r.mr.un_resolved_comment_count});
        self.sync_summary();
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
            self.loading = None;
            // Only the first load of a newly opened editor can reuse a snapshot.
            // Reloads and the read after a write always contact Codeup.
            let review = if self.review.is_none()
                && request.revision == self.revision
                && let Some(cached) = api.cached_review(&self.request)
            {
                match cached.patches {
                    Some(versions) => ReviewState::from_snapshot(cached.mr, versions)?,
                    None => ReviewState::load_versions(api, cached.mr)?,
                }
            } else {
                ReviewState::new(api, &self.request)?
            };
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
            // A failed refresh leaves the previous revision visible and actionable.
            self.anchors.clear();
            self.check_links.clear();
            self.review = Some(review);
            self.commits = None;
        } else if request.revision != self.revision {
            return Err(tr(
                "Comparison changed. Refresh the request.",
                "对比已变更，请刷新合并请求。",
            )
            .into());
        }
        match request.action {
            Action::ContinueDiscussion { ref ticket } => return self.read_discussion(ticket),
            Action::Activity => return self.start_discussion(Destination::Activity),
            Action::Comments { unresolved } => {
                return self.start_discussion(Destination::Threads {
                    unresolved,
                    step: None,
                });
            }
            Action::StepThread {
                unresolved,
                backward,
            } if !matches!(self.review.as_ref().map(|r| &r.mode),
                Some(Mode::Comments(d)) if d.unresolved == unresolved) =>
            {
                return self.start_discussion(Destination::Threads {
                    unresolved,
                    step: Some(backward),
                });
            }
            _ => {}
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
                command: ReviewCommand::Button { id, key },
            } if id == "open-line" && key.is_some() && key == r.selected_thread => {
                r.open_comment_line(api, self.diff_session, self.revision)?;
                return Ok(Value::Null);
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
            Action::CopyReference { field, key } => {
                let text = match field.as_str() {
                    "link" => r.mr.url()?,
                    "source" => &r.mr.source_branch,
                    "target" => &r.mr.target_branch,
                    "path" => {
                        let files = r.files.as_ref().ok_or_else(crate::actions::stale)?;
                        let index = files
                            .keys
                            .iter()
                            .position(|k| Some(k) == key.as_ref())
                            .ok_or_else(crate::actions::stale)?;
                        files.changes[index].name()
                    }
                    _ => return Err(crate::actions::stale()),
                };
                host::copy_to_clipboard(text).map_err(|e| e.to_string())?;
                return Ok(Value::Null);
            }
            Action::SaveReading { update } => {
                r.update_reading(api, update)?;
                return Ok(Value::Null);
            }
            Action::SourceExists if r.mr.state() == Some("MERGED") => {
                return api.source_exists(&r.mr).map(Value::Bool);
            }
            Action::JumpComment { key } if matches!(r.mode, Mode::Files) => {
                let anchor = self
                    .anchors
                    .get(&key)
                    .copied()
                    .ok_or_else(crate::actions::stale)?;
                r.open_thread_at(api, self.diff_session, self.revision, anchor)?;
                return Ok(Value::Null);
            }
            Action::CopySha { sha } if crate::api::is_full_sha(&sha) => {
                if crate::detail::merge_result_sha(&r.mr) != Some(sha.as_str()) {
                    find_commit(&sha)?;
                }
                host::copy_to_clipboard(&sha).map_err(|e| e.to_string())?;
                return Ok(Value::Null);
            }
            Action::CommitDetails { sha } => {
                let c = find_commit(&sha)?;
                return Ok(
                    json!({"message":crate::api::commit_body(Some(&c.title), c.message.as_deref())}),
                );
            }
            Action::StepThread { backward, .. } => {
                if let Mode::Comments(d) = &mut r.mode {
                    r.selected_thread = d.step(r.selected_thread.as_deref(), backward);
                }
            }
            Action::Compare { left, right } => {
                r.compare(api, &left, &right)?;
                self.anchors.clear();
                self.check_links.clear();
            }
            Action::FileTree => {
                r.load_tree(api)?;
                let mut data = crate::detail::file_summary(
                    &r.mr,
                    r.files.as_ref().ok_or_else(crate::actions::stale)?,
                );
                r.reading_tree(api, &mut data).unwrap_or_else(reading::warn);
                return Ok(data);
            }
            Action::Files { locate } => {
                if let Some(key) = locate {
                    r.files
                        .as_mut()
                        .and_then(|files| files.select_file(&key))
                        .ok_or("Unknown comparison")?;
                }
                r.save_selection(api).unwrap_or_else(reading::warn);
                // Stop paging background activity once the user starts reading files.
                self.loading = None;
                if !matches!(r.mode, Mode::Files) {
                    r.mode = Mode::Files;
                    self.revision += 1;
                }
                return Ok(json!({
                    "revision":self.revision,
                    "selected":r.files.as_ref().and_then(|f|f.selected.as_deref()),
                    "comparisonPrefix":diff_prefix(self.diff_session, self.revision),
                }));
            }
            Action::Commits => {
                let commits = match &self.commits {
                    Some(rows) => rows,
                    None => {
                        let latest = Pair::latest(&r.patches)?;
                        let pair = if crate::actions::same_pair(&latest, &r.pair) {
                            &r.pair
                        } else {
                            &latest
                        };
                        self.commits.insert(api.commits(&r.mr, pair)?)
                    }
                };
                return Ok(Value::Array(
                    commits.iter().map(crate::detail::commit_row).collect(),
                ));
            }
            Action::Commit { sha } => {
                r.commit(api, find_commit(&sha)?.clone())?;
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
                return Ok(json!({"saved":true}));
            }
            Action::CheckSource
                if r.mr.state() == Some("MERGED") && !matches!(r.mode, Mode::Commit(..)) =>
            {
                api.check_source_for_deletion(&r.mr, &r.pair)?;
                return Ok(Value::Null);
            }
            Action::Checks => {
                let mut report = crate::report::overview(api, &r.mr, &r.pair);
                self.check_links.clear();
                if let Some(tasks) = report["tasks"].as_array_mut() {
                    for task in tasks {
                        if let Some(link) = task["link"]
                            .take()
                            .as_str()
                            .filter(|url| valid_check_link(url))
                        {
                            task["link"] = json!(self.check_links.len());
                            self.check_links.push(link.to_owned());
                        }
                    }
                }
                return Ok(report);
            }
            Action::OpenCheck { index } => {
                let url = self
                    .check_links
                    .get(index)
                    .ok_or_else(crate::actions::stale)?;
                if host::confirm(
                    tr(
                        "Open external check in browser?",
                        "在浏览器打开外部检查链接？",
                    ),
                    url,
                )
                .map_err(|e| e.to_string())?
                {
                    host::open_url(url).map_err(|e| e.to_string())?;
                }
                return Ok(Value::Null);
            }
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
                if r.mr.can_edit_metadata() && self.choices.work_items.contains(&item_id) =>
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
                    let updated = r.mr.labels.clone();
                    self.sync_summary();
                    self.request.labels = updated;
                }
                return Ok(json!(labels));
            }
            Action::Picker { picker } if r.mr.can_edit_metadata() => {
                use creation::Action as Pick;
                match picker {
                    Pick::ReviewerPage { .. }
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
                if matches!(change, crate::actions::Change::Review { .. }) {
                    r.update_reading(api, reading::Update::Checkpoint)
                        .unwrap_or_else(reading::warn);
                }
                // Acknowledge the write separately. Never repeat it if the subsequent read fails.
                self.revision += 1;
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
        self.loading = None;
        self.revision += 1;
        let data = if snapshot {
            let mut data =
                crate::detail::overview(api, &r.mr, &r.patches, &r.pair, r.files.as_ref());
            match r.reading(api) {
                Ok(state) => data["reading"] = state,
                Err(e) => reading::warn(e),
            }
            if !data["tree"].is_null() {
                r.reading_tree(api, &mut data["tree"])
                    .unwrap_or_else(reading::warn);
            }
            data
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
    if editor.revision != revision || !editor.review.as_ref()?.native_ready() {
        return None;
    }
    f(&mut editor)
}

#[cfg(target_arch = "wasm32")]
pub(super) fn comparison_prefix(key: &str, revision: u32) -> Option<String> {
    with_editor(key, revision, |editor| {
        Some(diff_prefix(editor.diff_session, revision))
    })
}

fn diff_prefix(session: u64, revision: u32) -> String {
    format!("{session}:{revision}:")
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
pub(super) fn comment_preview(key: &str, revision: u32, row: &str) -> Option<ResultOf<()>> {
    with_review(key, revision, |review, api| {
        let preview = review.comment_preview(api, row, 1)?;
        if preview["left"].is_null() && preview["right"].is_null() {
            return Err(tr("No lines to comment on", "当前文件没有可评论的行").into());
        }
        let event = json!({"event":"composeLine","revision":revision,"key":row,"preview":preview});
        host::post_tab_message(TAB, key, &event.to_string()).map_err(|e| e.to_string())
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

fn restore(ctx: &openidea_plugin::Invocation, key: &str, req: &Request) -> ResultOf<Session> {
    let stale = || {
        tr(
            "Reopen this request from the list.",
            "请从列表重新打开合并请求。",
        )
        .to_owned()
    };
    let window = req.window.ok_or_else(stale)?;
    req.revision.checked_add(1).ok_or_else(stale)?;
    let pane = inbox::PaneId::new(ctx, window).map_err(|e| e.to_string())?;
    let number = key
        .rsplit_once(':')
        .and_then(|(_, n)| n.parse::<u64>().ok())
        .filter(|n| *n > 0)
        .ok_or_else(stale)?;
    let api = Api::for_project(ctx)?.ok_or_else(stale)?;
    if key != tab_key(&pane.session(&api), api.repo, number) {
        return Err(stale());
    }
    let mr = api
        .request_reference(&format!("!{number}"))?
        .ok_or_else(stale)?;
    let editor = Editor::new(
        api,
        mr,
        key.to_owned(),
        getrandom::u64().map_err(|e| e.to_string())?,
    );
    {
        let mut e = editor.borrow_mut();
        e.revision = req.revision;
        e.visible = req.visible;
        if let Some(state) = pane.state() {
            e.list = Rc::downgrade(&state);
            if e.visible {
                e.set_visible(true);
            }
        } else {
            // A tab can wake before the inbox. Let the owning WebView supply its filters.
            inbox::notify(json!({"event":"restore","window":window}));
        }
    }
    EDITORS.with_borrow_mut(|tabs| tabs.insert(key.to_owned(), Some(editor.clone())));
    Ok(editor)
}

pub(crate) fn handle(
    event: TabEvent,
    ctx: &openidea_plugin::Invocation,
) -> Result<(), openidea_plugin::Error> {
    if let Some(tab) = event.tab_visibility() {
        if let Some(editor) = EDITORS.with(|tabs| tabs.borrow().get(&tab.key).cloned().flatten()) {
            editor.borrow_mut().set_visible(tab.visible);
        } else if tab.visible {
            host::post_tab_message(TAB, &tab.key, r#"{"event":"restore"}"#)?;
        }
    } else if let Some(key) = event.tab_closed() {
        REMOUNTS.with_borrow_mut(|pending| pending.remove(&key));
        if let Some(editor) = EDITORS.with_borrow_mut(|tabs| tabs.remove(&key).flatten()) {
            editor.borrow_mut().set_visible(false);
        }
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
        let load = matches!(req.action, Action::Load);
        if !load && editor.as_ref().is_none_or(|e| e.borrow().review.is_none()) {
            if editor.is_none()
                && req.window.is_some()
                && let Some(state) = req.action.remount()
            {
                REMOUNTS.with_borrow_mut(|pending| {
                    pending.insert(message.key.clone(), state);
                });
            }
            // Rebuild through a separate read. Never run a stale mutation or row command.
            let message_text = tr(
                "Reopen this request from the list.",
                "请从列表重新打开合并请求。",
            );
            return super::send_reply(
                TAB,
                &message.key,
                id,
                json!({"id":id,"restore":req.window.is_some(),"error":message_text}),
            );
        }
        let mounting = load && req.revision == 0 && req.window.is_some();
        let result = editor
            .map_or_else(|| restore(ctx, &message.key, &req), Ok)
            .and_then(|editor| {
                let mut editor = editor.borrow_mut();
                let before = editor.revision;
                let result = editor.run(req);
                if editor.revision != before {
                    editor.loading = None;
                }
                result
            });
        let reply = match result {
            Ok(mut data) => {
                if mounting
                    && let Some(state) = REMOUNTS.with_borrow_mut(|p| p.remove(&message.key))
                {
                    data["remount"] = state;
                }
                json!({"id":id,"data":data})
            }
            Err(error) => json!({"id":id,"error":error}),
        };
        super::send_reply(TAB, &message.key, id, reply)?;
    }
    Ok(())
}
