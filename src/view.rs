//! Tool windows own the inbox. Each editor tab owns its comparison and preview.
pub(crate) mod clone;
mod comparison;
mod detail;
pub(crate) use detail::diff_action;
pub(crate) use detail::inline;
#[cfg(not(feature = "preview"))]
pub(crate) use detail::mr_changed;
#[cfg(not(feature = "preview"))]
pub(crate) use detail::reading::{review_baseline, save_checkpoint};

fn login() -> ResultOf<()> {
    crate::auth::login()?;
    detail::reconnect_waiting();
    Ok(())
}

pub(crate) mod inbox;
#[cfg(target_arch = "wasm32")]
mod native;

#[derive(Debug, PartialEq)]
pub(crate) enum Target {
    Detail(String, u32),
    Draft(String, u32),
}
impl Target {
    pub(crate) fn from_tab(view: &str) -> Option<Self> {
        let mut fields = view.strip_prefix("tab:")?.splitn(3, ':');
        let tab = fields.next()?;
        let revision = fields.next()?.parse::<u32>().ok()?;
        let key = fields.next()?;
        if revision == 0 || key.is_empty() {
            return None;
        }
        match tab {
            detail::TAB => Some(Self::Detail(key.into(), revision)),
            creation::TAB => Some(Self::Draft(key.into(), revision)),
            _ => None,
        }
    }
}
use crate::{
    Codeup, ResultOf,
    api::{Api, CommentAnchor, Publication},
    creation,
    discussion::Discussion,
    model::*,
    tr,
    tree::Files,
};
use openidea_plugin::{ContentTab, NotificationLevel, host};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{cell::RefCell, rc::Rc};

#[derive(Default, Serialize)]
pub(crate) struct Review {
    #[serde(rename = "connectionError", skip_serializing_if = "Option::is_none")]
    connection_error: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    history: Vec<serde_json::Value>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    unread: Vec<String>,
    rows: Vec<Row>,
    #[serde(skip_serializing_if = "String::is_empty")]
    search: String,
    #[serde(rename = "listId", skip_serializing_if = "Option::is_none")]
    list_id: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    resume: Option<inbox::Resume>,
    #[serde(rename = "countTicket", skip_serializing_if = "Option::is_none")]
    count_ticket: Option<u32>,
    #[serde(rename = "refreshTicket", skip_serializing_if = "Option::is_none")]
    refresh_ticket: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    selected: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    states: Vec<crate::filters::StateTab>,
    toolbar: Vec<Button>,
    status: Option<String>,
    flat: bool,
}
#[derive(Serialize)]
struct Button {
    id: String,
    label: String,
    icon: Option<String>,
    enabled: bool,
}
#[derive(Serialize)]
#[serde(untagged)]
enum Row {
    Request {
        #[serde(flatten)]
        item: TreeItem,
        state: String,
        author: String,
        source: String,
        target: String,
        updated: Option<String>,
        conflict: bool,
        unresolved: Option<u64>,
        worktree: bool,
    },
    File(File),
    Group(TreeItem),
}
#[derive(Serialize)]
struct TreeItem {
    key: String,
    parent: Option<String>,
    label: String,
    detail: Option<String>,
    icon: Option<String>,
    expandable: bool,
    expanded: bool,
}
#[derive(Serialize)]
struct File {
    #[serde(flatten)]
    item: TreeItem,
    path: String,
    status: ChangeStatus,
}
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(crate) enum ReviewCommand {
    Tree,
    Preview {
        key: String,
    },
    Open {
        key: String,
    },
    Select {
        key: String,
    },
    LineOptions {
        key: String,
        number: u32,
    },
    Line {
        target: LineComment,
        publication: Publication,
        content: String,
    },
    Reply {
        key: String,
        content: String,
    },
    Button {
        id: String,
        key: Option<String>,
    },
    Navigate {
        event: Navigation,
    },
}
#[derive(Deserialize)]
#[serde(tag = "kind", content = "key", rename_all = "camelCase")]
pub(crate) enum Navigation {
    Expand(String),
    Collapse(String),
    ExpandAll,
    CollapseAll,
    Locate(String),
    SetGrouping(bool),
}

enum Mode {
    Files,
    Comments(Discussion),
    Commit(Commit, Files),
}
struct ReviewState {
    mode: Mode,
    mr: Mr,
    patches: Vec<Patch>,
    pair: Pair,
    files: Option<Files>,
    selected_thread: Option<String>,
}

