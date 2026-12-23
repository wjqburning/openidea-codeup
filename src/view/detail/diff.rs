//! A Diff can outlive its editor. Bind each event to the exact editor lifetime,
//! revision and file snapshot, independently of the foreground tab and tree.
use super::*;
use crate::actions::{current_request, require_latest, same_pair, stale};
use openidea_plugin::{
    DiffReview, DiffReviewAction, DiffReviewEvent, ReviewComment, ReviewSide, ReviewThread,
};

pub(super) fn position(c: &Comment, pair: &Pair, change: &Change) -> Option<(ReviewSide, u32)> {
    let left = &pair.left.patch_set_biz_id;
    let right = &pair.right.patch_set_biz_id;
    let anchor = c.display_anchor(pair)?;
    let patch = anchor.patch?;
    let (side, path) = if patch == left && !change.new_file {
        (ReviewSide::Left, change.old_path.as_deref()?)
    } else if patch == right && !change.deleted_file {
        (ReviewSide::Right, change.new_path.as_deref()?)
    } else {
        return None;
    };
    if anchor.path != path {
        return None;
    }
    let line = u32::try_from(anchor.line?).ok()?.checked_sub(1)?;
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
        self.thread_position(self.selected_thread.as_deref()?)
    }

    fn thread_position(&self, key: &str) -> Option<(usize, ReviewSide, u32)> {
        let Mode::Comments(discussion) = &self.mode else {
            return None;
        };
        let (_, thread) = discussion.thread(key)?;
        let index = thread.file?;
        let (side, line) = position(
            &discussion.comments[thread.index],
            &self.pair,
            &self.files.as_ref()?.changes[index],
        )?;
        Some((index, side, line))
    }

    pub(in crate::view) fn open_comment_line(
        &mut self,
        api: &Api,
        session: u64,
        revision: u32,
    ) -> ResultOf<()> {
        let anchor = self.selected_position().ok_or_else(stale)?;
        self.open_thread_at(api, session, revision, anchor)
    }

    pub(super) fn open_thread_at(
        &mut self,
        api: &Api,
        session: u64,
        revision: u32,
        (index, side, line): (usize, ReviewSide, u32),
    ) -> ResultOf<()> {
        if self.pair.range().review_bases.is_some()
            && self.open_review_at(api, session, revision, index, Some((line, side)))?
        {
            return Ok(());
        }
        let (diff, path) = self.comparison_at(api, index)?.into_diff();
        host::open_file_diff_at(&diff, Some(path), line, side).map_err(|e| e.to_string())
    }

    pub(in crate::view) fn writable(&self, api: &Api) -> bool {
        !api.demo()
            && self.mr.active()
            && self.pair.range().review_bases.is_some()
            && Pair::latest(&self.patches).is_ok_and(|latest| same_pair(&latest, &self.pair))
    }

    // The embedded native preview supplies a file key but no caret. Keep the
    // snippets bound to the currently displayed comparison without a network read.
    pub(in crate::view) fn comment_preview(
        &self,
        api: &Api,
        row: &str,
        number: u32,
    ) -> ResultOf<Value> {
        if !matches!(self.mode, Mode::Files) || !self.writable(api) {
            return Err(stale());
        }
        let index = self.index(row).ok_or_else(stale)?;
        let text = self.file_text(index)?;
        let path = self.files.as_ref().ok_or_else(stale)?.changes[index].name();
        let line = number.checked_sub(1).ok_or_else(stale)? as usize;
        let snippet = |side: Option<&str>| {
            side?
                .lines()
                .nth(line)
                .map(|s| s.trim().chars().take(120).collect::<String>())
        };
        Ok(
            json!({"path":path,"left":snippet(text.left.as_deref()),"right":snippet(text.right.as_deref())}),
        )
    }

    fn snapshot(&self, api: &Api, index: usize, comments: &[Comment]) -> ResultOf<DiffReview> {
        let change = &self.files.as_ref().ok_or_else(stale)?.changes[index];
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
        let files = self.files.as_ref().ok_or_else(stale)?;
        files.active_preview(index)
    }

    pub(in crate::view) fn line_anchor(
        &self,
        index: usize,
        side: ReviewSide,
        line: u32,
    ) -> ResultOf<CommentAnchor<'_>> {
        let change = &self.files.as_ref().ok_or_else(stale)?.changes[index];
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
        // Keyboard activation can precede the selection event for another thread.
        if let Some(anchor) = self.thread_position(row) {
            self.open_thread_at(api, session, revision, anchor)?;
            return Ok(true);
        }
        if matches!(self.mode, Mode::Commit(..)) || self.pair.range().review_bases.is_none() {
            return Ok(false);
        }
        let index = self.index(row).ok_or_else(stale)?;
        self.open_review_at(api, session, revision, index, None)
    }

    fn open_review_at(
        &mut self,
        api: &Api,
        session: u64,
        revision: u32,
        index: usize,
        position: Option<(u32, ReviewSide)>,
    ) -> ResultOf<bool> {
        let (diff, path) = self.comparison_at(api, index)?.into_diff();
        let path = path.to_owned();
        let key = format!(
            "{}{}",
            diff_prefix(session, revision),
            self.files.as_ref().ok_or_else(stale)?.keys[index]
        );
        let result = api
            .inline_comments(&self.mr)
            .and_then(|comments| self.snapshot(api, index, &comments))
            .and_then(|review| {
                match position {
                    Some((line, side)) => {
                        host::open_review_diff_at(&diff, &key, &path, &review, line, side)
                    }
                    None => host::open_review_diff(&diff, &key, &path, &review),
                }
                .map_err(|e| e.to_string())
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
                let change = &self.files.as_ref().ok_or_else(stale)?.changes[index];
                let comments = api.inline_comments(&self.mr)?;
                let c = comments
                    .iter()
                    .find(|c| {
                        c.key().as_ref() == Some(thread)
                            && position(c, &self.pair, change).is_some()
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
        if matches!(self.mode, Mode::Comments(_)) {
            let comments = api.comments(&self.mr, false)?;
            let snapshot = self.snapshot(api, index, &comments)?;
            self.replace_discussion(comments);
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
    let files = review.files.as_ref().ok_or_else(stale)?;
    let index = files
        .keys
        .iter()
        .position(|k| k == file)
        .ok_or_else(stale)?;
    if files.changes[index].name() != event.path {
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
    fn embedded_comment_requires_current_preview_and_uses_the_selected_side() {
        let (host, api) = crate::tests::wire();
        let mr = api
            .list(&crate::model::ListQuery::default(), 1)
            .unwrap()
            .rows
            .remove(0);
        let mut review = ReviewState::new(&api, &mr).unwrap();
        review.load_tree(&api).unwrap();
        let file = review
            .files
            .as_ref()
            .unwrap()
            .rows()
            .into_iter()
            .find(|r| r.label == "price.ts")
            .unwrap();
        assert!(review.comment_preview(&api, &file.key, 1).is_err());
        let index = review.index(&file.key).unwrap();
        review.comparison_at(&api, index).unwrap();
        assert!(review.comment_preview(&api, "missing", 1).is_err());
        assert!(review.comment_preview(&api, &file.key, 0).is_err());
        let outside = review.comment_preview(&api, &file.key, u32::MAX).unwrap();
        assert!(outside["left"].is_null() && outside["right"].is_null());
        let updated = std::rc::Rc::new(std::cell::Cell::new(false));
        let changed = updated.clone();
        host.on_fetch(move |req| {
            let path = req
                .url
                .strip_prefix("https://openapi-rdc.aliyuncs.com/oapi/v1")
                .unwrap();
            let value = if path.ends_with("/comments") {
                assert_eq!(req.method, "POST");
                json!(true)
            } else if changed.get() && path.ends_with("/diffs/patches") {
                crate::sample::response("/changeRequests/41/diffs/patches", None).unwrap()
            } else {
                crate::sample::response(
                    path,
                    req.body.as_deref().map(|b| std::str::from_utf8(b).unwrap()),
                )
                .unwrap()
            };
            Ok(openidea_plugin::HttpResponse {
                status: 200,
                headers: vec![],
                body: serde_json::to_vec(&value).unwrap(),
            })
        });
        for (line, action, patch, number) in [("R2", "draft", "s2", 2), ("L1", "publish", "t1", 1)]
        {
            let side = if line.starts_with('L') {
                "left"
            } else {
                "right"
            };
            let options = review.comment_preview(&api, &file.key, number).unwrap();
            assert!(options[side].is_string());
            let command =
                serde_json::from_value(json!({"kind":"line","publication":action,"content":"Note",
                "target":{"rowKey":file.key,"comparisonKey":file.key,"side":side,"line":number-1}}))
                .unwrap();
            assert_eq!(review.apply(&api, command).unwrap(), action == "publish");
            let requests = host.requests();
            let write = requests.last().unwrap();
            assert!(write.url.ends_with("/comments"));
            let data: Value = serde_json::from_slice(write.body.as_deref().unwrap()).unwrap();
            assert_eq!(data["file_path"], "src/cart/price.ts");
            assert_eq!(data["line_number"], number);
            assert_eq!(data["patchset_biz_id"], patch);
            assert_eq!(data["draft"], action == "draft");
        }
        updated.set(true);
        let target = || LineComment {
            row_key: file.key.clone(),
            comparison_key: file.key.clone(),
            side: ReviewSide::Right,
            line: 0,
        };
        assert_eq!(
            review
                .line_comment(&api, target(), Publication::Draft, "note")
                .unwrap_err(),
            stale()
        );
        assert!(
            host.requests()
                .last()
                .unwrap()
                .url
                .ends_with("/diffs/patches")
        );

        review.compare(&api, "t1", "s1").unwrap();
        let mut model = Review::default();
        review.render(&api, &mut model);
        assert!(!model.toolbar.iter().any(|b| b.id == ADD_LINE));
        assert!(review.comment_preview(&api, &file.key, 1).is_err());
        assert!(
            review
                .line_comment(&api, target(), Publication::Draft, "note")
                .is_err()
        );
        assert_eq!(
            host.requests()
                .iter()
                .filter(|r| r.url.ends_with("/comments"))
                .count(),
            2
        );
    }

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
    fn projected_comments_follow_only_explicit_locations_and_keep_reply_coordinates() {
        let _host = openidea_plugin::mock::MockHost::install();
        let api = Api::sample().unwrap();
        let mr: Mr =
            serde_json::from_value(crate::sample::response("/changeRequests/41", None).unwrap())
                .unwrap();
        let pair = Pair::latest(&api.patches(&mr).unwrap()).unwrap();
        let change: Change = serde_json::from_value(json!({
            "oldPath":"before.ts","newPath":"after.ts","renamedFile":true,
            "deletedFile":false,"newFile":false,"isBinary":false
        }))
        .unwrap();
        let mut c:Comment=serde_json::from_value(json!({
            "author":{"name":"Lin"},"content":"check","filePath":"before.ts","line_number":2,
            "related_patchset":{"versionNo":1,"patchSetBizId":"s1"},"out_dated":true,
            "location":{"can_located":true,"located_file_path":"/after.ts",
             "located_line_number":7,"located_patch_set_biz_id":pair.right.patch_set_biz_id},
            "expression_reply_list":[{"emoji":"👍","reply_user_list":[{"reply_user":{"name":"Sam"}}]}]
        })).unwrap();
        assert_eq!(position(&c, &pair, &change), Some((ReviewSide::Right, 6)));
        assert_eq!(c.line_number, Some(2));
        assert_eq!(
            crate::detail::comment_row(&c, "me")["reactions"][0]["names"][0],
            "Sam"
        );
        c.location.as_mut().unwrap().can_located = Some(false);
        assert_eq!(position(&c, &pair, &change), None);
        c.location.as_mut().unwrap().can_located = Some(true);
        c.location.as_mut().unwrap().located_patch_set_biz_id = Some("other".into());
        assert_eq!(position(&c, &pair, &change), None);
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
