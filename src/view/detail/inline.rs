//! Project only published, unresolved source threads onto exact local blobs.
use super::*;
use crate::{actions::stale, workspace};
use openidea_plugin::{
    ActionableDecoration, CardAction, EditorNotice, Error, Event, Invocation, Position, Range,
    ReviewSide,
};
use sha1::{Digest, Sha1};
use std::{
    cell::Cell,
    path::{Path, PathBuf},
};

// Keep room for other reviews in the host's 50 sets and 64 path filters.
const OPEN_LIMIT: usize = 8;

thread_local! {
    static ENABLED: Cell<bool> = const { Cell::new(false) };
    // Inactive tabs can restore an old CodeMirror state after the host has
    // cleared a decoration set. Reconcile it once that file is mounted again.
    static RETIRED: RefCell<std::collections::VecDeque<(PathBuf, String)>> = const { RefCell::new(std::collections::VecDeque::new()) };
    static WATCHED: RefCell<HashMap<u64, Vec<String>>> = RefCell::new(HashMap::new());
}

// Subscriptions replace the entire set. Keep other open reviews subscribed,
// and never interpret a Git filename as a user-supplied wildcard.
fn watch(session: u64, files: &[Displayed]) -> Result<(), Error> {
    WATCHED.with_borrow_mut(|paths| {
        let mut next = paths.clone();
        next.remove(&session);
        for file in files {
            let mut literal = String::new();
            for c in file.relative.chars() {
                match c {
                    '*' | '?' | '[' | ']' | '{' | '}' => literal.push_str(&format!("[{c}]")),
                    _ => literal.push(c),
                }
            }
            next.entry(session).or_default().push(literal);
        }
        if next == *paths {
            return Ok(());
        }
        let mut globs: Vec<_> = next.values().flatten().map(String::as_str).collect();
        globs.sort_unstable();
        globs.dedup();
        host::subscribe_paths("document-changed", &globs)?;
        *paths = next;
        Ok(())
    })
}

fn relative(project: &openidea_plugin::Project, path: &str) -> Option<String> {
    Some(relative_to(&project.root().ok()?, path)?.to_owned())
}

fn relative_to<'a>(root: &str, path: &'a str) -> Option<&'a str> {
    let p = Path::new(path);
    let rel = if p.is_absolute() {
        p.strip_prefix(root).ok()?
    } else {
        p
    };
    rel.to_str()
}
pub(crate) fn enable(value: bool) {
    ENABLED.set(value);
}

struct Marker {
    file: usize,
    line: u32,
    text: String,
}

struct Displayed {
    path: PathBuf,
    relative: String,
    file: usize,
}

#[derive(Default)]
pub(super) struct Markers {
    pending: HashMap<String, Marker>,
    displayed: Vec<Displayed>,
}

fn set(session: u64) -> String {
    format!("codeup-{session:x}")
}

fn lines(session: u64, file: usize) -> String {
    format!("codeup-{session:x}-{file:x}")
}

fn warn(e: Error) {
    host::log(openidea_plugin::LogLevel::Warn, &e.to_string());
}

impl Markers {
    pub(super) fn reset(&mut self, session: u64) {
        self.clear(session);
        self.pending.clear();
    }
    fn clear(&mut self, session: u64) {
        if self.displayed.is_empty() {
            return;
        }
        for display in self.displayed.drain(..) {
            Self::retire_lines(session, display);
        }
        if let Err(e) = host::clear_editor_notice(None, &set(session)) {
            warn(e);
        }
        if let Err(e) = watch(session, &[]) {
            warn(e);
        }
    }
    fn retire_lines(session: u64, display: Displayed) {
        let id = lines(session, display.file);
        if let Err(e) = host::clear_decorations(&id) {
            warn(e);
        }
        RETIRED.with_borrow_mut(|sets| {
            sets.retain(|(path, old)| *path != display.path || *old != id);
            sets.push_front((display.path, id));
            // The host supports at most 50 concurrent editor sets per plugin.
            sets.truncate(50);
        });
    }
    fn remove(&mut self, session: u64, index: usize) {
        let display = self.displayed.remove(index);
        if let Err(e) = host::clear_editor_notice(Some(&display.relative), &set(session)) {
            warn(e);
        }
        Self::retire_lines(session, display);
        if let Err(e) = watch(session, &self.displayed) {
            warn(e);
        }
    }
    pub(super) fn add(
        &mut self,
        key: &str,
        c: &Comment,
        file: usize,
        side: ReviewSide,
        line: u32,
        r: &ReviewState,
    ) -> bool {
        if !ENABLED.get()
            || side != ReviewSide::Right
            || c.resolved != Some(false)
            || c.is_deleted
            || c.state.as_deref() == Some("DRAFT")
            || r.pair.right.related_merge_item_type != Side::MergeSource
            || r.mr.source_project_id != r.mr.target_project_id
        {
            return false;
        }
        let text = format!("{} · {}", c.author.name, c.plain_text())
            .replace(char::is_control, " ")
            .chars()
            .take(240)
            .collect();
        self.pending
            .insert(key.to_owned(), Marker { file, line, text });
        true
    }
}