impl openidea_plugin::views::Views for Codeup {
    fn render(
        &mut self,
        view: &str,
        _: Option<openidea_plugin::views::Viewport>,
        _: &openidea_plugin::Invocation,
    ) -> Result<openidea_plugin::views::View, openidea_plugin::Error> {
        Err(openidea_plugin::Error::NotFound(view.to_owned()))
    }
    fn handle(
        &mut self,
        view: &str,
        event: openidea_plugin::views::ViewEvent,
        ctx: &openidea_plugin::Invocation,
    ) -> Result<(), openidea_plugin::Error> {
        match view {
            clone::VIEW => clone::handle(event),
            inbox::VIEW => inbox::handle(event, ctx),
            detail::TAB => detail::handle(event, ctx),
            creation::TAB => creation::handle(event, ctx),
            _ => Ok(()),
        }
    }
}

fn group(key: &str, title: &str, detail: Option<String>, icon: Option<&str>) -> Row {
    Row::Group(group_item(key, title, detail, icon))
}

fn group_item(key: &str, title: &str, detail: Option<String>, icon: Option<&str>) -> TreeItem {
    TreeItem {
        key: key.into(),
        parent: None,
        label: title
            .replace(['\n', '\r', '\0'], " ")
            .chars()
            .take(245)
            .collect(),
        icon: icon.map(str::to_owned),
        detail,
        expandable: false,
        expanded: false,
    }
}
fn button(id: &str, label: &str, icon: Option<&str>) -> Button {
    Button {
        id: id.into(),
        label: label.into(),
        icon: icon.map(str::to_owned),
        enabled: true,
    }
}
fn mr_key(m: &Mr) -> String {
    format!("mr:{}:{}", m.target_project_id, m.local_id)
}
impl ReviewState {
    #[cfg(test)]
    fn new(api: &Api, m: &Mr) -> ResultOf<Self> {
        crate::reads::immediate(Self::read(api, &crate::reads::Read::Inline, m, false))
    }

    async fn read(api: &Api, io: &crate::reads::Read, m: &Mr, reuse: bool) -> ResultOf<Self> {
        let mut cached = if reuse && let Some(cached) = api.cached_review(m) {
            if let Some(patches) = cached.patches {
                return Self::from_snapshot(cached.mr, patches);
            }
            Some(cached.mr)
        } else {
            None
        };
        let (mr, patches) = api
            .current_read(|| {
                let snapshot = cached.take();
                async move {
                    if let Some(mr) = snapshot {
                        let patches = api.read_patches(io, &mr).await?;
                        Ok((mr, patches))
                    } else {
                        crate::reads::join(api.read_detail(io, m), api.read_patches(io, m)).await
                    }
                }
            })
            .await?;
        let review = Self::complete_snapshot(m, mr, patches)?;
        api.remember_review(&review.mr, Some(&review.patches));
        Ok(review)
    }

    fn complete_snapshot(m: &Mr, mut mr: Mr, patches: Vec<Patch>) -> ResultOf<Self> {
        mr.retain_missing_fields(m);
        Self::from_snapshot(mr, patches)
    }

