//! Tool windows own the inbox. Each editor tab owns its comparison and preview.
mod detail;
pub(crate) mod inbox;
mod web;
use crate::{
    Codeup, ResultOf,
    api::{Api, CommentAnchor, Publication},
    creation,
    discussion::Discussion,
    model::*,
    tr,
    tree::Files,
};
pub(crate) use inbox::InboxLink;
use openidea_plugin::{ContentTab, NotificationLevel, change_review::*, host};
use serde::Deserialize;
use std::{cell::RefCell, rc::Rc};

pub struct Mounted(inbox::InboxPane);

enum ReviewKind {
    Detail(detail::Mount),
    Draft(std::rc::Weak<RefCell<creation::DraftReview>>),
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
        if let Some(message) = event.tab_message()
            && let Some(reply) = web::dispatch(view, &message.key, &message.text)?
        {
            return host::post_tab_message(view, &message.key, &reply);
        }
        match view {
            detail::TAB => detail::handle(event),
            creation::TAB => creation::handle(event, ctx),
            _ => Ok(()),
        }
    }
}

impl Guest for Codeup {
    type ReviewView = Mounted;
    fn open(view: String, ctx: &Invocation) -> Result<Option<ReviewView>, Error> {
        if view != inbox::VIEW {
            return Ok(None);
        }
        Ok(Some(ReviewView::new(Mounted(inbox::InboxPane::open(ctx)))))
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
    fn render(&self, r: &mut Review, scope: &str, api: &Api) {
        let files = self.current_files();
        r.grouping = grouping(files);
        if !api.demo() {
            if matches!(self.mode, Mode::Files) && self.pair.range().review_bases.is_some() {
                r.toolbar.push(button(
                    "add-line-comment",
                    tr("Add line comment", "添加行内评论"),
                    Some("review-comment"),
                ));
            }
            if let Some(c) = self.thread() {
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
        }
        if let Mode::Comments(d) = &self.mode {
            r.toolbar.push(button(
                "transcript",
                tr("Read full discussion", "查看完整评论和回复"),
                Some("file-text"),
            ));
            render_discussion(r, d, files, scope);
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
            "{scope} · {} {} · {left} → {right}",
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
            d.find(key).map(|(_, i)| i)
        } else {
            self.current_files().keys.iter().position(|k| k == key)
        }
    }
    fn navigate(&mut self, event: Event) -> ResultOf<()> {
        if let Mode::Comments(d) = &mut self.mode {
            match event {
                Event::Tree(ViewEvent::Expand(k)) => {
                    d.collapsed.remove(&k);
                }
                Event::Tree(ViewEvent::Collapse(k)) => {
                    d.collapsed.insert(k);
                }
                Event::ExpandAll => d.collapsed.clear(),
                Event::CollapseAll => {
                    d.collapsed = (0..d.groups.len())
                        .map(|i| format!("discussion:{i}"))
                        .collect()
                }
                Event::Locate(k) => {
                    let (g, _) = d.find(&k).ok_or("Outdated comment")?;
                    d.collapsed.remove(&format!("discussion:{g}"));
                }
                Event::SetGrouping(g) => self.files.flat = g == "flat",
                _ => return Err("Invalid discussion event".into()),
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

    fn diff(&mut self, api: &Api, key: &str) -> ResultOf<(FileDiff, String)> {
        let i = self.index(key).ok_or("Outdated comparison")?;
        let files = self.current_files();
        let file = &files.changes[i];
        let name = file.name().to_owned();
        let file_key = &files.keys[i];
        let range = if let Mode::Commit(c, _) = &self.mode {
            c.range()?
        } else {
            self.pair.range()
        };
        let (mut left, right) = self.labels();
        // A target patch identifies the selected comparison, not necessarily
        // the commit that contains the reviewed file.
        if range.review_bases.is_some()
            && !file.new_file
            && let Some(id) = &file.old_object_id
        {
            left = format!("{} · blob {:.8}", tr("Review base", "评审基准"), id);
        }
        if self.cache.as_ref().is_none_or(|(k, _)| k != file_key) {
            self.cache = Some((file_key.clone(), api.diff(&self.mr, range, file)?));
        }
        let text = &self.cache.as_ref().unwrap().1;
        let title = format!(
            "!{} · {}",
            self.mr.local_id,
            name.rsplit('/').next().unwrap_or(&name)
        );
        Ok((
            FileDiff {
                left: text.left.clone(),
                right: text.right.clone(),
                left_label: Some(left),
                right_label: Some(right),
                title: Some(title),
            },
            name,
        ))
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
                file_name: c.name().into(),
                status: change_status(c),
                comparison_key: files.keys[i].clone(),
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

fn file_event(files: &mut Files, event: Event) -> ResultOf<()> {
    match event {
        Event::Tree(ViewEvent::Expand(k)) => {
            files.collapsed.remove(&k);
        }
        Event::Tree(ViewEvent::Collapse(k)) => {
            files.collapsed.insert(k);
        }
        Event::SetGrouping(g) => files.flat = g == "flat",
        Event::ExpandAll => files.collapsed.clear(),
        Event::CollapseAll => files.collapse_all(),
        Event::Locate(k) => files.locate(&k)?,
        _ => return Err("Invalid review event".into()),
    }
    Ok(())
}

impl creation::DraftReview {
    fn diff(&mut self, key: &str) -> ResultOf<(FileDiff, String)> {
        let left = format!("{} · {}", tr("Review base", "评审基准"), self.target);
        let right = self.source.clone();
        let (change, text) = self.preview(key)?;
        let name = change.name().to_owned();
        Ok((
            FileDiff {
                left: text.left.clone(),
                right: text.right.clone(),
                left_label: Some(left),
                right_label: Some(right),
                title: Some(name.rsplit('/').next().unwrap_or(&name).into()),
            },
            name,
        ))
    }
}

impl GuestReviewView for Mounted {
    fn render(&self, _: &Invocation) -> Result<Review, Error> {
        if let Some(active) = self.0.active() {
            match active.render() {
                Ok(mut review) => {
                    // Line actions need the editor's explicit side and line number.
                    review.toolbar.retain(|b| b.id != "add-line-comment");
                    review.toolbar.insert(
                        0,
                        button(
                            "inbox",
                            tr("Back to merge requests", "返回列表"),
                            Some("arrow-left"),
                        ),
                    );
                    return Ok(review);
                }
                Err(Error::Stale) => self.0.leave_review(),
                Err(error) => return Err(error),
            }
        }
        Ok(self.0.render())
    }

    fn handle(&self, event: Event, ctx: &Invocation) -> Result<(), Error> {
        if matches!(event, Event::Other(_)) {
            return Ok(());
        }
        if let Some(active) = self.0.active() {
            if matches!(&event, Event::Tree(ViewEvent::Button(id)) if id == "inbox") {
                self.0.leave_review();
                return Ok(());
            }
            if let Event::Tree(ViewEvent::Activate(key)) = event {
                let (diff, name) = active.diff(&key)?.map_err(Error::Failed)?;
                return open_diff(
                    &Target {
                        row_key: key.clone(),
                        comparison_key: key,
                    },
                    &diff,
                    Some(&name),
                );
            }
            return active.handle(event);
        }
        self.0.handle(event, ctx)
    }

    fn read_preview(&self, target: Target, _: &Invocation) -> Result<Preview, Error> {
        if target.row_key != target.comparison_key {
            return Err(Error::Stale);
        }
        let active = self.0.active().ok_or(Error::Stale)?;
        let body = match active.diff(&target.row_key)? {
            Ok((diff, _)) => PreviewBody::Diff(diff),
            Err(e) => PreviewBody::Message(e),
        };
        Ok(Preview { target, body })
    }
}

impl ReviewKind {
    fn render(&self) -> Result<Review, Error> {
        match self {
            ReviewKind::Detail(mount) => mount.render(),
            ReviewKind::Draft(draft) => {
                let draft = draft.upgrade().ok_or(Error::Stale)?;
                let draft = draft.borrow();
                let mut review = Review {
                    rows: vec![],
                    toolbar: vec![],
                    status: Some(draft.status.clone()),
                    grouping: grouping(&draft.files),
                };
                render_files(&mut review, &draft.files);
                Ok(review)
            }
        }
    }

    fn handle(&self, event: Event) -> Result<(), Error> {
        match self {
            Self::Detail(mount) => mount.handle(event),
            Self::Draft(draft) => {
                if matches!(event, Event::Tree(ViewEvent::Select(_))) {
                    return Ok(());
                }
                let draft = draft.upgrade().ok_or(Error::Stale)?;
                file_event(&mut draft.borrow_mut().files, event).map_err(Error::Failed)
            }
        }
    }

    fn diff(&self, key: &str) -> Result<ResultOf<(FileDiff, String)>, Error> {
        match self {
            Self::Detail(mount) => mount.diff(key),
            Self::Draft(draft) => {
                let draft = draft.upgrade().ok_or(Error::Stale)?;
                let mut draft = draft.borrow_mut();
                if !draft.files.keys.iter().any(|k| k == key) {
                    return Err(Error::Stale);
                }
                Ok(draft.diff(key))
            }
        }
    }
}

openidea_plugin::change_review::export!(Codeup with_types_in openidea_plugin::change_review);

fn grouping(files: &Files) -> String {
    if files.flat { "flat" } else { "directory" }.into()
}

fn change_status(c: &Change) -> String {
    if c.new_file {
        "added"
    } else if c.deleted_file {
        "deleted"
    } else if c.renamed_file {
        "renamed"
    } else {
        "modified"
    }
    .into()
}

fn render_discussion(r: &mut Review, d: &Discussion, files: &Files, scope: &str) {
    let title = if d.unresolved {
        tr("Unresolved comments", "未解决的评论")
    } else {
        tr("All comments", "全部评论")
    };
    r.status = Some(format!("{scope} · {title} · {}", d.comments.len()));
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
            let mut text = format!("{line}{}  {state}  {}", c.author.name, c.content);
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
                    file_name: change.name().to_owned(),
                    status: change_status(change),
                    comparison_key: thread.key.clone(),
                })
            } else {
                Row::Group(item)
            });
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LineComment {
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
        if api.demo()
            || !matches!(self.mode, Mode::Files)
            || self.pair.range().review_bases.is_none()
            || event.row_key != event.comparison_key
        {
            return Err(tr(
                "Reopen the file in the merge request first",
                "请先从合并请求重新打开文件",
            )
            .into());
        }
        let index = self.index(&event.row_key).ok_or("Outdated comparison")?;
        let (diff, _) = self.diff(api, &event.row_key)?;
        let change = &self.files.changes[index];
        let (path, snapshot, patch) = match event.side {
            CommentSide::Left => (&change.old_path, diff.left, &self.pair.left),
            CommentSide::Right => (&change.new_path, diff.right, &self.pair.right),
        };
        let path = path.as_deref().ok_or("Missing review file path")?;
        let line = event.line.checked_add(1).ok_or("Invalid line")?;
        if !snapshot.is_some_and(|text| text.lines().nth(event.line as usize).is_some()) {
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
            api.post_comment(
                &self.mr,
                CommentAnchor {
                    patch: &patch.patch_set_biz_id,
                    file: Some((
                        path,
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

    fn thread(&self) -> Option<&Comment> {
        let Mode::Comments(d) = &self.mode else {
            return None;
        };
        let key = self.selected_thread.as_ref()?;
        let thread = d
            .groups
            .values()
            .flatten()
            .find(|thread| &thread.key == key)?;
        let comment = d.comments.get(thread.index)?;
        comment
            .comment_biz_id
            .as_ref()
            .filter(|id| !id.is_empty())?;
        Some(comment)
    }

    fn discuss(&mut self, api: &Api, action: &str) -> ResultOf<bool> {
        let Some(comment) = self.thread() else {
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