fn blob_matches(text: &str, expected: Option<&str>) -> bool {
    let Some(expected) = expected else {
        return false;
    };
    let hash = Sha1::new()
        .chain_update(format!("blob {}\0", text.len()))
        .chain_update(text)
        .finalize();
    format!("{hash:x}") == expected
}

fn mismatch() -> String {
    tr(
        "Open the unchanged source revision or use Go to line in Diff.",
        "请打开未修改的源版本，或使用「定位到差异行」。",
    )
    .into()
}

impl Editor {
    fn source_path(&self, project: &openidea_plugin::Project, file: usize) -> ResultOf<String> {
        let r = self.review.as_ref().ok_or_else(stale)?;
        let path = r
            .files
            .as_ref()
            .and_then(|f| f.changes.get(file))
            .and_then(|c| c.new_path.as_deref())
            .ok_or_else(stale)?;
        if path.contains('\\') || path.split('/').any(|p| matches!(p, "" | "." | "..")) {
            return Err(stale());
        }
        let info = match &self.api.checkout {
            Some(entry) => entry.info(project)?,
            None => project
                .vcs_repository_at(".")
                .map_err(|e| e.to_string())?
                .ok_or_else(mismatch)?,
        };
        let base = project.root().map_err(|e| e.to_string())?;
        Path::new(&info.root)
            .join(path)
            .strip_prefix(base)
            .ok()
            .and_then(Path::to_str)
            .map(str::to_owned)
            .ok_or_else(mismatch)
    }

    fn expected_blob(
        &self,
        project: &openidea_plugin::Project,
        path: &str,
        file: usize,
    ) -> ResultOf<&str> {
        let r = self.review.as_ref().ok_or_else(stale)?;
        let change = r
            .files
            .as_ref()
            .and_then(|f| f.changes.get(file))
            .ok_or_else(stale)?;
        let info = project
            .vcs_repository_at(path)
            .map_err(|e| e.to_string())?
            .ok_or_else(mismatch)?;
        let link = crate::api::RequestLink::parse(r.mr.url()?).ok_or_else(mismatch)?;
        if link.number != r.mr.local_id
            || info.relative_path != change.name()
            || workspace::remote(&info.remotes) != Some(link.repo)
            || info.commit.as_deref() != Some(&r.pair.right.commit_id)
            || self
                .api
                .checkout
                .as_ref()
                .is_some_and(|entry| entry.root != info.root)
        {
            return Err(mismatch());
        }
        change.new_object_id.as_deref().ok_or_else(mismatch)
    }

    fn verify(
        &self,
        project: &openidea_plugin::Project,
        path: &str,
        file: usize,
        opening: bool,
    ) -> ResultOf<String> {
        let expected = self.expected_blob(project, path, file)?;
        let text = if opening
            && !host::open_editors()
                .map_err(|e| e.to_string())?
                .iter()
                .any(|e| relative(project, &e.path).as_deref() == Some(path))
        {
            project.read_file(path).map_err(|e| e.to_string())?
        } else {
            project.document(path).map_err(|e| e.to_string())?.text
        };
        if !blob_matches(&text, Some(expected)) {
            return Err(mismatch());
        }
        Ok(text)
    }

    pub(super) fn open_source(&mut self, key: &str) -> ResultOf<()> {
        let mark = self.inline.pending.get(key).ok_or_else(stale)?;
        let project = host::invoking_project().ok_or_else(stale)?;
        let path = self.source_path(&project, mark.file)?;
        let text = self.verify(&project, &path, mark.file, true)?;
        let range = line_range(&text, mark.line).ok_or_else(stale)?;
        let file = mark.file;
        host::open_editor_as_text(&path, Some(range)).map_err(|e| e.to_string())?;
        // Focusing an already open file need not emit another focus event.
        self.display(&project, &[(file, &path, &text)])
    }

