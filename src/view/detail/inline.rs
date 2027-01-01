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
fn watch<'a>(session: u64, files: impl Iterator<Item = &'a Displayed>) -> Result<(), Error> {
    WATCHED.with_borrow_mut(|paths| {
        let mut next = paths.clone();
        next.remove(&session);
        let mut filters: Vec<_> = files.flat_map(|f| f.filters.iter().cloned()).collect();
        filters.sort_unstable();
        filters.dedup();
        if !filters.is_empty() {
            next.insert(session, filters);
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

fn literal(path: &str) -> String {
    let mut glob = String::new();
    for c in path.chars() {
        match c {
            '*' | '?' | '[' | ']' | '{' | '}' => glob.push_str(&format!("[{c}]")),
            _ => glob.push(c),
        }
    }
    glob
}

#[derive(Clone)]
struct Displayed {
    token: u64,
    filters: Vec<String>,
    oid: String,
    path: PathBuf,
    relative: String,
    file: usize,
}

#[derive(Default)]
pub(super) struct Markers {
    pending: HashMap<String, Marker>,
    displayed: Vec<Displayed>,
    next_token: u64,
}

fn set(session: u64) -> String {
    format!("codeup-{session:x}")
}

fn lines(session: u64, token: u64) -> String {
    format!("codeup-{session:x}-{token:x}")
}

fn warn(e: Error) {
    host::log(openidea_plugin::LogLevel::Warn, &e.to_string());
}

impl Markers {
    pub(super) fn reset(&mut self, session: u64) {
        self.clear(session);
        self.pending.clear();
    }
    pub(super) fn clear(&mut self, session: u64) {
        if self.displayed.is_empty() {
            return;
        }
        for display in self.displayed.drain(..) {
            Self::retire_lines(session, display);
        }
        if let Err(e) = host::clear_editor_notice(None, &set(session)) {
            warn(e);
        }
        if let Err(e) = watch(session, std::iter::empty()) {
            warn(e);
        }
    }
    fn retire_lines(session: u64, display: Displayed) {
        let id = lines(session, display.token);
        if let Err(e) = host::clear_decorations(&id) {
            warn(e);
        }
        RETIRED.with_borrow_mut(|sets| {
            sets.push_front((display.path, id));
            // The host supports at most 50 concurrent editor sets per plugin.
            sets.truncate(50);
        });
    }
    fn remove(&mut self, session: u64, index: usize) {
        let display = self.displayed.remove(index);
        if let Some(path) = display.path.to_str()
            && let Err(e) = host::clear_editor_notice(Some(path), &set(session))
        {
            warn(e);
        }
        Self::retire_lines(session, display);
    }
    fn sync(&self, session: u64) {
        if let Err(e) = watch(session, self.displayed.iter()) {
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
        if matches!(r.mode, Mode::Commit(..)) {
            return Err(stale());
        }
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

    fn verify(&self, project: &openidea_plugin::Project, path: &str, file: usize) -> ResultOf<()> {
        let expected = self.expected_blob(project, path, file)?;
        Self::read_source(project, path, expected, false).map(drop)
    }

    fn read_source(
        project: &openidea_plugin::Project,
        path: &str,
        expected: &str,
        opening: bool,
    ) -> ResultOf<String> {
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

    // A tab's lifetime is independent of the WebView revision. Reusing a
    // file index in another comparison must never revive an old action.
    fn candidate(
        &mut self,
        project: &openidea_plugin::Project,
        root: &str,
        path: &str,
        file: usize,
    ) -> ResultOf<Displayed> {
        let oid = self.expected_blob(project, path, file)?.to_owned();
        self.inline.next_token += 1;
        Ok(Displayed {
            path: Path::new(root).join(path),
            relative: path.to_owned(),
            filters: vec![literal(path)],
            file,
            oid,
            token: self.inline.next_token,
        })
    }

    // The host filters edits at enqueue time. Reserve the paths before
    // reading, then keep only successfully published files on every exit.
    fn with_watches(
        &mut self,
        mut sources: Vec<Displayed>,
        read: impl FnOnce(&mut Self, &[Displayed]) -> Result<(), Error>,
    ) -> Result<(), Error> {
        if sources.is_empty() {
            return Ok(());
        }
        let session = self.diff_session;
        for project in host::projects()? {
            let root = project.root()?;
            for source in &mut sources {
                if let Ok(relative) = source.path.strip_prefix(&root)
                    && let Some(path) = relative.to_str()
                    && path != source.relative
                {
                    source.filters.push(literal(path));
                }
            }
        }
        let reserve =
            |batch: &[Displayed]| watch(session, self.inline.displayed.iter().chain(batch));
        let mut result = Ok(());
        if let Err(error) = reserve(&sources) {
            if sources.len() == 1 {
                return Err(error);
            }
            // Invalid paths and the plugin-wide filter limit are local to
            // the rejected additions. Preserve earlier tabs and other MRs.
            let mut accepted = Vec::new();
            for source in sources {
                accepted.push(source);
                if let Err(e) = reserve(&accepted) {
                    accepted.pop();
                    result = Err(e);
                }
            }
            sources = accepted;
        }
        if !sources.is_empty() {
            result = read(self, &sources).and(result);
        }
        self.inline.sync(session);
        result
    }

    pub(super) fn open_source(&mut self, key: &str) -> ResultOf<()> {
        let mark = self.inline.pending.get(key).ok_or_else(stale)?;
        let (file, line) = (mark.file, mark.line);
        let project = host::invoking_project().ok_or_else(stale)?;
        let path = self.source_path(&project, file)?;
        let root = project.root().map_err(|e| e.to_string())?;
        self.single(&project, &root, &path, file, Some(line))
    }

    fn marked_files(&self) -> HashMap<&str, usize> {
        let Some(files) = self.review.as_ref().and_then(|r| r.files.as_ref()) else {
            return HashMap::new();
        };
        self.inline
            .pending
            .values()
            .filter_map(|m| Some((files.changes.get(m.file)?.name(), m.file)))
            .collect()
    }

    fn file_at(&self, root: &str, path: &str, marked: &HashMap<&str, usize>) -> Option<usize> {
        let checkout = self.api.checkout.as_ref().map_or(root, |c| &c.root);
        let absolute = Path::new(root).join(path);
        marked
            .get(absolute.strip_prefix(checkout).ok()?.to_str()?)
            .copied()
    }

    fn decorate(&mut self, project: &openidea_plugin::Project, path: &str) -> ResultOf<()> {
        let root = project.root().map_err(|e| e.to_string())?;
        let Some(file) = self.file_at(&root, path, &self.marked_files()) else {
            return Ok(());
        };
        self.single(project, &root, path, file, None)
    }

    fn single(
        &mut self,
        project: &openidea_plugin::Project,
        root: &str,
        path: &str,
        file: usize,
        open: Option<u32>,
    ) -> ResultOf<()> {
        let source = match self.candidate(project, root, path, file) {
            Ok(source) => source,
            Err(e) => {
                self.forget(file);
                self.inline.sync(self.diff_session);
                return if open.is_some() { Err(e) } else { Ok(()) };
            }
        };
        self.with_watches(vec![source], |editor, sources| {
            let source = &sources[0];
            let text = match Self::read_source(project, path, &source.oid, open.is_some()) {
                Ok(text) => text,
                Err(error) => {
                    editor.forget(file);
                    return if open.is_some() {
                        Err(Error::Failed(error))
                    } else {
                        Ok(())
                    };
                }
            };
            if let Some(line) = open {
                let range = line_range(&text, line).ok_or(Error::Stale)?;
                host::open_editor_as_text(path, Some(range))?;
            }
            editor.display(source, &text)
        })
        .map_err(|e| e.to_string())
    }

    pub(super) fn decorate_open(&mut self) {
        if self.inline.pending.is_empty() {
            return;
        }
        let Some(project) = host::invoking_project() else {
            return;
        };
        if let Err(e) = host::open_editors().and_then(|editors| self.batch(&project, editors)) {
            warn(e);
        }
    }

    fn batch(
        &mut self,
        project: &openidea_plugin::Project,
        mut editors: Vec<openidea_plugin::OpenEditor>,
    ) -> Result<(), Error> {
        let root = project.root()?;
        let marked = self.marked_files();
        editors.sort_by_key(|e| !e.active);
        let mut matching = Vec::new();
        for editor in editors.iter().filter(|e| !e.dirty) {
            if let Some(path) = relative_to(&root, &editor.path)
                && let Some(file) = self.file_at(&root, path, &marked)
                && !matching.iter().any(|&(_, i)| i == file)
            {
                matching.push((path, file));
                if matching.len() == OPEN_LIMIT {
                    break;
                }
            }
        }
        let candidates = matching
            .into_iter()
            .filter_map(|(path, file)| self.candidate(project, &root, path, file).ok())
            .collect();
        self.with_watches(candidates, |editor, sources| {
            editor.read_batch(project, sources)
        })
    }

    fn read_batch(
        &mut self,
        project: &openidea_plugin::Project,
        candidates: &[Displayed],
    ) -> Result<(), Error> {
        let paths: Vec<_> = candidates.iter().map(|s| s.relative.as_str()).collect();
        let texts = match project.read_files(&paths) {
            // API 1.27 limits the combined result to 16 MiB. Process each
            // half independently so the first half's text is dropped.
            Err(Error::Invalid(_)) if paths.len() > 1 => {
                let (left, right) = candidates.split_at(paths.len() / 2);
                return self
                    .read_batch(project, left)
                    .and(self.read_batch(project, right));
            }
            result => result?,
        };
        let mut result = Ok(());
        for (source, text) in candidates.iter().zip(texts) {
            if let Some(text) = text
                && blob_matches(&text, Some(&source.oid))
            {
                result = result.and(self.display(source, &text));
            } else {
                self.forget(source.file);
            }
        }
        result
    }

    fn forget(&mut self, file: usize) {
        if let Some(i) = self.inline.displayed.iter().position(|d| d.file == file) {
            self.inline.remove(self.diff_session, i);
        }
    }

    fn display(&mut self, source: &Displayed, text: &str) -> Result<(), Error> {
        if let Some(live) = self
            .inline
            .displayed
            .iter_mut()
            .find(|d| d.path == source.path && d.file == source.file && d.oid == source.oid)
        {
            live.filters.clone_from(&source.filters);
            return Ok(());
        }
        if self.paint(source, text).map_err(Error::Failed)? {
            if self.inline.displayed.len() == OPEN_LIMIT {
                self.inline.remove(self.diff_session, 0);
            }
            self.inline.displayed.push(source.clone());
        }
        Ok(())
    }

    fn paint(&self, source: &Displayed, text: &str) -> ResultOf<bool> {
        let r = self.review.as_ref().ok_or_else(stale)?;
        let mut items = vec![];
        for (key, mark) in &self.inline.pending {
            if source.file != mark.file {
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
                        json!([self.diff_session.to_string(), source.token, key]).to_string(),
                    ),
                }],
            });
        }
        // Only count threads that survived file, blob and range validation.
        if let Some(first) = items
            .iter()
            .min_by_key(|item| (item.range.start.line, &item.actions[0].argument))
        {
            let id = lines(self.diff_session, source.token);
            let path = &source.relative;
            host::set_actionable_decorations(path, &id, &items).map_err(|e| e.to_string())?;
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
    }
    register_background(session, focused);
    Ok(())
}

fn register_background(session: Session, focused: Option<&str>) {
    // Register the owner before the first host write. A failed focus
    // fallback must not orphan markers on successfully decorated siblings.
    let mut e = session.borrow_mut();
    EDITORS.with_borrow_mut(|tabs| tabs.insert(e.tab_key.clone(), Some(session.clone())));
    e.decorate_open();
    if let (Some(project), Some(path)) = (host::invoking_project(), focused)
        && let Some(path) = relative(&project, path)
        && !e.inline.displayed.iter().any(|d| d.relative == path)
        && let Err(error) = e.decorate(&project, &path)
    {
        host::log(openidea_plugin::LogLevel::Warn, &error);
    }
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
                        editor.inline.sync(session);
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

fn at_cursor(ctx: &Invocation) -> Result<(String, u64, String), Error> {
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
            found = Some((e.diff_session.to_string(), display.token, key.clone()));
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
    let (id, token, key) = match arg {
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
        || !editor
            .inline
            .displayed
            .iter()
            .any(|d| d.token == token && d.file == mark.file && d.path == absolute)
    {
        return Err(Error::Stale);
    }
    editor
        .verify(&project, &path, mark.file)
        .map_err(Error::Failed)?;
    let anchor = (mark.file, ReviewSide::Right, mark.line);
    editor
        .review
        .as_mut()
        .ok_or(Error::Stale)?
        .open_thread_at(&editor.api, editor.diff_session, editor.revision, anchor)
        .map_err(Error::Failed)
}

#[cfg(test)]
pub(crate) fn tab_bound(key: &str, ctx: &Invocation) -> bool {
    EDITORS.with_borrow(|tabs| bound(&tabs[key].as_ref().unwrap().borrow(), ctx))
}

#[cfg(test)]
mod tests;