    fn from_snapshot(mr: Mr, patches: Vec<Patch>) -> ResultOf<Self> {
        let pair = Pair::latest(&patches)?;
        Ok(Self {
            mode: Mode::Files,
            mr,
            patches,
            pair,
            files: None,
            selected_thread: None,
        })
    }
    #[cfg(test)]
    fn load_tree(&mut self, api: &Api) -> ResultOf<()> {
        self.install_tree(
            api,
            self.pair.clone(),
            api.tree(&self.mr, &self.pair)?,
            false,
        )
    }
    fn install_tree(
        &mut self,
        api: &Api,
        pair: Pair,
        changes: Vec<Change>,
        compare: bool,
    ) -> ResultOf<()> {
        let mut files = Files::new(&api.org, &self.mr, pair.range(), changes)?;
        files.flat = self.files.as_ref().is_some_and(|f| f.flat);
        self.files = Some(files);
        if compare {
            self.pair = pair;
            self.mode = Mode::Files;
        }
        Ok(())
    }
    #[cfg(target_arch = "wasm32")]
    fn native_ready(&self) -> bool {
        !matches!(self.mode, Mode::Comments(_)) && self.current_files().is_some()
    }
    fn render(&self, api: &Api, r: &mut Review) {
        let files = self.current_files();
        r.flat = files.is_some_and(|f| f.flat);
        if files.is_some() && matches!(self.mode, Mode::Files) && self.writable(api) {
            r.toolbar.push(button(
                ADD_LINE,
                tr("Add line comment", "添加行内评论"),
                Some("review-comment"),
            ));
        }
        if !cfg!(feature = "preview")
            && let Some(c) = self.selected_comment()
        {
            if c.reply_anchor().is_ok() {
                r.toolbar.push(button("reply", tr("Reply", "回复"), None));
            }
            if let Some(resolved) = c.resolved {
                r.toolbar.push(if resolved {
                    button("reopen", tr("Reopen discussion", "重新打开讨论"), None)
                } else {
                    button("resolve", tr("Resolve", "解决讨论"), None)
                });
            }
        }
        if let Mode::Comments(d) = &self.mode {
            if self.selected_position().is_some() {
                r.toolbar.push(button(
                    "open-line",
                    tr("Go to comment line", "跳转到评论行"),
                    None,
                ));
            }
            r.toolbar.push(button(
                "transcript",
                tr("Read full discussion", "查看完整评论和回复"),
                Some("file-text"),
            ));
            r.selected = self.selected_thread.clone();
            render_discussion(r, d, files);
            return;
        }
        if let Mode::Commit(commit, _) = &self.mode {
            r.rows.push(group(
                "commit-title",
                &commit.title,
                Some(format!("{:.8} · {}", commit.id, commit.author_name)),
                Some("commit"),
            ));
        }
        let Some(files) = files else { return };
        r.selected = files.selected.clone();
        render_files(r, files);
        let (left, right) = self.labels();
        r.status = Some(format!(
            "Codeup · {} {} · {left} → {right}",
            files.changes.len(),
            tr("files", "个文件")
        ));
    }
    fn current_files(&self) -> Option<&Files> {
        if let Mode::Commit(_, files) = &self.mode {
            Some(files)
        } else {
            self.files.as_ref()
        }
    }
    fn labels(&self) -> (String, String) {
        if let Mode::Commit(c, _) = &self.mode {
            (
                format!(
                    "{} {:.8}",
                    tr("First parent", "第一父提交"),
                    c.parent_ids[0]
                ),
                format!("Commit {:.8}", c.id),
            )
        } else {
            (self.pair.left.label(), self.pair.right.label())
        }
    }
    fn index(&self, key: &str) -> Option<usize> {
        if let Mode::Comments(d) = &self.mode {
            let (_, thread) = d.thread(key)?;
            thread.file
        } else {
            self.current_files()?.keys.iter().position(|k| k == key)
        }
    }
    fn navigate(&mut self, event: Navigation) -> ResultOf<()> {
        if let Mode::Comments(d) = &mut self.mode {
            match event {
                Navigation::Expand(k) => {
                    d.collapsed.remove(&k);
                }
                Navigation::Collapse(k) => {
                    d.collapsed.insert(k);
                }
                Navigation::ExpandAll => d.collapsed.clear(),
                Navigation::CollapseAll => {
                    d.collapsed = (0..d.groups.len())
                        .map(|i| format!("discussion:{i}"))
                        .collect()
                }
                Navigation::Locate(k) => {
                    let (g, _) = d.thread(&k).ok_or("Outdated comment")?;
                    d.collapsed.remove(&format!("discussion:{g}"));
                }
                Navigation::SetGrouping(g) => {
                    if let Some(files) = &mut self.files {
                        files.flat = g;
                    }
                }
            }
            return Ok(());
        }
        let files = if let Mode::Commit(_, f) = &mut self.mode {
            f
        } else {
            self.files.as_mut().ok_or_else(crate::actions::stale)?
        };
        file_event(files, event)
    }
    #[cfg(test)]
    fn compare(&mut self, api: &Api, left: &str, right: &str) -> ResultOf<()> {
        let pair = Pair::select(&self.patches, left, right)?;
        let changes = api.tree(&self.mr, &pair)?;
        self.install_tree(api, pair, changes, true)
    }
    fn install_commit(&mut self, api: &Api, c: Commit, changes: Vec<Change>) -> ResultOf<()> {
        let mut files = Files::new(&api.org, &self.mr, c.range()?, changes)?;
        files.flat = self.files.as_ref().is_some_and(|f| f.flat);
        self.mode = Mode::Commit(c, files);
        Ok(())
    }
    fn set_discussion(&mut self, comments: Vec<Comment>, unresolved: bool) {
        self.selected_thread = None;
        self.mode = Mode::Comments(Discussion::new(
            comments,
            unresolved,
            self.files.as_ref(),
            &self.pair,
        ));
    }