    fn marked_file(&self, path: &str) -> Option<usize> {
        let files = self.review.as_ref()?.files.as_ref()?;
        self.inline
            .pending
            .values()
            .map(|m| m.file)
            .filter(|&index| {
                files
                    .changes
                    .get(index)
                    .is_some_and(|c| Path::new(path).ends_with(c.name()))
            })
            .max_by_key(|&index| files.changes[index].name().len())
    }

    fn decorate(&mut self, project: &openidea_plugin::Project, path: &str) -> ResultOf<()> {
        let Some(file) = self.marked_file(path) else {
            return Ok(());
        };
        let Ok(text) = self.verify(project, path, file, false) else {
            if let Some(i) = self
                .inline
                .displayed
                .iter()
                .position(|d| d.relative == path)
            {
                self.inline.remove(self.diff_session, i);
            }
            return Ok(());
        };
        self.display(project, &[(file, path, &text)])
    }

    // Only warm already open tabs when discussions span multiple files. Dirty
    // buffers use the window-specific document API on focus or explicit open.
    pub(super) fn decorate_open(&mut self) {
        let Some(first) = self.inline.pending.values().next() else {
            return;
        };
        if self.inline.pending.values().all(|m| m.file == first.file) {
            return;
        }
        let Some(project) = host::invoking_project() else {
            return;
        };
        let result = host::open_editors().and_then(|editors| self.batch(&project, editors));
        if let Err(e) = result {
            warn(e);
        }
    }

    fn batch(
        &mut self,
        project: &openidea_plugin::Project,
        mut editors: Vec<openidea_plugin::OpenEditor>,
    ) -> Result<(), Error> {
        let Some(files) = self.review.as_ref().and_then(|r| r.files.as_ref()) else {
            return Ok(());
        };
        editors.retain(|e| !e.dirty);
        if editors.len() < 2 {
            return Ok(());
        }
        let root = project.root()?;
        let checkout = self
            .api
            .checkout
            .as_ref()
            .map_or(root.as_str(), |c| &c.root);
        let marked: HashMap<_, _> = self
            .inline
            .pending
            .values()
            .filter_map(|m| Some((files.changes.get(m.file)?.name(), m.file)))
            .collect();
        editors.sort_by_key(|e| !e.active);
        let mut candidates = Vec::new();
        for editor in &editors {
            let Some(path) = relative_to(&root, &editor.path) else {
                continue;
            };
            let absolute = Path::new(&root).join(path);
            let Some(&file) = absolute
                .strip_prefix(checkout)
                .ok()
                .and_then(|p| p.to_str())
                .and_then(|p| marked.get(p))
            else {
                continue;
            };
            if candidates.iter().any(|&(i, _, _)| i == file) {
                continue;
            }
            if let Ok(oid) = self.expected_blob(project, path, file) {
                candidates.push((file, path, oid.to_owned()));
                if candidates.len() == OPEN_LIMIT {
                    break;
                }
            }
        }
        if candidates.len() < 2 {
            return Ok(());
        }
        self.read_batch(project, &candidates)
    }

    fn read_batch(
        &mut self,
        project: &openidea_plugin::Project,
        candidates: &[(usize, &str, String)],
    ) -> Result<(), Error> {
        let paths: Vec<_> = candidates.iter().map(|&(_, path, _)| path).collect();
        let texts = match project.read_files(&paths) {
            // API 1.27 limits the combined result to 16 MiB. Process each
            // half independently so the first half's text is dropped.
            Err(Error::Invalid(_)) if paths.len() > 1 => {
                let (left, right) = candidates.split_at(paths.len() / 2);
                self.read_batch(project, left)?;
                return self.read_batch(project, right);
            }
            result => result?,
        };
        let verified: Vec<_> = candidates
            .iter()
            .zip(&texts)
            .filter_map(|((file, path, oid), text)| {
                let text = text.as_deref()?;
                blob_matches(text, Some(oid)).then_some((*file, *path, text))
            })
            .collect();
        self.display(project, &verified).map_err(Error::Failed)
    }

    fn display(
        &mut self,
        project: &openidea_plugin::Project,
        matches: &[(usize, &str, &str)],
    ) -> ResultOf<()> {
        if matches.is_empty() {
            return Ok(());
        }
        let root = project.root().map_err(|e| e.to_string())?;
        let session = self.diff_session;
        for &(file, path, _) in matches {
            if let Some(i) = self.inline.displayed.iter().position(|d| d.file == file) {
                self.inline.displayed.remove(i);
            } else if self.inline.displayed.len() == OPEN_LIMIT {
                self.inline.remove(session, 0);
            }
            self.inline.displayed.push(Displayed {
                path: Path::new(&root).join(path),
                relative: path.to_owned(),
                file,
            });
        }
        if let Err(e) = watch(session, &self.inline.displayed) {
            self.inline.clear(session);
            return Err(e.to_string());
        }
        let mut result = Ok(());
        for &(file, path, text) in matches {
            let painted = self.paint(path, file, text);
            if !matches!(painted, Ok(true))
                && let Some(i) = self.inline.displayed.iter().position(|d| d.file == file)
            {
                self.inline.remove(session, i);
            }
            result = result.and(painted.map(|_| ()));
        }
        result
    }

