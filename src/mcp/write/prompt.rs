//! Native confirmation text and approval checks for MCP writes.
use super::*;

impl Write {
    fn title(&self) -> &'static str {
        use Write::*;
        match self {
            DraftUpdate { .. } => tr("Edit private draft", "修改私有草稿"),
            DraftDelete { .. } => tr("Delete private draft", "删除私有草稿"),
            CommentCreate(..) => tr("Publish comment", "发布评论"),
            CommentReply { .. } => tr("Publish reply", "发布回复"),
            ThreadResolve { .. } => tr("Resolve discussion", "解决讨论"),
            ThreadReopen { .. } => tr("Reopen discussion", "重新打开讨论"),
            LabelCreate { .. } => tr("Create repository label", "创建仓库类标"),
            DraftPublish { .. } => tr(
                "Publish selected drafts without voting",
                "仅公开所选草稿，不提交评审结论",
            ),
            WipSet { wip: true, .. } => tr("Mark as WIP", "标记为开发中"),
            WipSet { .. } => tr("Remove WIP", "取消开发中"),
            SubscriberSet { .. } => tr("Replace all subscribers", "替换全部订阅人"),
            WorkItemLink { .. } => tr("Link work item", "关联工作项"),
            WorkItemUnlink { .. } => tr("Unlink work item", "取消关联工作项"),
            Create(..) => tr("Create merge request", "新建合并请求"),
            Update { .. } => tr("Edit merge request", "修改合并请求"),
            ReviewerSet { .. } => tr("Replace all reviewers", "替换全部评审人"),
            LabelAttach { .. } => tr("Attach labels", "关联类标"),
            Review {
                opinion: Opinion::Pass,
                ..
            } => tr("Approve review", "通过评审"),
            Review { .. } => tr("Request changes", "评审不通过"),
            Close { .. } => tr("Close merge request", "关闭合并请求"),
            Reopen { .. } => tr("Reopen merge request", "重新打开合并请求"),
            Merge { .. } => tr("Merge and keep source branch", "合并并保留源分支"),
        }
    }

    pub(super) fn approve(
        &self,
        ctx: &Invocation,
        api: &Api,
        summary: &str,
        started: Instant,
    ) -> ResultOf<bool> {
        if started.elapsed().as_secs() >= 120 {
            return Err(stale());
        }
        use Write::*;
        let args = match self {
            LabelCreate {
                name,
                color,
                description,
            } => format!("{name:?} {color}\n{description:?}"),
            CommentCreate(m) => m.preview(),
            CommentReply { content, .. } | DraftUpdate { content, .. } => format!("→ {content:?}"),
            Update {
                title, description, ..
            } => {
                let mut lines = vec![];
                if let Some(t) = title {
                    lines.push(format!("{} {t:?}", tr("New title", "新标题")))
                }
                if let Some(d) = description {
                    lines.push(format!("{} {d:?}", tr("New description", "新描述")))
                }
                lines.join("\n")
            }
            SubscriberSet { subscriber_ids, .. } if subscriber_ids.is_empty() => {
                tr("Remove all subscribers", "移除全部订阅人").to_owned()
            }
            SubscriberSet { subscriber_ids, .. } => format!(
                "{} {}",
                tr("Final subscriber count", "最终订阅人数"),
                subscriber_ids.len()
            ),
            ReviewerSet { reviewer_ids, .. } if reviewer_ids.is_empty() => {
                tr("Remove all reviewers", "移除全部评审人").to_owned()
            }
            ReviewerSet { reviewer_ids, .. } => format!(
                "{} {}",
                tr("Final reviewer count", "最终评审人数"),
                reviewer_ids.len()
            ),
            Merge {
                strategy, message, ..
            } => format!("{} · {message:?}", json!(strategy)),
            Review { comment, .. } => format!("{comment:?}"),
            _ => String::new(),
        };
        let body = format!("{}  (#{})\n{}\n{}", api.remote, api.repo, summary, args);
        // Never let the native dialog silently clip any part of the requested write.
        if body.len() > 16 * 1024
            || body.contains([
                '\u{202a}', '\u{202b}', '\u{202c}', '\u{202d}', '\u{202e}', '\u{2066}', '\u{2067}',
                '\u{2068}', '\u{2069}',
            ])
        {
            return Err("Cannot display the full request safely. Use the IDE editor.".into());
        }
        if !host::confirm(&format!("Codeup MCP · {}", self.title()), &body)
            .map_err(|e| e.to_string())?
        {
            return Ok(false);
        }
        let mut ws = Workspace::discover(ctx)?;
        if let Some(checkout) = api.checkout_id() {
            ws.select(checkout)?
        }
        let Some(Project::Connected { repo, checkout }) = ws.project(ctx)? else {
            return Err(stale());
        };
        if started.elapsed().as_secs() >= 120 || api.remote != repo || api.checkout != checkout {
            return Err(stale());
        }
        Ok(true)
    }
}

pub(super) fn describe_comment(summary: &mut String, row: &Comment) {
    summary.push_str(&format!("\n{:?}", row.author.name));
    if let Some(path) = &row.path {
        summary.push_str(&format!(" · {path:?}"));
        if let Some(line) = row.line_number {
            summary.push_str(&format!(":{line}"));
        }
        if let Some(p) = &row.patch {
            summary.push_str(&format!(" · v{} ({:?})", p.version_no, p.patch_set_biz_id));
        }
    }
    summary.push_str(&format!("\n{:?}", row.content));
}