    fn open_transcript(&self, api: &Api) -> ResultOf<()> {
        let Mode::Comments(discussion) = &self.mode else {
            return Err("No discussion".into());
        };
        let (kind, name) = if discussion.unresolved {
            ("unresolved", tr("Unresolved", "未解决"))
        } else {
            ("comments", tr("Comments", "评论"))
        };
        host::open_content_tab(&ContentTab {
            key: format!(
                "{}:{}:{}:{}",
                api.org,
                mr_key(&self.mr),
                self.pair.right.patch_set_biz_id,
                kind
            ),
            title: format!("!{} · {name}", self.mr.local_id),
            file_name: Some("review.txt".into()),
            language: None,
            content: crate::report::comments(&discussion.comments),
            read_only: true,
            actions: vec![],
        })
        .map_err(|e| e.to_string())
    }
}
fn render_files(r: &mut Review, files: &Files) {
    for e in files.rows() {
        let dir = e.index.is_none();
        let mut item = TreeItem {
            expanded: dir && !files.collapsed.contains(&e.key),
            key: e.key,
            parent: e.parent,
            label: e.label,
            icon: dir.then(|| "folder".into()),
            detail: None,
            expandable: dir,
        };
        r.rows.push(if let Some(i) = e.index {
            let c = &files.changes[i];
            let mut summary = c.summary();
            if files.flat
                && let Some((dir, name)) = c.name().rsplit_once('/')
            {
                item.label = name.to_owned();
                summary = format!("{summary}  {dir}");
            }
            item.detail = Some(summary);
            Row::File(File {
                item,
                path: c.name().into(),
                status: c.status(),
            })
        } else {
            Row::Group(item)
        });
    }
    if files.changes.is_empty() {
        r.rows
            .push(group("empty", tr("No changes", "没有改动"), None, None))
    }
}

fn file_event(files: &mut Files, event: Navigation) -> ResultOf<()> {
    match event {
        Navigation::Expand(k) => {
            files.collapsed.remove(&k);
        }
        Navigation::Collapse(k) => {
            files.collapsed.insert(k);
        }
        Navigation::SetGrouping(g) => files.flat = g,
        Navigation::ExpandAll => files.collapsed.clear(),
        Navigation::CollapseAll => files.collapse_all(),
        Navigation::Locate(k) => files.locate(&k)?,
    }
    Ok(())
}

impl creation::DraftReview {
    pub(crate) fn model(&self) -> Review {
        let mut review = Review {
            flat: self.files.flat,
            status: Some(self.status.clone()),
            ..Review::default()
        };
        render_files(&mut review, &self.files);
        review
    }
}

impl ReviewState {
    fn apply(&mut self, api: &Api, command: ReviewCommand) -> ResultOf<bool> {
        use ReviewCommand::*;
        let mut wrote = false;
        match command {
            Navigate { event } => self.navigate(event)?,
            Tree => {}
            Select { key } => {
                let Mode::Comments(d) = &self.mode else {
                    return Err("No discussion".into());
                };
                d.thread(&key).ok_or("Outdated comment")?;
                self.selected_thread = Some(key);
            }
            Line {
                target,
                publication,
                content,
            } if !api.demo() => wrote = self.line_comment(api, target, publication, &content)?,
            Reply { key, content }
                if !api.demo() && self.selected_thread.as_ref() == Some(&key) =>
            {
                let anchor = self
                    .selected_comment()
                    .ok_or_else(crate::actions::stale)?
                    .reply_anchor()?;
                api.post_comment(&self.mr, anchor, &content, Publication::Publish)?;
                self.refresh_discussion(api, tr("Reply published", "回复已发布"));
                wrote = true;
            }
            Button { id, .. } if id == "transcript" => self.open_transcript(api)?,
            Button { id, key }
                if !api.demo()
                    && key.is_some()
                    && key == self.selected_thread
                    && matches!(id.as_str(), "resolve" | "reopen") =>
            {
                self.set_resolved(api, id == "resolve")?;
                wrote = true;
            }
            _ => return Err("Action unavailable".into()),
        }
        Ok(wrote)
    }