    fn paint(&self, path: &str, file: usize, text: &str) -> ResultOf<bool> {
        let r = self.review.as_ref().ok_or_else(stale)?;
        let mut items = vec![];
        for (key, mark) in &self.inline.pending {
            if file != mark.file {
                continue;
            }
            let Some(range) = line_range(text, mark.line) else {
                continue;
            };
            items.push(ActionableDecoration {
                range,
                style: "warning".into(),
                hover: None,
                colors: None,
                after: Some(format!(
                    "  !{} · {}",
                    r.mr.local_id,
                    tr("Unresolved", "待解决")
                )),
                markdown_hover: Some(format!("    {}", mark.text)),
                actions: vec![CardAction {
                    icon: None,
                    label: tr("Go to line in Diff", "定位到差异行").into(),
                    tooltip: None,
                    command: "open-thread".into(),
                    argument: Some(
                        json!([self.diff_session.to_string(), self.revision, key]).to_string(),
                    ),
                }],
            });
        }
        // Only count threads that survived file, blob and range validation.
        if let Some(first) = items
            .iter()
            .min_by_key(|item| (item.range.start.line, &item.actions[0].argument))
        {
            let id = lines(self.diff_session, file);
            host::set_actionable_decorations(path, &id, &items).map_err(|e| e.to_string())?;
            // A new comparison may reuse a file slot before the tab is focused.
            RETIRED.with_borrow_mut(|sets| sets.retain(|(_, old)| old != &id));
            let count = items.len();
            let number = r.mr.local_id;
            let text = if host::locale().starts_with("zh") {
                format!("!{number} · 本文件有 {count} 个待解决讨论")
            } else {
                let noun = if count == 1 {
                    "discussion"
                } else {
                    "discussions"
                };
                format!("!{number} · {count} unresolved {noun} in this file")
            };
            let notice = EditorNotice {
                level: "info".into(),
                text,
                icon: None,
                actions: vec![CardAction {
                    label: tr("Go to first discussion", "跳转到首条讨论").into(),
                    ..first.actions[0].clone()
                }],
            };
            // The host caps notices separately. Keep usable line markers at the limit.
            if let Err(error) = host::set_editor_notice(path, &set(self.diff_session), &notice) {
                warn(error);
            }
            return Ok(true);
        }
        Ok(false)
    }
}

fn line_range(text: &str, line: u32) -> Option<Range> {
    let length = u32::try_from(text.lines().nth(line as usize)?.encode_utf16().count()).ok()?;
    Some(Range::new(
        Position::new(line, 0),
        Position::new(line, length),
    ))
}

// A background review has no WebView. Reuse the normal editor's mappings,
// blob checks and Diff action routing without marking the request as read.
pub(in crate::view) fn retire(window: [u32; 4]) {
    EDITORS.with_borrow_mut(|tabs| {
        tabs.retain(|_, slot| {
            let Some(slot) = slot else { return true };
            let mut editor = slot.borrow_mut();
            if editor.background && editor.window == window {
                let session = editor.diff_session;
                editor.inline.reset(session);
                return false;
            }
            true
        })
    });
}

