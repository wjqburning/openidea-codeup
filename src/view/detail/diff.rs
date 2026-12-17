//! A Diff can outlive its editor. Bind each event to the exact editor lifetime,
//! revision and file snapshot, independently of the foreground tab and tree.
use super::*;
use crate::actions::{current_request, require_latest, same_pair, stale};
use openidea_plugin::{
    DiffReview, DiffReviewAction, DiffReviewEvent, ReviewComment, ReviewSide, ReviewThread,
};

fn position(c: &Comment, pair: &Pair, change: &Change) -> Option<(ReviewSide, u32)> {
    let left = &pair.left.patch_set_biz_id;
    let right = &pair.right.patch_set_biz_id;
    if c.from_patchset_biz_id.as_ref().is_some_and(|v| v != left)
        || c.to_patchset_biz_id.as_ref().is_some_and(|v| v != right)
    {
        return None;
    }
    let patch = &c.patch.as_ref()?.patch_set_biz_id;
    let (side, path) = if patch == left && !change.new_file {
        (ReviewSide::Left, change.old_path.as_deref()?)
    } else if patch == right && !change.deleted_file {
        (ReviewSide::Right, change.new_path.as_deref()?)
    } else {
        return None;
    };
    let actual = c.path.as_deref()?;
    if actual.strip_prefix('/').unwrap_or(actual) != path {
        return None;
    }
    let line = u32::try_from(c.line_number?).ok()?.checked_sub(1)?;
    Some((side, line))
}

fn message(c: &Comment) -> ReviewComment {
    ReviewComment {
        author: c.author.name.clone(),
        body: c.plain_text(),
        date: c.comment_time.clone().unwrap_or_else(|| "—".into()),
    }
}

impl ReviewState {
    pub(in crate::view) fn selected_position(&self) -> Option<(usize, ReviewSide, u32)> {
        let Mode::Comments(discussion) = &self.mode else {
            return None;
        };
        let (_, thread) = discussion.thread(self.selected_thread.as_deref()?)?;
        let index = thread.file?;
        let (side, line) = position(
            &discussion.comments[thread.index],
            &self.pair,
            &self.files.changes[index],
        )?;
        Some((index, side, line))
    }

    pub(in crate::view) fn open_comment_line(&mut self, api: &Api) -> ResultOf<()> {
        let (index, side, line) = self.selected_position().ok_or_else(stale)?;
        let (diff, path) = self.comparison_at(api, index)?.into_diff();
        host::open_file_diff_at(&diff, Some(path), line, side).map_err(|e| e.to_string())
    }

    fn writable(&self, api: &Api) -> bool {
        !api.demo()
            && self.mr.active()
            && self.pair.range().review_bases.is_some()
            && Pair::latest(&self.patches).is_ok_and(|latest| same_pair(&latest, &self.pair))
    }

    fn snapshot(&self, api: &Api, index: usize, comments: &[Comment]) -> ResultOf<DiffReview> {
        let change = &self.files.changes[index];
        let text = self.file_text(index)?;
        let can_comment = self.writable(api);
        let lines = [text.left.as_deref(), text.right.as_deref()]
            .map(|s| s.map_or(0, |s| s.lines().count()));
        let threads = comments
            .iter()
            .filter_map(|c| {
                let (side, line) = position(c, &self.pair, change)?;
                if line as usize >= lines[usize::from(side == ReviewSide::Right)] {
                    return None;
                }
                Some(ReviewThread {
                    id: c.key()?,
                    side,
                    start: line,
                    end: line,
                    resolved: c.resolved == Some(true),
                    can_reply: can_comment && c.reply_anchor().is_ok(),
                    can_resolve: can_comment && c.resolved.is_some(),
                    comments: std::iter::once(c)
                        .chain(c.child_comments_list.iter().flatten())
                        .map(message)
                        .collect(),
                })
            })
            .collect();
        Ok(DiffReview {
            can_comment,
            threads,
        })
    }

    fn file_text(&self, index: usize) -> ResultOf<&TextPair> {
        self.cache
            .as_ref()
            .filter(|(key, _)| key == &self.files.keys[index])
            .map(|(_, text)| text)
            .ok_or_else(stale)
    }