    fn run(&mut self, api: &Api, command: ReviewCommand) -> ResultOf<(Value, bool)> {
        use ReviewCommand::*;
        let wrote = match command {
            LineOptions { key, number } => {
                return Ok((self.comment_preview(api, &key, number)?, false));
            }
            Preview { key } => return Ok((self.comparison(api, &key)?.preview(), false)),
            Open { key } => return Ok((self.comparison(api, &key)?.open()?, false)),
            command => self.apply(api, command)?,
        };
        let mut review = Review::default();
        self.render(api, &mut review);
        let mut data = json!(review);
        if let Mode::Comments(d) = &self.mode {
            data["discussion"] = json!(true);
            if let Some(key) = &self.selected_thread
                && let Some((_, thread)) = d.thread(key)
            {
                let comment = &d.comments[thread.index];
                if let Some((_, side, line)) = self.selected_position() {
                    data["line"] = json!(line + 1);
                    data["side"] = json!(if side == openidea_plugin::ReviewSide::Left {
                        "left"
                    } else {
                        "right"
                    });
                }
                data["transcript"] = json!(crate::report::comments(std::slice::from_ref(comment)));
            }
        }
        Ok((data, wrote))
    }
}

fn render_discussion(r: &mut Review, d: &Discussion, files: Option<&Files>) {
    let title = if d.unresolved {
        tr("Unresolved comments", "未解决的评论")
    } else {
        tr("All comments", "全部评论")
    };
    r.status = Some(format!("Codeup · {title} · {}", d.comments.len()));
    if d.comments.is_empty() {
        r.rows
            .push(group("empty", tr("No comments", "暂无评论"), None, None));
    }
    for (i, (path, threads)) in d.groups.iter().enumerate() {
        if let Some(key) = &d.focused
            && !threads.iter().any(|t| &t.key == key)
        {
            continue;
        }
        let parent = format!("discussion:{i}");
        let label = path.as_deref().unwrap_or(tr("General", "全局评论"));
        r.rows.push(Row::Group(TreeItem {
            key: parent.clone(),
            parent: None,
            label: label
                .chars()
                .filter(|c| !c.is_control())
                .take(245)
                .collect(),
            icon: Some("review-comment".into()),
            detail: Some(threads.len().to_string()),
            expandable: true,
            expanded: !d.collapsed.contains(&parent),
        }));
        for thread in threads {
            if d.focused.as_ref().is_some_and(|k| k != &thread.key) {
                continue;
            }
            let c = &d.comments[thread.index];
            let line = thread.line.map(|n| format!("L{n}  ")).unwrap_or_default();
            let state = match c.resolved {
                Some(true) => tr("Resolved", "已解决"),
                Some(false) => tr("Open", "未解决"),
                None => "",
            };
            let mut text = format!("{line}{}  {state}  {}", c.author.name, c.plain_text());
            if c.out_dated == Some(true) {
                text = format!("{} · {text}", tr("Outdated", "已过期"));
            }
            if thread.relocated && thread.file.is_some() {
                text = format!("{} · {text}", tr("Relocated", "已重新定位"));
            }
            if files.is_some() && path.is_some() && thread.file.is_none() {
                let version = c
                    .patch
                    .as_ref()
                    .map(|p| format!("v{} · ", p.version_no))
                    .unwrap_or_default();
                text = format!(
                    "{version}{} · {text}",
                    tr("Outside comparison", "不在当前对比中")
                );
            }
            let replies = c
                .child_comments_list
                .as_ref()
                .filter(|v| !v.is_empty())
                .map(|v| format!("{} {}", v.len(), tr("replies", "条回复")));
            let item = TreeItem {
                key: thread.key.clone(),
                parent: Some(parent.clone()),
                label: text
                    .replace(['\r', '\n', '\0'], " ")
                    .chars()
                    .take(245)
                    .collect(),
                detail: replies,
                icon: None,
                expandable: false,
                expanded: false,
            };
            r.rows
                .push(if let (Some(files), Some(idx)) = (files, thread.file) {
                    let change = &files.changes[idx];
                    Row::File(File {
                        item,
                        path: change.name().to_owned(),
                        status: change.status(),
                    })
                } else {
                    Row::Group(item)
                });
        }
    }
}

const ADD_LINE: &str = "add-line-comment";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct LineComment {
    row_key: String,
    comparison_key: String,
    side: openidea_plugin::ReviewSide,
    line: u32,
}

impl ReviewState {
    fn record_comment(&mut self) {
        self.mr.total_comment_count = self.mr.total_comment_count.map(|n| n.saturating_add(1));
        self.mr.un_resolved_comment_count = self
            .mr
            .un_resolved_comment_count
            .map(|n| n.saturating_add(1));
    }