pub(in crate::view) async fn prepare(
    pane: &inbox::PaneId,
    api: &Api,
    mr: &Mr,
    sha: &str,
    io: &crate::reads::Read,
    focused: Option<&str>,
    validate: impl Fn() -> ResultOf<()>,
) -> ResultOf<()> {
    if !ENABLED.get() {
        return Ok(());
    }
    let state = pane.state().ok_or_else(stale)?;
    let key = tab_key(&pane.session(api), api.repo, mr.local_id);
    let mounted = || {
        EDITORS.with_borrow(|tabs| {
            tabs.contains_key(&key)
                || tabs.values().flatten().any(|t| {
                    let e = t.borrow();
                    e.list.ptr_eq(&Rc::downgrade(&state)) && e.request.identity() == mr.identity()
                })
        })
    };
    if mounted() {
        return Ok(());
    }
    let mut review = ReviewState::read(api, io, mr, true).await?;
    if review.pair.right.commit_id != sha
        || !review.mr.active()
        || review.mr.source_branch != mr.source_branch
        || review.mr.un_resolved_comment_count == Some(0)
    {
        return Ok(());
    }
    let comments = api.unresolved_lines(io, &review.mr).await?;
    if !comments.iter().any(|c| c.path.is_some()) {
        return Ok(());
    }
    let changes = api.read_tree(io, &review.mr, &review.pair).await?;
    review.install_tree(api, review.pair.clone(), changes, false)?;
    validate()?;
    if mounted() {
        return Ok(());
    }
    let session = Editor::new(
        api.clone(),
        mr.clone(),
        key.clone(),
        pane.window,
        getrandom::u64().map_err(|e| e.to_string())?,
    );
    {
        let mut e = session.borrow_mut();
        e.list = Rc::downgrade(&state);
        e.background = true;
        e.review = Some(review);
        e.show_discussion(
            loading::Destination::Threads {
                unresolved: true,
                step: None,
            },
            comments,
        )?;
        if e.inline.pending.is_empty() {
            return Ok(());
        }
        e.decorate_open();
        if let (Some(project), Some(path)) = (host::invoking_project(), focused)
            && let Some(path) = relative(&project, path)
            && !e.inline.displayed.iter().any(|d| d.relative == path)
        {
            e.decorate(&project, &path)?;
        }
    }
    EDITORS.with_borrow_mut(|tabs| tabs.insert(key, Some(session)));
    Ok(())
}

pub(crate) fn events(events: &[Event], ctx: &Invocation) {
    if !ENABLED.get() {
        return;
    }
    for event in events {
        if !matches!(
            event,
            Event::EditorFocused(_)
                | Event::DocumentChanged(_)
                | Event::VcsChanged(_)
                | Event::ProjectClosed(_)
        ) {
            continue;
        }
        if let Event::EditorFocused(Some(path)) = event {
            let path = Path::new(path);
            RETIRED.with_borrow_mut(|sets| {
                sets.retain(|(file, id)| {
                    if file != path {
                        return true;
                    }
                    if let Err(e) = host::clear_decorations(id) {
                        warn(e);
                    }
                    false
                });
            });
        }
        EDITORS.with_borrow(|tabs| {
            for editor in tabs.values().flatten() {
                let mut editor = editor.borrow_mut();
                if editor.inline.pending.is_empty() {
                    continue;
                }
                let session = editor.diff_session;
                if let Event::DocumentChanged(change) = event {
                    if let Some(i) = editor.inline.displayed.iter().position(|display| {
                        let path = &display.path;
                        change.project.as_ref().map_or_else(
                            || path.ends_with(&change.path),
                            |root| *path == Path::new(root).join(&change.path),
                        )
                    }) {
                        editor.inline.remove(session, i);
                    }
                    continue;
                }
                match event {
                    Event::VcsChanged(root) | Event::ProjectClosed(root) => {
                        if editor
                            .inline
                            .displayed
                            .iter()
                            .any(|p| p.path.starts_with(root))
                        {
                            editor.inline.clear(session);
                        }
                        continue;
                    }
                    Event::EditorFocused(Some(_)) if bound(&editor, ctx) => {}
                    _ => continue,
                }
                if let Event::EditorFocused(Some(path)) = event
                    && let Some(project) = ctx.project()
                    && let Some(path) = relative(&project, path)
                    && let Err(error) = editor.decorate(&project, &path)
                {
                    host::log(openidea_plugin::LogLevel::Warn, &error);
                }
            }
        });
    }
}

pub(super) fn bound(editor: &Editor, ctx: &Invocation) -> bool {
    // Restored tabs retain their original window nonce. Validate the tab's
    // project identity and the live inbox it was attached to independently.
    inbox::PaneId::new(ctx, editor.window).is_ok_and(|pane| {
        editor.tab_key
            == tab_key(
                &pane.session(&editor.api),
                editor.api.repo,
                editor.request.local_id,
            )
    }) && editor
        .list
        .upgrade()
        .is_some_and(|list| matches!(&*list.borrow(), Ok(Some(i)) if i.api.same_scope(&editor.api)))
}