    pub(in crate::view) fn line_anchor(
        &self,
        index: usize,
        side: ReviewSide,
        line: u32,
    ) -> ResultOf<CommentAnchor<'_>> {
        let change = &self.files.changes[index];
        let text = self.file_text(index)?;
        let left = &self.pair.left.patch_set_biz_id;
        let right = &self.pair.right.patch_set_biz_id;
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

    pub(super) fn open_review(
        &mut self,
        api: &Api,
        session: u64,
        revision: u32,
        row: &str,
    ) -> ResultOf<bool> {
        if matches!(self.mode, Mode::Commit(..)) || self.pair.range().review_bases.is_none() {
            return Ok(false);
        }
        let index = self.index(row).ok_or_else(stale)?;
        let (diff, path) = self.comparison_at(api, index)?.into_diff();
        let path = path.to_owned();
        let key = format!("{session}:{revision}:{}", self.files.keys[index]);
        let result = api
            .inline_comments(&self.mr)
            .and_then(|comments| self.snapshot(api, index, &comments))
            .and_then(|review| {
                host::open_review_diff(&diff, &key, &path, &review).map_err(|e| e.to_string())
            });
        if let Err(error) = result {
            host::notify(
                NotificationLevel::Warning,
                "Codeup",
                &format!(
                    "{} · {error}",
                    tr(
                        "Discussions unavailable. Opening a read-only Diff.",
                        "无法加载讨论，已改用只读差异页。"
                    )
                ),
            );
            return Ok(false);
        }
        Ok(true)
    }

    fn write_diff(&mut self, api: &Api, index: usize, action: &DiffReviewAction) -> ResultOf<()> {
        if !self.writable(api) {
            return Err(stale());
        }
        if let DiffReviewAction::Comment { start, end, .. } = action
            && start != end
        {
            return Err(tr(
                "Select a single line for a Codeup comment",
                "云效行内评论只支持单行，请选择一行",
            )
            .into());
        }
        let live = current_request(api, &self.mr)?;
        require_latest(api, &live, &self.pair)?;
        self.comparison_at(api, index)?;
        match action {
            DiffReviewAction::Comment {
                side, start, body, ..
            } => {
                let anchor = self.line_anchor(index, *side, *start)?;
                api.post_comment(&self.mr, anchor, body, Publication::Publish)
            }
            DiffReviewAction::Reply { thread, .. }
            | DiffReviewAction::SetResolved { thread, .. } => {
                let comments = api.inline_comments(&self.mr)?;
                let c = comments
                    .iter()
                    .find(|c| {
                        c.key().as_ref() == Some(thread)
                            && position(c, &self.pair, &self.files.changes[index]).is_some()
                    })
                    .ok_or_else(stale)?;
                match action {
                    DiffReviewAction::Reply { body, .. } => {
                        api.post_comment(&self.mr, c.reply_anchor()?, body, Publication::Publish)
                    }
                    DiffReviewAction::SetResolved { resolved, .. }
                        if c.resolved == Some(!resolved) =>
                    {
                        api.set_resolved(
                            &self.mr,
                            c.comment_biz_id.as_deref().ok_or_else(stale)?,
                            &c.content,
                            *resolved,
                        )
                    }
                    _ => Err(stale()),
                }
            }
        }
    }

    fn refresh_diff(&mut self, api: &Api, index: usize) -> ResultOf<DiffReview> {
        self.refresh_counts(api);
        if let Mode::Comments(discussion) = &self.mode {
            let unresolved = discussion.unresolved;
            let mut comments = api.comments(&self.mr, false)?;
            let snapshot = self.snapshot(api, index, &comments)?;
            if unresolved {
                comments.retain(|c| c.resolved != Some(true));
            }
            self.selected_thread = None;
            self.mode = Mode::Comments(Discussion::new(
                comments,
                unresolved,
                &self.files,
                &self.pair,
            ));
            Ok(snapshot)
        } else {
            self.snapshot(api, index, &api.inline_comments(&self.mr)?)
        }
    }
}

