//! One session per keyed editor. Review commands are bound to its current revision.
mod checks;
mod diff;
pub(crate) mod inline;
mod loading;
pub(super) mod reading;
use super::{
    inbox::{InboxResult, InboxState},
    *,
};
use crate::reads::{Lane, Owner};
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
    window: [u32; 4],
    diff_session: u64,
    choices: creation::Session,
    review: Option<ReviewState>,
    commits: Option<Vec<Commit>>,
    check_links: Vec<String>,
    inline: inline::Markers,
    anchors: HashMap<String, (usize, openidea_plugin::ReviewSide, u32)>,
    revision: u32,
    list: Weak<RefCell<InboxResult>>,
    visible: bool,
    background: bool,
    destination: Option<super::inbox::Destination>,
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
            Self::EditComment { .. }
            | Self::Change { .. }
            | Self::ResolveConflicts
            | Self::ReviewWorktree => {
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

fn tab_title(api: &Api, mr: &Mr) -> String {
    let title = request_title(mr);
    match &api.checkout {
        Some(entry) => format!("{} · {title}", entry.directory()),
        None => title,
    }
}

fn request_title(mr: &Mr) -> String {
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

fn reconnect(key: &str) -> Result<(), openidea_plugin::Error> {
    host::post_tab_message(TAB, key, r#"{"event":"reconnected"}"#)
}

// Tabs restored before sign-in have no session. Let them repeat the normal
// project, account and repository checks without replaying any user action.
pub(super) fn reconnect_waiting() {
    EDITORS.with_borrow(|tabs| {
        for (key, tab) in tabs {
            if tab.is_none()
                && let Err(error) = reconnect(key)
            {
                host::log(openidea_plugin::LogLevel::Warn, &error.to_string());
            }
        }
    });
}

#[test]
fn login_wakes_only_still_mounted_waiting_tabs() {
    let h = openidea_plugin::mock::MockHost::install();
    for key in ["waiting", "closed"] {
        handle(
            TabEvent::from_tab_message(
                key,
                r#"{"id":1,"revision":0,"action":"load","window":[1,2,3,4]}"#,
            ),
            &h.invocation(),
        )
        .unwrap();
    }
    handle(TabEvent::from_tab_closed("closed"), &h.invocation()).unwrap();
    let start = h.tab_messages().len();
    reconnect_waiting();
    let messages = h.tab_messages();
    assert_eq!(messages.len(), start + 1);
    assert_eq!(messages[start].1, "waiting");
    assert_eq!(messages[start].2, r#"{"event":"reconnected"}"#);
    assert!(h.requests().is_empty());
}

// Only notify tabs attached to this exact inbox, including restored tabs
// whose original window nonce may differ from the current mount.
pub(super) fn revisit(state: &InboxState) {
    let inbox = Rc::downgrade(state);
    notify_editors(r#"{"event":"revisit"}"#, |editor| {
        editor.visible && editor.list.ptr_eq(&inbox)
    });
}

pub(super) fn window_focused(ctx: &openidea_plugin::Invocation) {
    notify_editors(r#"{"event":"revisit"}"#, |editor| {
        editor.visible && inline::bound(editor, ctx)
    });
}

// Private drafts need not change the server's MR summary. Notify the exact
// review even when hidden so it can refresh as soon as editing permits.
#[cfg(not(feature = "preview"))]
pub(crate) fn mr_changed(api: &Api, number: u64) {
    notify_editors(r#"{"event":"mrChanged"}"#, |editor| {
        editor.request.local_id == number && editor.api.same_scope(api)
    });
}

fn notify_editors(event: &str, matches: impl Fn(&Editor) -> bool) {
    EDITORS.with_borrow(|tabs| {
        for (key, session) in tabs {
            if let Some(session) = session
                && matches(&session.borrow())
                && let Err(error) = host::post_tab_message(TAB, key, event)
            {
                host::log(openidea_plugin::LogLevel::Warn, &error.to_string());
            }
        }
    });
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
    placement: openidea_plugin::views::TabPlacement,
    destination: Option<super::inbox::Destination>,
) -> ResultOf<()> {
    // Reuse a restored tab's persisted host key only after the window and
    // authenticated repository have been bound to this particular inbox.
    let (key, window) = EDITORS
        .with_borrow(|tabs| {
            tabs.iter().find_map(|(key, tab)| {
                let editor = tab.as_ref()?.borrow();
                (editor.list.ptr_eq(&Rc::downgrade(inbox))
                    && editor.api.same_scope(api)
                    && editor.request.identity() == mr.identity())
                .then(|| (key.clone(), editor.window))
            })
        })
        .unwrap_or_else(|| (tab_key(session, mr.target_project_id, mr.local_id), window));
    let title = tab_title(api, &mr);
    let diff_session = getrandom::u64().map_err(|e| e.to_string())?;
    let mut tab = WebTab::new(TAB, &key, &title);
    tab.placement = placement;
    tab.params =
        Some(json!({"locale":host::locale(),"sample":api.demo(),"window":window,"checkout":api.checkout_id()}).to_string());
    host::open_web_tab(&tab).map_err(|e| e.to_string())?;
    let waiting = EDITORS.with(|tabs| {
        let mut tabs = tabs.borrow_mut();
        let waiting = matches!(tabs.get(&key), Some(None));
        let editor = tabs
            .entry(key.clone())
            .or_default()
            .get_or_insert_with(|| Editor::new(api.clone(), mr, key.clone(), window, diff_session));
        let mut editor = editor.borrow_mut();
        editor.attach_tab();
        editor.visible = true;
        // Focusing an existing tab doesn't trigger another overview load.
        editor.record_read();
        editor.tab_title = title;
        // Opening an existing keyed tab replaces its badge even when the page stays mounted.
        editor.badge_count = None;
        editor.sync_badge();
        editor.list = Rc::downgrade(inbox);
        if let Some(page) = destination {
            if editor.review.is_none() {
                editor.destination = Some(page);
            } else if let Err(e) = host::post_tab_message(TAB, &key, &{
                let mut message = json!(page);
                message["event"] = json!("navigate");
                message.to_string()
            }) {
                host::log(openidea_plugin::LogLevel::Warn, &e.to_string());
            }
        }
        waiting
    });
    if waiting && let Err(error) = reconnect(&key) {
        EDITORS.with(|tabs| tabs.borrow_mut().insert(key, None));
        return Err(error.to_string());
    }
    Ok(())
}

#[derive(Deserialize)]
struct Request {
    id: u32,
    window: Option<[u32; 4]>,
    checkout: Option<String>,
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
    Probe,
    FileTree,
    SaveReading {
        update: reading::Update,
    },
    EditorComment {
        key: String,
    },
    JumpLine {
        key: String,
        side: openidea_plugin::ReviewSide,
        line: u32,
    },
    JumpComment {
        key: String,
    },
    SourceExists,
    LocalCompare,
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
    Drafts,
    EditComment {
        key: String,
        draft: bool,
        edit: crate::api::CommentEdit,
    },
    Web,
    ResolveConflicts,
    WorktreeStatus,
    ReviewWorktree,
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

#[cfg(all(test, not(feature = "preview")))]
#[test]
fn write_refresh_targets_the_same_mr_and_account_even_when_hidden() {
    let (host, api) = crate::tests::wire();
    let mr = api.list(&ListQuery::default(), 1).unwrap().rows.remove(0);
    let mut other = api.clone();
    other.uid.push_str("-another");
    for (key, account) in [("correct", api.clone()), ("other", other)] {
        let session = Editor::new(account, mr.clone(), key.into(), [0; 4], 1);
        session.borrow_mut().visible = false;
        EDITORS.with_borrow_mut(|tabs| tabs.insert(key.into(), Some(session)));
    }
    mr_changed(&api, mr.local_id + 1);
    assert!(host.tab_messages().is_empty());
    mr_changed(&api, mr.local_id);
    let events = host.tab_messages();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].1, "correct");
    assert_eq!(events[0].2, r#"{"event":"mrChanged"}"#);
}

#[test]
fn opening_a_background_review_does_not_reborrow_the_inbox() {
    let (_host, api) = crate::tests::wire();
    let mr = api.list(&ListQuery::default(), 1).unwrap().rows.remove(0);
    let state: InboxState = Rc::new(RefCell::new(Ok(None)));
    let key = tab_key("test", mr.target_project_id, mr.local_id);
    let session = Editor::new(api.clone(), mr.clone(), key.clone(), [0; 4], 1);
    session.borrow_mut().background = true;
    session.borrow_mut().list = Rc::downgrade(&state);
    EDITORS.with_borrow_mut(|tabs| tabs.insert(key, Some(session.clone())));
    let _inbox = state.borrow_mut();
    open(
        &api,
        mr,
        &state,
        "test",
        [0; 4],
        openidea_plugin::views::TabPlacement::Active,
        None,
    )
    .unwrap();
    let editor = session.borrow();
    assert!(editor.visible && !editor.background);
}

#[test]
fn a_restored_tab_takes_ownership_of_its_background_review() {
    let (host, api) = crate::tests::wire();
    let mr = api.list(&ListQuery::default(), 1).unwrap().rows.remove(0);
    let session = Editor::new(api, mr, "restored".into(), [1, 2, 3, 4], 1);
    session.borrow_mut().background = true;
    EDITORS.with_borrow_mut(|tabs| tabs.insert("restored".into(), Some(session.clone())));
    handle(
        TabEvent::from_tab_message(
            "restored",
            r#"{"id":1,"revision":0,"action":"load","window":[1,2,3,4],"visible":true}"#,
        ),
        &host.invocation(),
    )
    .unwrap();
    inline::retire([1, 2, 3, 4]);
    assert!(EDITORS.with_borrow(|tabs| tabs.contains_key("restored")));
    let editor = session.borrow();
    assert!(editor.visible && !editor.background);
}

#[test]
fn failed_refresh_keeps_actions_for_the_visible_revision() {
    let (host, api) = crate::tests::wire();
    let mr = api.list(&ListQuery::default(), 1).unwrap().rows.remove(0);
    let session = Editor::new(api, mr, "test".into(), [0; 4], 1);
    let load = |revision| Request {
        id: 1,
        window: None,
        checkout: None,
        visible: true,
        revision,
        action: Action::Load,
    };
    let run = |rev| {
        crate::reads::immediate(loading::execute(
            &session,
            load(rev),
            &crate::reads::Read::Inline,
        ))
    };
    run(0).unwrap();
    let mut editor = session.borrow_mut();
    let revision = editor.revision;
    editor
        .anchors
        .insert("comment".into(), (0, openidea_plugin::ReviewSide::Right, 1));
    editor.check_links.push("https://example.org/check".into());
    host.on_fetch(|_| Err(openidea_plugin::Error::Failed("offline".into())));
    drop(editor);
    assert!(run(revision).is_err());
    let editor = session.borrow();
    assert_eq!(editor.revision, revision);
    assert!(editor.anchors.contains_key("comment"));
    assert_eq!(editor.check_links, ["https://example.org/check"]);
}

impl Editor {
    fn new(mut api: Api, mr: Mr, key: String, window: [u32; 4], diff_session: u64) -> Session {
        api.repo = mr.target_project_id;
        Rc::new(RefCell::new(Self {
            choices: creation::Session::new(api.clone()),
            api,
            request: mr,
            tab_title: String::new(),
            badge_count: None,
            tab_key: key,
            window,
            diff_session,
            review: None,
            commits: None,
            check_links: Vec::new(),
            inline: Default::default(),
            anchors: HashMap::new(),
            revision: 0,
            list: Weak::new(),
            visible: false,
            background: false,
            destination: None,
        }))
    }

    // Both opening from the inbox and restoring an existing host tab can
    // encounter a session created only for editor decorations.
    fn attach_tab(&mut self) -> bool {
        if !self.background {
            return false;
        }
        self.inline.reset(self.diff_session);
        self.review = None;
        self.revision = 0;
        self.background = false;
        true
    }

    fn record_read(&self) -> bool {
        self.visible
            && self
                .review
                .as_ref()
                .is_some_and(|r| inbox::activity::seen(&self.api, &r.mr))
    }

    fn set_visible(&mut self, visible: bool) {
        let was_visible = self.visible;
        self.visible = visible;
        if let Some(state) = self.list.upgrade()
            && let Ok(Some(inbox)) = &mut *state.borrow_mut()
        {
            inbox.tab_visibility(&self.api, &self.request, visible);
        }
        if !was_visible
            && self.record_read()
            && let Some(state) = self.list.upgrade()
        {
            inbox::publish(&state);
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
        if !self.background {
            self.sync_badge();
            self.record_read();
        }
        let Some(review) = &self.review else { return };
        if let Some(state) = self.list.upgrade() {
            if let Ok(Some(inbox)) = &mut *state.borrow_mut() {
                inbox.sync_detail(&self.api, &self.request, &review.mr);
            }
            inbox::publish(&state);
        }
    }

    fn discussion_changed(&mut self) {
        self.inline.reset(self.diff_session);
        if self.background {
            self.sync_summary();
            return;
        }
        Owner::Tab(TAB, self.tab_key.clone()).cancel(&[Lane::Discussion]);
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

    fn run(&mut self, request: Request, loaded: Option<ReviewState>) -> ResultOf<Value> {
        let api = &self.api;
        if matches!(request.action, Action::Web) {
            host::open_url(self.request.url()?).map_err(|e| e.to_string())?;
            return Ok(Value::Null);
        }
        if matches!(request.action, Action::Load) {
            let review = loaded.ok_or_else(crate::actions::stale)?;
            let title = tab_title(&self.api, &review.mr);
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
            self.inline.reset(self.diff_session);
            self.anchors.clear();
            self.check_links.clear();
            self.review = Some(review);
            self.commits = None;
            Owner::Tab(TAB, self.tab_key.clone()).invalidate_metadata();
        } else if request.revision != self.revision {
            return Err(tr(
                "Comparison changed. Refresh the request.",
                "对比已变更，请刷新合并请求。",
            )
            .into());
        }
        if let Action::EditorComment { key } = &request.action {
            self.open_source(key)?;
            return Ok(Value::Null);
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
            Action::LocalCompare if !matches!(r.mode, Mode::Commit(..)) => {
                inbox::commands::compare(&self.api, &r.mr, &r.pair)?;
                return Ok(Value::Null);
            }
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
                host::copy_to_clipboard(text)
                    .inspect_err(crate::permission_hint)
                    .map_err(|e| e.to_string())?;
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
                host::copy_to_clipboard(&sha)
                    .inspect_err(crate::permission_hint)
                    .map_err(|e| e.to_string())?;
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
            Action::Compare { .. } => {
                self.inline.reset(self.diff_session);
                self.anchors.clear();
                self.check_links.clear();
            }
            Action::FileTree => {
                let mut data = crate::detail::file_summary(
                    r.files.as_ref().ok_or_else(crate::actions::stale)?,
                );
                r.reading_tree(api, &mut data).unwrap_or_else(reading::warn);
                return Ok(data);
            }
            Action::JumpLine { key, side, line } => {
                if !matches!(r.mode, Mode::Files) {
                    return Err(crate::actions::stale());
                }
                let index = r.index(&key).ok_or_else(crate::actions::stale)?;
                let line = line.checked_sub(1).ok_or_else(crate::actions::stale)?;
                r.comparison_at(api, index)?;
                r.line_anchor(index, side, line)?;
                r.open_thread_at(api, self.diff_session, self.revision, (index, side, line))?;
                return Ok(Value::Null);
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
                Owner::Tab(TAB, self.tab_key.clone()).cancel(&[Lane::Discussion]);
                let leaving_commit = matches!(r.mode, Mode::Commit(..));
                if !matches!(r.mode, Mode::Files) {
                    r.mode = Mode::Files;
                    self.revision += 1;
                }
                let response = json!({
                    "revision":self.revision,
                    "selected":r.files.as_ref().and_then(|f|f.selected.as_deref()),
                    "comparisonPrefix":diff_prefix(self.diff_session, self.revision),
                });
                if leaving_commit {
                    self.decorate_open();
                }
                return Ok(response);
            }
            // A commit preview indexes its own file list, not the MR tree.
            Action::Commit { .. } => self.inline.clear(self.diff_session),
            Action::EditComment { key, draft, edit } => {
                api.edit_comment(&r.mr, &key, draft, &edit)?;
                self.inline.reset(self.diff_session);
                self.revision += 1;
                return Ok(json!({"saved":true}));
            }
            Action::CheckSource
                if r.mr.state() == Some("MERGED") && !matches!(r.mode, Mode::Commit(..)) =>
            {
                api.check_source_for_deletion(&r.mr, &r.pair)?;
                return Ok(Value::Null);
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
            Action::WorktreeStatus if !matches!(r.mode, Mode::Commit(..)) => {
                return Ok(json!(crate::git::worktree::exists(
                    api,
                    &r.mr,
                    &r.pair.right
                )?));
            }
            Action::ReviewWorktree if !matches!(r.mode, Mode::Commit(..)) => {
                crate::git::worktree::open(api, &r.mr, &r.pair.right)?;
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
            Action::Picker { picker } if r.mr.can_edit_metadata() => {
                use creation::Action as Pick;
                match picker {
                    Pick::Projects { .. }
                    | Pick::ProjectWorkItems { .. }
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
                Owner::Tab(TAB, self.tab_key.clone()).invalidate_metadata();
                if matches!(change, crate::actions::Change::Review { .. }) {
                    r.update_reading(api, reading::Update::Checkpoint)
                        .unwrap_or_else(reading::warn);
                }
                // Acknowledge the write separately. Never repeat it if the subsequent read fails.
                self.inline.reset(self.diff_session);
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
        Owner::Tab(TAB, self.tab_key.clone()).cancel(&[Lane::Discussion]);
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

async fn restore(
    io: &crate::reads::Read,
    pane: inbox::PaneId,
    project: Option<crate::api::Project>,
    key: &str,
    req: &Request,
) -> ResultOf<Session> {
    let stale = || {
        tr(
            "Reopen this request from the list.",
            "请从列表重新打开合并请求。",
        )
        .to_owned()
    };
    let window = req.window.ok_or_else(stale)?;
    req.revision.checked_add(1).ok_or_else(stale)?;

    let number = key
        .rsplit_once(':')
        .and_then(|(_, n)| n.parse::<u64>().ok())
        .filter(|n| *n > 0)
        .ok_or_else(stale)?;
    let api = Api::resolve(io, project).await?.ok_or_else(stale)?;
    if key != tab_key(&pane.session(&api), api.repo, number) {
        return Err(stale());
    }
    let (mr, _) = api
        .read_reference(io, &format!("!{number}"))
        .await?
        .ok_or_else(stale)?;
    if !EDITORS.with_borrow(|tabs| matches!(tabs.get(key), Some(None))) {
        return Err(stale());
    }
    let editor = Editor::new(
        api,
        mr,
        key.to_owned(),
        window,
        getrandom::u64().map_err(|e| e.to_string())?,
    );
    {
        let mut e = editor.borrow_mut();
        e.revision = req.revision;
        e.visible = req.visible;
        if let Some(state) = pane.state_for(&e.api) {
            e.list = Rc::downgrade(&state);
            if e.visible {
                e.set_visible(true);
            }
        } else {
            // A tab can wake before the inbox. Let the owning WebView supply its filters.
            let mut event = json!({"event":"restore","window":window});
            if let Some(id) = e.api.checkout_id() {
                event["checkout"] = json!(id);
            }
            inbox::notify(event);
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
        Owner::Tab(TAB, key.clone()).cancel(&[]);
        REMOUNTS.with_borrow_mut(|pending| pending.remove(&key));
        if let Some(editor) = EDITORS.with_borrow_mut(|tabs| tabs.remove(&key).flatten()) {
            let mut editor = editor.borrow_mut();
            let session = editor.diff_session;
            editor.inline.reset(session);
            editor.set_visible(false);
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
        if load && let Some(editor) = &editor {
            let mut editor = editor.borrow_mut();
            if editor.attach_tab() {
                editor.set_visible(req.visible);
            }
        }
        if !load
            && editor.as_ref().is_none_or(|e| {
                let e = e.borrow();
                e.background || e.review.is_none()
            })
        {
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
        let owner = Owner::Tab(TAB, message.key.clone());
        let invalidate = |editor: &Session, before: u32| {
            let e = editor.borrow();
            if e.revision != before {
                Owner::Tab(TAB, e.tab_key.clone()).cancel(&[
                    Lane::Detail,
                    Lane::Probe,
                    Lane::Tree,
                    Lane::Checks,
                    Lane::Discussion,
                    Lane::Members,
                    Lane::Labels,
                    Lane::CommitPreview,
                ]);
            }
        };
        if let Some(lane) = loading::lane(&req.action) {
            if load {
                owner.cancel(&[
                    Lane::Probe,
                    Lane::Tree,
                    Lane::Discussion,
                    Lane::Drafts,
                    Lane::CommitPreview,
                ]);
            }
            let mounting = load && req.revision == 0 && req.window.is_some();
            let context = if editor.is_none() {
                req.window
                    .ok_or_else(|| {
                        tr(
                            "Reopen this request from the list.",
                            "请从列表重新打开合并请求。",
                        )
                        .to_owned()
                    })
                    .and_then(|window| {
                        let pane = inbox::PaneId::new(ctx, window).map_err(|e| e.to_string())?;
                        let mut workspace = crate::workspace::Workspace::discover(ctx)?;
                        if let Some(id) = &req.checkout {
                            workspace.select(id)?;
                        }
                        Ok(Some((pane, workspace.project(ctx)?)))
                    })
            } else {
                Ok(None)
            };
            // A late MR-wide read can span a navigation. Only actions that
            // advance the revision themselves may cancel newer page requests.
            let can_navigate =
                matches!(lane, Lane::Detail | Lane::Discussion | Lane::CommitPreview);
            let window = editor.as_ref().map(|e| e.borrow().window).or(req.window);
            owner.start_in(window, lane, id, |io| async move {
                let editor = match context? {
                    Some((pane, project)) => {
                        restore(&io, pane, project, &message.key, &req).await?
                    }
                    None => editor.ok_or_else(crate::actions::stale)?,
                };
                let before = editor.borrow().revision;
                let result = loading::execute(&editor, req, &io).await;
                if can_navigate {
                    invalidate(&editor, before);
                }
                let mut data = result?;
                if load && let Some(page) = editor.borrow_mut().destination.take() {
                    data["destination"] = json!(page.page);
                    if let Some(target) = page.target {
                        data["target"] = json!(target);
                    }
                }
                if mounting
                    && let Some(state) = REMOUNTS.with_borrow_mut(|p| p.remove(&message.key))
                {
                    data["remount"] = state;
                }
                Ok(data)
            });
            return Ok(());
        }
        let editor = editor.ok_or(openidea_plugin::Error::Stale)?;
        let before = editor.borrow().revision;
        let result = editor.borrow_mut().run(req, None);
        invalidate(&editor, before);
        let reply = match result {
            Ok(data) => json!({"id":id,"data":data}),
            Err(error) => json!({"id":id,"error":error}),
        };
        super::send_reply(TAB, &message.key, id, reply)?;
    }
    Ok(())
}