fn at_cursor(ctx: &Invocation) -> Result<(String, u32, String), Error> {
    let project = ctx.project().ok_or(Error::Stale)?;
    let source = ctx.editor().ok_or(Error::Stale)?;
    let path = Path::new(&project.root()?).join(source.path());
    let line = source.selections()?.first().ok_or(Error::Stale)?.start.line;
    let mut found = None;
    EDITORS.with_borrow(|tabs| {
        for tab in tabs.values().flatten() {
            let e = tab.borrow();
            let Some(display) = e.inline.displayed.iter().find(|d| d.path == path) else {
                continue;
            };
            if !bound(&e, ctx) {
                continue;
            }
            let Some((key, _)) = e
                .inline
                .pending
                .iter()
                .find(|(_, mark)| mark.line == line && mark.file == display.file)
            else {
                continue;
            };
            if found.is_some() {
                return Err(Error::Failed(
                    tr(
                        "Select the discussion in its merge request.",
                        "多个合并请求在此行有讨论，请在对应的合并请求中选择。",
                    )
                    .into(),
                ));
            }
            found = Some((e.diff_session.to_string(), e.revision, key.clone()));
        }
        found.ok_or_else(|| {
            Error::Failed(
                tr(
                    "No unresolved Codeup marker on this line.",
                    "当前行没有待解决的 Codeup 标记。",
                )
                .into(),
            )
        })
    })
}

pub(crate) fn jump(ctx: &Invocation, arg: Option<&str>) -> Result<(), Error> {
    let (id, revision, key) = match arg {
        Some(arg) => serde_json::from_str(arg).map_err(|_| Error::Stale)?,
        None => at_cursor(ctx)?,
    };
    let editor = EDITORS
        .with_borrow(|tabs| {
            tabs.values()
                .flatten()
                .find(|e| e.borrow().diff_session.to_string() == id)
                .cloned()
        })
        .ok_or(Error::Stale)?;
    let editor = &mut *editor.borrow_mut();
    let mark = editor.inline.pending.get(&key).ok_or(Error::Stale)?;
    let project = ctx.project().ok_or(Error::Stale)?;
    let path = relative(&project, &ctx.editor().ok_or(Error::Stale)?.path()).ok_or(Error::Stale)?;
    let absolute = Path::new(&project.root()?).join(&path);
    if !bound(editor, ctx)
        || editor.revision != revision
        || !editor
            .inline
            .displayed
            .iter()
            .any(|d| d.file == mark.file && d.path == absolute)
    {
        return Err(Error::Stale);
    }
    editor
        .verify(&project, &path, mark.file, false)
        .map_err(Error::Failed)?;
    let anchor = (mark.file, ReviewSide::Right, mark.line);
    editor
        .review
        .as_mut()
        .ok_or(Error::Stale)?
        .open_thread_at(&editor.api, editor.diff_session, revision, anchor)
        .map_err(Error::Failed)
}

#[cfg(test)]
pub(crate) fn tab_bound(key: &str, ctx: &Invocation) -> bool {
    EDITORS.with_borrow(|tabs| bound(&tabs[key].as_ref().unwrap().borrow(), ctx))
}

#[cfg(test)]
mod tests {
    use super::*;
    use openidea_plugin::{OpenEditor, mock::MockHost};

    const PRICE: &str = "src/cart/price.ts";
    const TEST: &str = "tests/price.test.ts";
    const TEXT: &str = "a\n😀b\n";
    const OID: &str = "85d955b85e6842240467d22b75aa0e2d35baebfe";

    fn fixture() -> (MockHost, Session, ReviewState, Comment, usize) {
        let (host, api) = crate::tests::wire();
        let host = host.with_capabilities(&[
            "net:openapi-rdc.aliyuncs.com",
            "storage",
            "secrets",
            "vcs.read",
            "project.read",
            "editor.read",
            "events",
        ]);
        host.set_declared_commands(&["open-thread"]);
        host.set_project_root(Some("/demo"));
        let mr = api.list(&ListQuery::default(), 1).unwrap().rows.remove(0);
        let mut r = ReviewState::new(&api, &mr).unwrap();
        r.mr.detail_url = format!(
            "https://codeup.aliyun.com/sample/cart/change/{}",
            mr.local_id
        );
        r.load_tree(&api).unwrap();
        let files = r.files.as_mut().unwrap();
        let index = files
            .changes
            .iter()
            .position(|c| c.name() == PRICE)
            .unwrap();
        files.changes[index].new_object_id = Some(OID.into());
        host.add_file(PRICE, TEXT);
        host.open_editor(PRICE, "text", TEXT, &[]);
        host.set_vcs_repositories(vec![openidea_plugin::RepositoryInfo {
            root: "/demo".into(),
            commit: Some(r.pair.right.commit_id.clone()),
            remotes: vec![(
                "origin".into(),
                "git@codeup.aliyun.com:sample/cart.git".into(),
            )],
            ..Default::default()
        }]);
        let c = api
            .comments(&mr, true)
            .unwrap()
            .into_iter()
            .find(|c| c.path.as_deref() == Some(PRICE))
            .unwrap();
        let editor = Editor::new(api, mr, "test-inline".into(), [0; 4], 9);
        enable(true);
        (host, editor, r, c, index)
    }

