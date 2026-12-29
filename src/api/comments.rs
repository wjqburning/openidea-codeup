//! Discussion writes are scoped to the selected MR, never to a URL supplied by the tab.
use super::{Api, Comment, CommentAnchor, Mr, ResultOf, decode, enc, not_found, tr};
use crate::actions::stale;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashSet;

#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Publication {
    Publish,
    Draft,
}

#[derive(Deserialize)]
#[serde(tag = "operation", rename_all = "camelCase")]
pub(crate) enum CommentEdit {
    Edit { content: String },
    Delete,
    Resolve { resolved: bool },
}

impl<'a> CommentAnchor<'a> {
    pub(crate) fn inline(
        pair: &'a crate::model::Pair,
        change: &'a crate::model::Change,
        text: &crate::model::TextPair,
        side: openidea_plugin::ReviewSide,
        line: u32,
    ) -> ResultOf<Self> {
        use openidea_plugin::ReviewSide;
        let left = &pair.left.patch_set_biz_id;
        let right = &pair.right.patch_set_biz_id;
        let (path, snapshot, patch) = match side {
            ReviewSide::Left => (&change.old_path, &text.left, left),
            ReviewSide::Right => (&change.new_path, &text.right, right),
        };
        let path = path.as_deref().ok_or_else(stale)?;
        if !snapshot
            .as_ref()
            .is_some_and(|s| s.lines().nth(line as usize).is_some())
        {
            return Err(tr(
                "Select a line in the reviewed file",
                "请选择评审文件中的一行",
            )
            .into());
        }
        Ok(CommentAnchor {
            patch,
            file: Some((path, line.checked_add(1).ok_or_else(stale)?, left, right)),
            parent: None,
        })
    }
}

impl Comment {
    // The tab must not overwrite a different revision of a comment it displayed.
    pub(crate) fn key(&self) -> Option<String> {
        let id = self.comment_biz_id.as_deref().filter(|s| !s.is_empty())?;
        let value = json!([
            id,
            self.state,
            self.author.user_id,
            self.content,
            self.resolved,
            self.last_edit_time,
            self.last_resolved_status_change_time,
            self.from_patchset_biz_id,
            self.to_patchset_biz_id,
            self.path,
            self.line_number,
            self.patch.as_ref().map(|p| &p.patch_set_biz_id)
        ]);
        Some(format!("{:x}", Sha256::digest(value.to_string())))
    }
    pub(crate) fn owned_by(&self, uid: &str) -> bool {
        !uid.is_empty() && self.author.user_id.as_deref() == Some(uid)
    }
}

pub(crate) fn text(value: &str) -> ResultOf<&str> {
    let content = value.trim();
    if content.is_empty() || content.chars().count() > super::MAX_COMMENT_CHARS {
        return Err(tr("Enter 1 to 65,535 characters", "请输入 1 到 65,535 个字符").into());
    }
    Ok(content)
}

impl Api {
    const DISCUSSIONS: [&str; 2] = ["INLINE_COMMENT", "GLOBAL_COMMENT"];

    async fn discussion_page(
        &self,
        io: &crate::reads::Read,
        m: &Mr,
        state: &str,
        kind: &str,
        resolved: bool,
    ) -> ResultOf<Vec<Comment>> {
        let url = format!("{}/{}/comments/list", self.root(), Self::mr(m));
        let body = json!({"state":state,"comment_type":kind,"resolved":resolved}).to_string();
        self.read(io, &url, Some(&body)).await
    }