    fn line_comment(
        &mut self,
        api: &Api,
        event: LineComment,
        publication: Publication,
        content: &str,
    ) -> ResultOf<bool> {
        if !matches!(self.mode, Mode::Files)
            || !self.writable(api)
            || event.row_key != event.comparison_key
        {
            return Err(tr(
                "Reopen the file in the merge request first",
                "请先从合并请求重新打开文件",
            )
            .into());
        }
        let index = self
            .index(&event.row_key)
            .ok_or_else(crate::actions::stale)?;
        let anchor = self.line_anchor(index, event.side, event.line)?;
        let live = crate::actions::current_request(api, &self.mr)?;
        if !live.active() {
            return Err(crate::actions::stale());
        }
        crate::actions::require_latest(api, &live, &self.pair)?;
        api.post_comment(&self.mr, anchor, content, publication)?;
        let published = publication == Publication::Publish;
        let message = if published {
            self.record_comment();
            tr("Comment published", "评论已发布")
        } else {
            tr(
                "Draft saved. Select it when reviewing.",
                "草稿已保存，可在评审时勾选提交。",
            )
        };
        host::notify(NotificationLevel::Info, "Codeup", message);
        Ok(published)
    }

    fn selected_comment(&self) -> Option<&Comment> {
        let Mode::Comments(d) = &self.mode else {
            return None;
        };
        let key = self.selected_thread.as_ref()?;
        let (_, thread) = d.thread(key)?;
        let comment = d.comments.get(thread.index)?;
        comment
            .comment_biz_id
            .as_ref()
            .filter(|id| !id.is_empty())?;
        Some(comment)
    }

    fn refresh_counts(&mut self, api: &Api) {
        // A reply may change the server's discussion totals independently of its parent.
        match api.detail(&self.mr) {
            Ok(mr) => {
                self.mr.total_comment_count = mr.total_comment_count;
                self.mr.un_resolved_comment_count = mr.un_resolved_comment_count;
            }
            Err(error) => {
                self.mr.total_comment_count = None;
                self.mr.un_resolved_comment_count = None;
                host::notify(NotificationLevel::Warning, "Codeup", &error);
            }
        }
    }

    fn set_resolved(&mut self, api: &Api, resolved: bool) -> ResultOf<()> {
        let comment = self.selected_comment().ok_or_else(crate::actions::stale)?;
        if comment.resolved != Some(!resolved) {
            return Err(crate::actions::stale());
        }
        api.edit_comment(
            &self.mr,
            &comment.key().ok_or_else(crate::actions::stale)?,
            false,
            &crate::api::CommentEdit::Resolve { resolved },
        )?;
        let message = if resolved {
            tr("Discussion resolved", "讨论已解决")
        } else {
            tr("Discussion reopened", "讨论已重新打开")
        };
        self.refresh_discussion(api, message);
        Ok(())
    }

    fn replace_discussion(&mut self, mut comments: Vec<Comment>) {
        let Mode::Comments(previous) = &mut self.mode else {
            unreachable!()
        };
        if previous.unresolved {
            comments.retain(|c| c.resolved != Some(true));
        }
        let mut next = Discussion::new(
            comments,
            previous.unresolved,
            self.files.as_ref(),
            &self.pair,
        );
        self.selected_thread = next.restore_selection(previous, self.selected_thread.as_deref());
        *previous = next;
    }

    fn refresh_discussion(&mut self, api: &Api, message: &str) {
        self.refresh_counts(api);
        let Mode::Comments(d) = &self.mode else {
            unreachable!()
        };
        if let Ok(comments) = api.comments(&self.mr, d.unresolved) {
            self.replace_discussion(comments);
            host::notify(NotificationLevel::Info, "Codeup", message);
        } else {
            self.selected_thread = None;
            self.mode = Mode::Files;
            host::notify(
                NotificationLevel::Warning,
                "Codeup",
                &format!(
                    "{message} · {}",
                    tr(
                        "Open the discussions again to refresh",
                        "重新打开讨论以刷新"
                    )
                ),
            );
        }
    }
}

// The host rejects Web Tab messages above 8 MiB, including JSON escaping.
pub(crate) fn send_reply(
    tab: &str,
    key: &str,
    id: u32,
    reply: Value,
) -> Result<(), openidea_plugin::Error> {
    let text = reply.to_string();
    if text.len() > 8 << 20 {
        let error = tr(
            "Preview too large. Open the file in the IDE.",
            "预览过大，请在 IDE 中打开文件。",
        );
        return host::post_tab_message(tab, key, &json!({"id":id,"error":error}).to_string());
    }
    host::post_tab_message(tab, key, &text)
}