    fn tab(path: &str) -> OpenEditor {
        OpenEditor {
            path: path.into(),
            language: "text".into(),
            dirty: false,
            active: false,
        }
    }

    fn pair() -> (MockHost, Session) {
        let (host, editor, mut r, c, first) = fixture();
        let changes = &mut r.files.as_mut().unwrap().changes;
        let second = changes.iter().position(|c| c.name() == TEST).unwrap();
        changes[second].new_object_id = Some(OID.into());
        host.add_file(TEST, TEXT);
        {
            let mut e = editor.borrow_mut();
            for (name, file) in [(PRICE, first), (TEST, second)] {
                assert!(e.inline.add(name, &c, file, ReviewSide::Right, 1, &r));
            }
            e.review = Some(r);
        }
        (host, editor)
    }

    #[test]
    fn open_files_keep_separate_actions_and_invalidate_independently() {
        let (host, editor) = pair();
        let project = host.invocation().project().unwrap();
        editor
            .borrow_mut()
            .batch(
                &project,
                vec![tab(PRICE), tab(TEST), tab(&format!("/demo/{PRICE}"))],
            )
            .unwrap();
        assert_eq!(host.path_subscriptions()["document-changed"], [PRICE, TEST]);
        assert_eq!(host.actionable_decorations().len(), 2);
        let notices = host.editor_notices();
        assert_eq!(notices.len(), 2);
        for path in [PRICE, TEST] {
            assert_eq!(
                notices[&(set(9), format!("/demo/{path}"))].actions[0].argument,
                Some(json!(["9", editor.borrow().revision, path]).to_string())
            );
        }
        EDITORS.with_borrow_mut(|tabs| tabs.insert("test-inline".into(), Some(editor.clone())));
        events(
            &[Event::DocumentChanged(openidea_plugin::DocumentChanged {
                project: Some("/demo".into()),
                path: PRICE.into(),
                ..Default::default()
            })],
            &host.invocation(),
        );
        assert_eq!(host.path_subscriptions()["document-changed"], [TEST]);
        assert_eq!(host.actionable_decorations().len(), 1);
        assert_eq!(host.editor_notices().len(), 1);
        assert!(
            host.editor_notices()
                .contains_key(&(set(9), format!("/demo/{TEST}")))
        );
        events(&[Event::VcsChanged("/demo".into())], &host.invocation());
        assert!(host.actionable_decorations().is_empty());
        assert!(host.editor_notices().is_empty());
        EDITORS.with_borrow_mut(|tabs| tabs.remove("test-inline"));
        enable(false);
    }

    #[test]
    fn batch_skips_dirty_outside_and_unrelated_tabs_and_rejects_changed_buffers() {
        let (host, editor) = pair();
        let project = host.invocation().project().unwrap();
        let e = &mut *editor.borrow_mut();
        e.batch(
            &project,
            vec![
                tab(PRICE),
                tab("README.md"),
                tab(&format!("/other/{TEST}")),
                OpenEditor {
                    dirty: true,
                    ..tab(TEST)
                },
            ],
        )
        .unwrap();
        assert!(host.editor_notices().is_empty());
        // An edit can land after open_editors reports the tab as clean.
        host.type_in_editor("unsaved");
        e.batch(&project, vec![tab(PRICE), tab(TEST)]).unwrap();
        assert_eq!(host.path_subscriptions()["document-changed"], [TEST]);
        assert_eq!(host.editor_notices().len(), 1);
        e.inline.reset(9);
        enable(false);
    }

    #[test]
    fn oversized_batch_keeps_valid_sibling() {
        let (host, editor) = pair();
        let project = host.invocation().project().unwrap();
        host.add_file(TEST, &"x".repeat(16 << 20));
        assert!(matches!(
            project.read_files(&[TEST, PRICE]),
            Err(Error::Invalid(_))
        ));
        let mut e = editor.borrow_mut();
        e.batch(&project, vec![tab(TEST), tab(PRICE)]).unwrap();
        assert_eq!(host.path_subscriptions()["document-changed"], [PRICE]);
        assert_eq!(host.editor_notices().len(), 1);
        e.inline.reset(9);
        enable(false);
    }