    fn discussion_pages<'a>(
        kinds: &'a [&'a str],
        unresolved: bool,
    ) -> impl Iterator<Item = (&'a str, bool)> {
        // Without a comment type Codeup can return only the global discussion.
        kinds.iter().flat_map(move |&kind| {
            [false, true]
                .into_iter()
                .take(if unresolved { 1 } else { 2 })
                .map(move |resolved| (kind, resolved))
        })
    }

    pub(crate) async fn unresolved_lines(
        &self,
        io: &crate::reads::Read,
        m: &Mr,
    ) -> ResultOf<Vec<Comment>> {
        let [inline, _] = Self::DISCUSSIONS;
        let mut rows = self.discussion_page(io, m, "OPENED", inline, false).await?;
        Self::retain_published(&mut rows);
        Ok(rows)
    }

    pub(crate) async fn read_discussion(
        &self,
        io: &crate::reads::Read,
        m: &Mr,
        unresolved: bool,
    ) -> ResultOf<Vec<Comment>> {
        use crate::reads::join;
        let task = if self.demo() {
            None
        } else {
            io.task(tr("Load Codeup discussions", "加载云效讨论"))?
        };
        let done = std::cell::Cell::new(0);
        let page = async |kind, resolved| {
            let rows = self
                .discussion_page(io, m, "OPENED", kind, resolved)
                .await?;
            if let Some(task) = &task {
                if task.is_cancelled() {
                    return Err(tr("Discussion loading cancelled", "已取消加载讨论").into());
                }
                done.set(done.get() + 1);
                task.report(done.get(), Some(if unresolved { 2 } else { 4 }), None);
            }
            Ok(rows)
        };
        let group = async |kind| {
            if unresolved {
                return page(kind, false).await;
            }
            let (mut open, resolved) = join(page(kind, false), page(kind, true)).await?;
            open.extend(resolved);
            Ok(open)
        };
        let [inline, global] = Self::DISCUSSIONS;
        let (mut rows, rest) = join(group(inline), group(global)).await?;
        rows.extend(rest);
        Self::retain_published(&mut rows);
        Ok(rows)
    }

    fn discussion_rows(&self, m: &Mr, unresolved: bool, kinds: &[&str]) -> ResultOf<Vec<Comment>> {
        let task = (!self.demo()).then(|| {
            openidea_plugin::host::begin_task(tr("Load Codeup discussions", "加载云效讨论"), true)
        });
        let pages: Vec<_> = Self::discussion_pages(kinds, unresolved).collect();
        let total = pages.len() as u32;
        let mut rows = Vec::new();
        for (index, (kind, resolved)) in pages.into_iter().enumerate() {
            if task.as_ref().is_some_and(|t| t.is_cancelled()) {
                return Err(tr("Discussion loading cancelled", "已取消加载讨论").into());
            }
            rows.extend(crate::reads::immediate(self.discussion_page(
                &crate::reads::Read::Inline,
                m,
                "OPENED",
                kind,
                resolved,
            ))?);
            if let Some(task) = &task {
                task.report(index as u32 + 1, Some(total), None);
            }
        }
        Ok(rows)
    }

    pub(crate) fn drafts(&self, m: &Mr) -> ResultOf<Vec<Comment>> {
        crate::reads::immediate(self.read_drafts(&crate::reads::Read::Inline, m))
    }

    pub(crate) async fn read_drafts(
        &self,
        io: &crate::reads::Read,
        m: &Mr,
    ) -> ResultOf<Vec<Comment>> {
        if self.repo != m.target_project_id {
            return Err(stale());
        }
        let mut result = Vec::new();
        let mut seen = HashSet::new();
        let [inline, global] = Self::DISCUSSIONS;
        let (lines, general) = crate::reads::join(
            self.discussion_page(io, m, "DRAFT", inline, false),
            self.discussion_page(io, m, "DRAFT", global, false),
        )
        .await?;
        for mut row in lines.into_iter().chain(general) {
            if row.is_deleted || !row.owned_by(&self.uid) || row.state.as_deref() != Some("DRAFT") {
                continue;
            }
            let id = row
                .comment_biz_id
                .as_deref()
                .filter(|v| !v.is_empty())
                .ok_or_else(stale)?;
            row.child_comments_list = None;
            if seen.insert(id.to_owned()) {
                result.push(row)
            }
        }
        Ok(result)
    }

    pub(crate) fn selected_drafts(&self, m: &Mr, keys: &[String]) -> ResultOf<Vec<Comment>> {
        if keys.is_empty() {
            return Ok(Vec::new());
        }
        let mut remaining: HashSet<_> = keys.iter().collect();
        if remaining.len() != keys.len() {
            return Err(stale());
        }
        let mut selected = Vec::new();
        for c in self.drafts(m)? {
            if remaining.remove(&c.key().ok_or_else(stale)?) {
                selected.push(c);
            }
        }
        if !remaining.is_empty() {
            return Err(stale());
        }
        Ok(selected)
    }

    pub(crate) fn draft_ids(&self, m: &Mr, keys: &[String]) -> ResultOf<Vec<String>> {
        self.selected_drafts(m, keys)?
            .into_iter()
            .map(|c| c.comment_biz_id.ok_or_else(stale))
            .collect()
    }

    pub(crate) fn edit_comment(
        &self,
        m: &Mr,
        key: &str,
        draft: bool,
        edit: &CommentEdit,
    ) -> ResultOf<()> {
        if self.repo != m.target_project_id {
            return Err(stale());
        }
        let rows = if draft {
            self.drafts(m)?
        } else {
            self.comments(m, false)?
        };
        let (comment, root) = rows
            .iter()
            .flat_map(|c| {
                std::iter::once((c, true))
                    .chain(c.child_comments_list.iter().flatten().map(|v| (v, false)))
            })
            .find(|(c, _)| !c.is_deleted && c.key().as_deref() == Some(key))
            .ok_or_else(stale)?;
        let id = comment.comment_biz_id.as_deref().ok_or_else(stale)?;
        if let CommentEdit::Resolve { resolved } = edit {
            if draft || !root || comment.resolved != Some(!resolved) {
                return Err(stale());
            }
            return self.set_resolved(m, id, &comment.content, *resolved);
        }
        if !comment.owned_by(&self.uid) {
            return Err(stale());
        }
        let endpoint = comment_path(id)?;
        match edit {
            CommentEdit::Edit { content } => {
                let content = text(content)?;
                if content == comment.content
                    || comment.rich_text().is_some_and(|s| s.trim() == content)
                {
                    return Err(tr("No changes", "评论内容没有变化").into());
                }
                self.write(m, "PUT", &endpoint, json!({"content":content}))
            }
            CommentEdit::Delete => self.write(m, "DELETE", &endpoint, Value::Null),
            CommentEdit::Resolve { .. } => unreachable!(),
        }
    }
    pub fn comments(&self, m: &Mr, unresolved: bool) -> ResultOf<Vec<Comment>> {
        self.published_comments(m, unresolved, &Self::DISCUSSIONS)
    }

    pub(crate) fn inline_comments(&self, m: &Mr) -> ResultOf<Vec<Comment>> {
        self.published_comments(m, false, &["INLINE_COMMENT"])
    }

    fn published_comments(
        &self,
        m: &Mr,
        unresolved: bool,
        kinds: &[&str],
    ) -> ResultOf<Vec<Comment>> {
        let mut rows = self.discussion_rows(m, unresolved, kinds)?;
        Self::retain_published(&mut rows);
        Ok(rows)
    }

    fn retain_published(rows: &mut Vec<Comment>) {
        fn published(c: &mut Comment) -> bool {
            if c.is_deleted || c.state.as_deref() == Some("DRAFT") {
                return false;
            }
            if let Some(children) = &mut c.child_comments_list {
                children.retain_mut(published)
            }
            true
        }
        rows.retain_mut(published);
        // Resolving a thread between the two reads can put it in both
        // responses. Use the latest recorded transition for that identity.
        let time = |value: &Option<String>| {
            value
                .as_deref()
                .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        };
        rows.sort_by_cached_key(|c| {
            std::cmp::Reverse(
                time(&c.last_resolved_status_change_time).max(time(&c.last_edit_time)),
            )
        });
        let mut seen = HashSet::new();
        rows.retain(|c| {
            c.comment_biz_id
                .as_ref()
                .is_none_or(|id| id.is_empty() || seen.insert(id.clone()))
        });
        rows.sort_by_cached_key(|c| time(&c.comment_time));
    }

    fn write(&self, m: &Mr, method: &str, endpoint: &str, body: Value) -> ResultOf<()> {
        if self.repo != m.target_project_id {
            return Err(stale());
        }
        let _task = self.task(tr("Update Codeup discussion", "更新云效讨论"));
        let url = format!("{}/{}/{endpoint}", self.root(), Self::mr(m));
        let response = self.send_write(&url, method, &body.to_string())?;
        if response.status == 204 {
            return Ok(());
        }
        let reply: Value = decode(response, true)?.ok_or_else(not_found)?;
        if reply == false || reply["result"] == false || reply["success"] == false {
            return Err(tr("Codeup rejected the review action", "云效未接受此评审操作").into());
        }
        if reply == true
            || reply["result"] == true
            || reply["success"] == true
            || (method == "POST"
                && reply["comment_biz_id"]
                    .as_str()
                    .is_some_and(|v| !v.is_empty()))
        {
            return Ok(());
        }
        Err(tr(
            "Result unknown. Check Codeup before retrying.",
            "操作结果未确认，请先在云效核对，避免重复提交。",
        )
        .into())
    }

    pub fn post_comment(
        &self,
        m: &Mr,
        anchor: CommentAnchor<'_>,
        content: &str,
        publication: Publication,
    ) -> ResultOf<()> {
        let content = text(content)?;
        if self.repo != m.target_project_id {
            return Err(stale());
        }
        let mut body = serde_json::json!({
            "comment_type": if anchor.file.is_some() { "INLINE_COMMENT" } else { "GLOBAL_COMMENT" },
            "content": content,
            "draft": publication==Publication::Draft,
            "resolved": false,
            "patchset_biz_id": anchor.patch,
        });
        if let Some((path, line, from, to)) = anchor.file {
            body["file_path"] = serde_json::json!(path);
            body["line_number"] = serde_json::json!(line);
            body["from_patchset_biz_id"] = serde_json::json!(from);
            body["to_patchset_biz_id"] = serde_json::json!(to);
        }
        if let Some(parent) = anchor.parent {
            body["parent_comment_biz_id"] = serde_json::json!(parent);
        }
        self.write(m, "POST", "comments", body)
    }

    pub(crate) fn set_resolved(
        &self,
        m: &Mr,
        id: &str,
        content: &str,
        resolved: bool,
    ) -> ResultOf<()> {
        // Codeup rejects a status-only PUT. Echo the revision-checked text verbatim,
        // including whitespace that can change Markdown rendering.
        self.write(
            m,
            "PUT",
            &comment_path(id)?,
            json!({"content":content,"resolved":resolved}),
        )
    }
}
fn comment_path(id: &str) -> ResultOf<String> {
    if matches!(id, "" | "." | "..") {
        return Err(stale());
    }
    Ok(format!("comments/{}", enc(id)))
}