fn apply(event: &DiffReviewEvent) -> ResultOf<DiffReview> {
    let mut parts = event.key.splitn(3, ':');
    let session = parts
        .next()
        .and_then(|s| s.parse::<u64>().ok())
        .ok_or_else(stale)?;
    let revision = parts
        .next()
        .and_then(|s| s.parse::<u32>().ok())
        .ok_or_else(stale)?;
    let file = parts.next().ok_or_else(stale)?;
    let editor = EDITORS
        .with(|tabs| {
            tabs.borrow()
                .values()
                .flatten()
                .find(|e| e.borrow().diff_session == session)
                .cloned()
        })
        .ok_or_else(stale)?;
    let editor = &mut *editor.borrow_mut();
    let review = editor.review.as_mut().ok_or_else(stale)?;
    if editor.revision != revision || matches!(review.mode, Mode::Commit(..)) {
        return Err(stale());
    }
    let index = review
        .files
        .keys
        .iter()
        .position(|k| k == file)
        .ok_or_else(stale)?;
    if review.files.changes[index].name() != event.path {
        return Err(stale());
    }
    review.write_diff(&editor.api, index, &event.action)?;
    // A successful POST must not look retryable if the follow-up read fails.
    let result = review
        .refresh_diff(&editor.api, index)
        .unwrap_or_else(|err| {
            host::notify(
                NotificationLevel::Warning,
                "Codeup",
                &format!(
                    "{} · {err}",
                    tr(
                        "Discussion saved. Reopen the Diff to refresh.",
                        "讨论已保存，请重新打开差异页刷新。"
                    )
                ),
            );
            DiffReview {
                can_comment: false,
                threads: vec![],
            }
        });
    editor.discussion_changed();
    Ok(result)
}

pub(crate) fn diff_action(event: DiffReviewEvent) {
    let result = apply(&event).map_err(|error| {
        let text = error.replace(char::is_control, " ");
        if text.trim().is_empty() {
            tr("Codeup review failed", "云效评审失败").into()
        } else {
            text.trim().chars().take(512).collect::<String>()
        }
    });
    if let Err(error) =
        host::reply_diff_review(&event.request_id, result.as_ref().map_err(String::as_str))
    {
        host::notify(NotificationLevel::Warning, "Codeup", &error.to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_message_keeps_visible_text_and_code() {
        let comment: Comment = serde_json::from_value(json!({
            "author":{"name":"Alex"},
            "content":"**Review** [this](https://example.com) and `a*b`\n- [x] *Done*\n- ![alt](image.png)"
        })).unwrap();
        assert_eq!(
            message(&comment).body,
            "Review this and a*b\n• [x] Done\n• alt"
        );
    }

    #[test]
    fn coordinates_follow_original_sides_across_renames_and_deletions() {
        let _host = openidea_plugin::mock::MockHost::install();
        let api = Api::sample().unwrap();
        let mr: Mr =
            serde_json::from_value(crate::sample::response("/changeRequests/41", None).unwrap())
                .unwrap();
        let pair = Pair::latest(&api.patches(&mr).unwrap()).unwrap();
        let mut comment = api.inline_comments(&mr).unwrap().remove(0);
        let mut change: Change = serde_json::from_value(json!({
            "oldPath":"before.ts","newPath":"src/cart/price.ts","newFile":false,
            "deletedFile":false,"renamedFile":true,"isBinary":false
        }))
        .unwrap();
        assert_eq!(
            position(&comment, &pair, &change),
            Some((ReviewSide::Right, 1))
        );
        comment.patch.as_mut().unwrap().patch_set_biz_id = pair.left.patch_set_biz_id.clone();
        assert_eq!(position(&comment, &pair, &change), None);
        comment.path = Some("/before.ts".into());
        assert_eq!(
            position(&comment, &pair, &change),
            Some((ReviewSide::Left, 1))
        );
        change.deleted_file = true;
        change.new_path = None;
        assert_eq!(
            position(&comment, &pair, &change),
            Some((ReviewSide::Left, 1))
        );
        comment.to_patchset_biz_id = Some("old".into());
        assert_eq!(position(&comment, &pair, &change), None);
        comment.to_patchset_biz_id = Some(pair.right.patch_set_biz_id.clone());
        comment.line_number = Some(0);
        assert_eq!(position(&comment, &pair, &change), None);
    }
}