    #[test]
    fn exact_blob_and_utf16_coordinates_guard_editor_actions() {
        assert!(blob_matches(TEXT, Some(OID)));
        assert!(!blob_matches("a\nb\n", Some(OID)));
        assert!(!blob_matches(TEXT, None));
        assert_eq!(line_range(TEXT, 1).unwrap().end.character, 3);
        assert!(line_range(TEXT, 2).is_none());
        let (host, editor, r, mut c, index) = fixture();
        let path = PRICE;
        let mut e = editor.borrow_mut();
        assert!(!e.inline.add("left", &c, index, ReviewSide::Left, 1, &r));
        assert!(e.inline.add("right", &c, index, ReviewSide::Right, 1, &r));
        assert!(e.inline.add("outside", &c, index, ReviewSide::Right, 5, &r));
        assert!(
            e.inline
                .add("other", &c, index + 1, ReviewSide::Right, 0, &r)
        );
        c.state = Some("DRAFT".into());
        assert!(!e.inline.add("draft", &c, index, ReviewSide::Right, 0, &r));
        c.state = Some("OPENED".into());
        c.resolved = Some(true);
        assert!(!e.inline.add("closed", &c, index, ReviewSide::Right, 1, &r));
        e.review = Some(r);
        let project = host.invocation().project().unwrap();
        e.verify(&project, path, index, false).unwrap();
        e.decorate(&project, path).unwrap();
        let items = host.actionable_decorations();
        let mark = &items.values().next().unwrap()[0];
        assert_eq!(mark.range.start.line, 1);
        assert_eq!(mark.actions[0].command, "open-thread");
        let notices = host.editor_notices();
        assert_eq!(notices.len(), 1);
        let notice = notices.values().next().unwrap();
        assert!(notice.text.contains("1 unresolved discussion in this file"));
        assert_eq!(notice.actions[0].command, "open-thread");
        assert_eq!(notice.actions[0].argument, mark.actions[0].argument);
        drop(e);
        EDITORS.with_borrow_mut(|tabs| tabs.insert("test-inline".into(), Some(editor.clone())));
        let changed = |root: &str| {
            events(
                &[Event::DocumentChanged(openidea_plugin::DocumentChanged {
                    project: Some(root.into()),
                    path: path.into(),
                    ..Default::default()
                })],
                &host.invocation(),
            );
        };
        changed("/other");
        assert_eq!(host.editor_notices(), notices);
        changed("/demo");
        assert!(host.editor_notices().is_empty());
        assert!(host.actionable_decorations().is_empty());
        EDITORS.with_borrow_mut(|tabs| tabs.remove("test-inline"));
        let e = &mut *editor.borrow_mut();
        c.resolved = Some(false);
        assert!(e.inline.add(
            "first",
            &c,
            index,
            ReviewSide::Right,
            0,
            e.review.as_ref().unwrap()
        ));
        e.decorate(&project, path).unwrap();
        let notices = host.editor_notices();
        let notice = notices.values().next().unwrap();
        assert!(
            notice
                .text
                .contains("2 unresolved discussions in this file")
        );
        assert_eq!(
            notice.actions[0].argument,
            Some(json!(["9", e.revision, "first"]).to_string())
        );
        e.inline.clear(9);
        host.set_locale("zh-CN");
        e.decorate(&project, path).unwrap();
        let notices = host.editor_notices();
        let notice = notices.values().next().unwrap();
        assert!(notice.text.contains("本文件有 2 个待解决讨论"));
        assert_eq!(notice.actions[0].label, "跳转到首条讨论");
        e.inline.clear(9);
        host.set_declared_commands(&[]);
        e.decorate(&project, path).unwrap();
        assert!(host.editor_notices().is_empty());
        assert_eq!(
            host.actionable_decorations().values().next().unwrap().len(),
            2
        );
        host.type_in_editor("local edit");
        assert!(e.verify(&project, path, index, false).is_err());
        e.inline.reset(9);
        assert!(host.actionable_decorations().is_empty());
        assert!(host.editor_notices().is_empty());
        // Simulate a hidden editor restoring its pre-resolution snapshot.
        host::set_actionable_decorations(path, &lines(9, index), std::slice::from_ref(mark))
            .unwrap();
        events(
            &[Event::EditorFocused(Some(
                "/other/src/cart/price.ts".into(),
            ))],
            &host.invocation(),
        );
        assert!(!host.actionable_decorations().is_empty());
        events(
            &[Event::EditorFocused(Some(format!("/demo/{path}")))],
            &host.invocation(),
        );
        assert!(host.actionable_decorations().is_empty());
        enable(false);
    }
}
