//! Tool windows own the inbox. Each editor tab owns its comparison and preview.
mod comparison;
mod detail;
pub(crate) mod inbox;
#[cfg(target_arch = "wasm32")]
mod native;

#[derive(Clone, PartialEq)]
pub(crate) enum Target {
    Detail(String, u32),
    Draft(String, u32),
}
pub(crate) const NATIVE: &str = "changes";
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
struct Review {
    rows: Vec<Row>,
    #[serde(skip_serializing_if = "String::is_empty")]
    search: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    selected: Option<String>,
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
    Native,
    Preview { key: String },
    Open { key: String },
    Select { key: String },
    Line { target: LineComment },
    Button { id: String, key: Option<String> },
    Navigate { event: Navigation },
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
    files: Files,
    cache: Option<(String, TextPair)>,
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
            inbox::VIEW => inbox::handle(event, ctx),
            detail::TAB => detail::handle(event),
            creation::TAB => creation::handle(event, ctx),
            _ => Ok(()),
        }
    }
}

fn group(key: &str, title: &str, detail: Option<String>, icon: Option<&str>) -> Row {
    Row::Group(TreeItem {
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
    })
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
    fn new(api: &Api, m: &Mr) -> ResultOf<Self> {
        let _task = api.task(tr("Load merge request details", "加载合并请求详情"));
        Self::from_detail(api, api.detail(m)?)
    }

    fn from_detail(api: &Api, mr: Mr) -> ResultOf<Self> {
        let patches = api.patches(&mr)?;
        let pair = Pair::latest(&patches)?;
        let files = Files::new(&api.org, &mr, pair.range(), api.tree(&mr, &pair)?)?;
        Ok(Self {
            mode: Mode::Files,
            mr,
            patches,
            pair,
            files,
            cache: None,
            selected_thread: None,
        })
    }
    fn render(&self, r: &mut Review) {
        let files = self.current_files();
        r.flat = files.flat;
        if !cfg!(feature = "preview")
            && matches!(self.mode, Mode::Files)
            && self.pair.range().review_bases.is_some()
        {
            r.toolbar.push(button(
                "add-line-comment",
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
        render_files(r, files);
        let (left, right) = self.labels();
        r.status = Some(format!(
            "Codeup · {} {} · {left} → {right}",
            files.changes.len(),
            tr("files", "个文件")
        ));
    }
    fn current_files(&self) -> &Files {
        if let Mode::Commit(_, files) = &self.mode {
            files
        } else {
            &self.files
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
            self.current_files().keys.iter().position(|k| k == key)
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
                Navigation::SetGrouping(g) => self.files.flat = g,
            }
            return Ok(());
        }
        let files = if let Mode::Commit(_, f) = &mut self.mode {
            f
        } else {
            &mut self.files
        };
        file_event(files, event)
    }
    fn compare(&mut self, api: &Api, left: &str, right: &str) -> ResultOf<()> {
        let pair = Pair::select(&self.patches, left, right)?;
        let _task = api.task(tr("Compare merge request versions", "对比合并请求版本"));
        let mut files = Files::new(&api.org, &self.mr, pair.range(), api.tree(&self.mr, &pair)?)?;
        files.flat = self.files.flat;
        self.pair = pair;
        self.files = files;
        self.mode = Mode::Files;
        self.cache = None;
        Ok(())
    }
    fn commit(&mut self, api: &Api, c: Commit) -> ResultOf<()> {
        let range = c.range()?;
        let mut files = Files::new(
            &api.org,
            &self.mr,
            range,
            api.exact_changes(&self.mr, range)?,
        )?;
        files.flat = self.files.flat;
        self.mode = Mode::Commit(c, files);
        self.cache = None;
        Ok(())
    }
    fn load_discussion(&mut self, api: &Api, unresolved: bool) -> ResultOf<()> {
        let comments = api.comments(&self.mr, unresolved)?;
        self.selected_thread = None;
        self.mode = Mode::Comments(Discussion::new(
            comments,
            unresolved,
            &self.files,
            &self.pair,
        ));
        Ok(())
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
    pub(crate) fn run(&mut self, command: ReviewCommand) -> ResultOf<Value> {
        use ReviewCommand::*;
        match command {
            Preview { key } => return Ok(self.comparison(&key)?.preview()),
            Open { key } => return self.comparison(&key)?.open(),
            Navigate { event } => file_event(&mut self.files, event)?,
            Tree => {}
            _ => return Err("Unavailable in a draft comparison".into()),
        }
        Ok(json!(self.model()))
    }

    fn model(&self) -> Review {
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
            Line { target } if !api.demo() => wrote = self.line_comment(api, target)?,
            Button { id, .. } if id == "transcript" => self.open_transcript(api)?,
            Button { id, key }
                if !api.demo()
                    && key.is_some()
                    && key == self.selected_thread
                    && matches!(id.as_str(), "reply" | "resolve" | "reopen") =>
            {
                wrote = self.discuss(api, &id)?;
            }
            _ => return Err("Action unavailable".into()),
        }
        Ok(wrote)
    }

    fn run(&mut self, api: &Api, command: ReviewCommand) -> ResultOf<(Value, bool)> {
        use ReviewCommand::*;
        let wrote = match command {
            Preview { key } => return Ok((self.comparison(api, &key)?.preview(), false)),
            Open { key } => return Ok((self.comparison(api, &key)?.open()?, false)),
            command => self.apply(api, command)?,
        };
        let mut review = Review::default();
        self.render(&mut review);
        let mut data = json!(review);
        if let Mode::Comments(d) = &self.mode {
            data["discussion"] = json!(true);
            if let Some(key) = &self.selected_thread
                && let Some((_, thread)) = d.thread(key)
            {
                let comment = &d.comments[thread.index];
                data["line"] = json!(comment.line_number);
                data["side"] = json!(if comment
                    .patch
                    .as_ref()
                    .is_some_and(|p| p.patch_set_biz_id == self.pair.left.patch_set_biz_id)
                {
                    "left"
                } else {
                    "right"
                });
                data["transcript"] = json!(crate::report::comments(std::slice::from_ref(comment)));
            }
        }
        Ok((data, wrote))
    }
}

fn render_discussion(r: &mut Review, d: &Discussion, files: &Files) {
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
            let line = c.line_number.map(|n| format!("L{n}  ")).unwrap_or_default();
            let state = match c.resolved {
                Some(true) => tr("Resolved", "已解决"),
                Some(false) => tr("Open", "未解决"),
                None => "",
            };
            let mut text = format!("{line}{}  {state}  {}", c.author.name, c.plain_text());
            if path.is_some() && thread.file.is_none() {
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
            r.rows.push(if let Some(idx) = thread.file {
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

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct LineComment {
    row_key: String,
    comparison_key: String,
    side: CommentSide,
    line: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum CommentSide {
    Left,
    Right,
}

impl ReviewState {
    fn record_comment(&mut self) {
        self.mr.total_comment_count = self.mr.total_comment_count.map(|n| n.saturating_add(1));
        self.mr.un_resolved_comment_count = self
            .mr
            .un_resolved_comment_count
            .map(|n| n.saturating_add(1));
    }

    fn line_comment(&mut self, api: &Api, event: LineComment) -> ResultOf<bool> {
        if !matches!(self.mode, Mode::Files)
            || self.pair.range().review_bases.is_none()
            || event.row_key != event.comparison_key
        {
            return Err(tr(
                "Reopen the file in the merge request first",
                "请先从合并请求重新打开文件",
            )
            .into());
        }
        let line = event.line.checked_add(1).ok_or("Invalid line")?;
        let comparison = self.comparison(api, &event.row_key)?;
        let (path, snapshot) = match event.side {
            CommentSide::Left => (&comparison.change.old_path, &comparison.text.left),
            CommentSide::Right => (&comparison.change.new_path, &comparison.text.right),
        };
        let path = path
            .as_deref()
            .ok_or("Missing review file path")?
            .to_owned();
        if !snapshot
            .as_ref()
            .is_some_and(|text| text.lines().nth(event.line as usize).is_some())
        {
            return Err(tr(
                "Select a line in the reviewed file",
                "请选择评审文件中的一行",
            )
            .into());
        }
        let publish = tr("Publish line comment", "发布行内评论");
        let draft = tr("Save line comment as draft", "将行内评论保存为草稿");
        let options = [
            openidea_plugin::PickItem::new("publish", publish),
            openidea_plugin::PickItem::new("draft", draft),
        ];
        let (publication, title) = match host::pick(tr("Line comment", "行内评论"), &options)
            .map_err(|e| e.to_string())?
            .as_deref()
        {
            Some("publish") => (Publication::Publish, publish),
            Some("draft") => (Publication::Draft, draft),
            _ => return Ok(false),
        };
        let prompt = format!("{} · !{} · {path}:{line}", title, self.mr.local_id);
        if let Some(content) = host::input_multiline(&prompt, None).map_err(|e| e.to_string())? {
            let patch = match event.side {
                CommentSide::Left => &self.pair.left,
                CommentSide::Right => &self.pair.right,
            };
            api.post_comment(
                &self.mr,
                CommentAnchor {
                    patch: &patch.patch_set_biz_id,
                    file: Some((
                        &path,
                        line,
                        &self.pair.left.patch_set_biz_id,
                        &self.pair.right.patch_set_biz_id,
                    )),
                    parent: None,
                },
                &content,
                publication,
            )?;
            if publication == Publication::Draft {
                host::notify(
                    NotificationLevel::Info,
                    "Codeup",
                    tr(
                        "Draft saved. Select it when reviewing.",
                        "草稿已保存，可在评审时勾选提交。",
                    ),
                );
                return Ok(false);
            }
            self.record_comment();
            host::notify(
                NotificationLevel::Info,
                "Codeup",
                tr("Comment published", "评论已发布"),
            );
            return Ok(true);
        }
        Ok(false)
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

    fn discuss(&mut self, api: &Api, action: &str) -> ResultOf<bool> {
        let Some(comment) = self.selected_comment() else {
            return Err(tr("Select a discussion first", "请先选择一条讨论").into());
        };
        let message = match action {
            "resolve" | "reopen" => {
                let resolved = action == "resolve";
                if comment.resolved != Some(!resolved) {
                    return Err(crate::actions::stale());
                }
                api.edit_comment(
                    &self.mr,
                    &comment.key().ok_or_else(crate::actions::stale)?,
                    false,
                    &crate::api::CommentEdit::Resolve { resolved },
                )?;
                if resolved {
                    tr("Discussion resolved", "讨论已解决")
                } else {
                    tr("Discussion reopened", "讨论已重新打开")
                }
            }
            "reply" => {
                let anchor = comment.reply_anchor()?;
                let Some(content) = host::input_multiline(tr("Publish reply", "发布回复"), None)
                    .map_err(|e| e.to_string())?
                else {
                    return Ok(false);
                };
                api.post_comment(&self.mr, anchor, &content, Publication::Publish)?;
                tr("Reply published", "回复已发布")
            }
            _ => return Err(crate::actions::stale()),
        };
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
        self.selected_thread = None;
        let Mode::Comments(d) = &mut self.mode else {
            unreachable!()
        };
        if let Ok(comments) = api.comments(&self.mr, d.unresolved) {
            *d = Discussion::new(comments, d.unresolved, &self.files, &self.pair);
            host::notify(NotificationLevel::Info, "Codeup", message);
        } else {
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
        Ok(true)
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
