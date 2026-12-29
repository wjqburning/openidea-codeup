use super::*;
use crate::{
    actions::{self, Change, Opinion, Strategy, stale},
    api::{self, CommentEdit, CreateError, Publication},
    creation::{self, Session},
    host, tr,
};

use sha2::{Digest, Sha256};
use std::time::Instant;

mod choices;
mod create;
use choices::{item, labels, people};
use create::NewRequest;

#[derive(Deserialize)]
#[serde(rename_all_fields = "camelCase", deny_unknown_fields)]
pub(super) enum Write {
    #[serde(rename = "mr_draft_update")]
    DraftUpdate {
        number: u64,
        key: String,
        content: String,
    },
    #[serde(rename = "mr_draft_delete")]
    DraftDelete { number: u64, key: String },
    #[serde(rename = "mr_comment_create")]
    CommentCreate(review::Message),
    #[serde(rename = "mr_comment_reply")]
    CommentReply {
        number: u64,
        key: String,
        content: String,
    },
    #[serde(rename = "mr_thread_resolve")]
    ThreadResolve { number: u64, key: String },
    #[serde(rename = "mr_thread_reopen")]
    ThreadReopen { number: u64, key: String },
    #[serde(rename = "mr_create")]
    Create(Box<NewRequest>),
    #[serde(rename = "repo_label_create")]
    LabelCreate {
        name: String,
        color: String,
        #[serde(default)]
        description: String,
    },
    #[serde(rename = "mr_draft_publish")]
    DraftPublish {
        number: u64,
        revision: String,
        draft_keys: Vec<String>,
    },
    #[serde(rename = "mr_wip_set")]
    WipSet {
        number: u64,
        revision: String,
        wip: bool,
    },
    #[serde(rename = "mr_subscriber_set")]
    SubscriberSet {
        number: u64,
        revision: String,
        subscriber_ids: Vec<String>,
    },
    #[serde(rename = "mr_work_item_link")]
    WorkItemLink {
        number: u64,
        revision: String,
        work_item_id: String,
    },
    #[serde(rename = "mr_work_item_unlink")]
    WorkItemUnlink {
        number: u64,
        revision: String,
        work_item_id: String,
        relation_id: String,
    },
    #[serde(rename = "mr_update")]
    Update {
        number: u64,
        revision: String,
        title: Option<String>,
        description: Option<String>,
    },
    #[serde(rename = "mr_reviewer_set")]
    ReviewerSet {
        number: u64,
        revision: String,
        reviewer_ids: Vec<String>,
    },
    #[serde(rename = "mr_label_attach")]
    LabelAttach {
        number: u64,
        revision: String,
        label_ids: Vec<String>,
        #[serde(default)]
        page: Option<usize>,
    },
    #[serde(rename = "mr_review")]
    Review {
        number: u64,
        revision: String,
        opinion: Opinion,
        #[serde(default)]
        draft_keys: Vec<String>,
        #[serde(default)]
        comment: String,
    },
    #[serde(rename = "mr_close")]
    Close { number: u64, revision: String },
    #[serde(rename = "mr_reopen")]
    Reopen { number: u64, revision: String },
    #[serde(rename = "mr_merge")]
    Merge {
        number: u64,
        revision: String,
        strategy: Strategy,
        #[serde(default)]
        message: String,
    },
}

pub(super) fn revision(api: &Api, m: &Mr, p: &Pair) -> String {
    let snapshot = json!([
        api.org,
        api.repo,
        api.uid,
        m.local_id,
        m.state(),
        m.source_project_id,
        m.source_branch,
        m.target_branch,
        m.title,
        m.description,
        m.reviewers
            .iter()
            .flatten()
            .map(|r| (&r.user_id, &r.review_opinion_status, r.has_reviewed))
            .collect::<Vec<_>>(),
        m.subscribers
            .as_ref()
            .map(|rows| rows.iter().map(|p| &p.user_id).collect::<Vec<_>>()),
        p.left.patch_set_biz_id,
        p.left.commit_id,
        p.right.patch_set_biz_id,
        p.right.commit_id
    ]);
    format!("{:x}", Sha256::digest(snapshot.to_string()))
}

fn valid_key(key: &str) -> bool {
    key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit())
}

pub(super) fn ids(values: &[String]) -> ResultOf<()> {
    if values.len() > 20
        || values.iter().any(|v| !api::valid_id(v))
        || values
            .iter()
            .collect::<std::collections::HashSet<_>>()
            .len()
            != values.len()
    {
        return Err("Invalid or duplicate IDs".into());
    }
    Ok(())
}

impl Write {
    pub(super) fn target(&self) -> ResultOf<Option<u64>> {
        use Write::*;
        let number = match self {
            Create(draft) => {
                draft.validate()?;
                return Ok(None);
            }
            LabelCreate {
                name,
                color,
                description,
            } => {
                if name.trim().is_empty()
                    || name.chars().any(char::is_control)
                    || !api::LABEL_COLORS.contains(&color.as_str())
                {
                    return Err("Choose a label name and a repository label color".into());
                }
                api::validate_description(description)?;
                return Ok(None);
            }
            CommentCreate(d) => {
                d.validate()?;
                d.number
            }
            DraftUpdate { number, key, .. }
            | DraftDelete { number, key }
            | ThreadResolve { number, key }
            | ThreadReopen { number, key }
            | CommentReply { number, key, .. } => {
                if !valid_key(key) {
                    return Err("Use a current comment or draft key".into());
                }
                if let DraftUpdate { content, .. } | CommentReply { content, .. } = self {
                    api::comment_text(content)?;
                }
                *number
            }
            Update {
                number, revision, ..
            }
            | SubscriberSet {
                number, revision, ..
            }
            | WorkItemLink {
                number, revision, ..
            }
            | WorkItemUnlink {
                number, revision, ..
            }
            | DraftPublish {
                number, revision, ..
            }
            | WipSet {
                number, revision, ..
            }
            | ReviewerSet {
                number, revision, ..
            }
            | LabelAttach {
                number, revision, ..
            }
            | Review {
                number, revision, ..
            }
            | Close { number, revision }
            | Reopen { number, revision }
            | Merge {
                number, revision, ..
            } => {
                if !valid_key(revision) {
                    return Err("Use revision from mr_get".into());
                }
                match self {
                    Update {
                        title, description, ..
                    } => {
                        if title.is_none() && description.is_none() {
                            return Err("Supply title or description".into());
                        }
                        if let Some(t) = title {
                            api::validate_title(t)?
                        }
                        if let Some(d) = description {
                            api::validate_description(d)?
                        }
                    }
                    SubscriberSet { subscriber_ids, .. } => ids(subscriber_ids)?,
                    WorkItemLink { work_item_id, .. } | WorkItemUnlink { work_item_id, .. } => {
                        if !api::valid_id(work_item_id)
                            || matches!(self,WorkItemUnlink{relation_id,..} if !api::valid_id(relation_id))
                        {
                            return Err("Invalid work item or relation ID".into());
                        }
                    }
                    ReviewerSet { reviewer_ids, .. } => ids(reviewer_ids)?,
                    LabelAttach {
                        label_ids, page, ..
                    } => {
                        ids(label_ids)?;
                        if label_ids.is_empty() || !(1..=1000).contains(&page.unwrap_or(1)) {
                            return Err("Choose repository labels from one page".into());
                        }
                    }
                    Review { draft_keys, .. } | DraftPublish { draft_keys, .. } => {
                        if let Review { comment, .. } = self {
                            api::validate_description(comment)?;
                        } else if draft_keys.is_empty() {
                            return Err("Select private drafts to publish".into());
                        }
                        ids(draft_keys)?;
                        if !draft_keys.iter().all(|k| valid_key(k)) {
                            return Err("Use keys from mr_draft_list".into());
                        }
                    }
                    Merge {
                        message: comment, ..
                    } => api::validate_description(comment)?,
                    _ => (),
                }
                *number
            }
        };
        if !MR_NUMBERS.contains(&number) {
            return Err("Invalid MR number".into());
        }
        Ok(Some(number))
    }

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
}

impl Write {
    fn approve(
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

    pub(super) fn execute(self, ctx: &Invocation, api: &Api, started: Instant) -> ResultOf<Value> {
        use Write::*;
        let cancelled = json!({"status":"cancelled"});
        let Some(number) = self.target()? else {
            return match &self {
                Create(draft) => draft.submit(&self, api, ctx, started),
                LabelCreate {
                    name,
                    color,
                    description,
                } => {
                    if !self.approve(ctx, api, "", started)? {
                        return Ok(cancelled);
                    }
                    let label = api.save_label(None, name, description, color)?;
                    Ok(json!({"status":"applied","label":label}))
                }
                _ => unreachable!(),
            };
        };
        let mr = immediate(api.read_mr_number(&Read::Inline, number))?;
        let mut summary = format!(
            "!{number}  {:?} → {:?}\n{:?}",
            mr.source_branch, mr.target_branch, mr.title
        );
        let mut out = json!({"status":"applied","number":number});
        match &self {
            CommentCreate(message) => {
                if !mr.active() {
                    return Err(stale());
                }
                if !self.approve(ctx, api, &summary, started)? {
                    return Ok(cancelled);
                }
                immediate(message.post(&mut out, api, &mr, &Read::Inline, Publication::Publish))?;
                return Ok(out);
            }
            DraftUpdate { key, .. }
            | DraftDelete { key, .. }
            | CommentReply { key, .. }
            | ThreadResolve { key, .. }
            | ThreadReopen { key, .. } => {
                let draft = matches!(self, DraftUpdate { .. } | DraftDelete { .. });
                if !mr.active() {
                    return Err(stale());
                }
                let rows = if draft {
                    api.drafts(&mr)?
                } else {
                    api.comments(&mr, false)?
                };
                let row = rows
                    .iter()
                    .find(|c| c.key().as_ref() == Some(key))
                    .ok_or_else(stale)?;
                describe_comment(&mut summary, row);
                if !self.approve(ctx, api, &summary, started)? {
                    return Ok(cancelled);
                }
                let live = actions::current_request(api, &mr)?;
                let edit = match &self {
                    CommentReply { content, .. } => {
                        let rows = api.comments(&live, false)?;
                        let root = rows
                            .iter()
                            .find(|c| c.key().as_ref() == Some(key))
                            .ok_or_else(stale)?;
                        api.post_comment(
                            &live,
                            root.reply_anchor()?,
                            content,
                            Publication::Publish,
                        )?;
                        return Ok(out);
                    }
                    DraftUpdate { content, .. } => CommentEdit::Edit {
                        content: content.clone(),
                    },
                    DraftDelete { .. } => CommentEdit::Delete,
                    _ => CommentEdit::Resolve {
                        resolved: matches!(self, ThreadResolve { .. }),
                    },
                };
                api.edit_comment(&live, key, draft, &edit)?;
                return Ok(out);
            }
            _ => (),
        }
        let pair = Pair::latest(&api.patches(&mr)?)?;
        let expected = match &self {
            Update { revision, .. }
            | SubscriberSet { revision, .. }
            | WorkItemLink { revision, .. }
            | WorkItemUnlink { revision, .. }
            | DraftPublish { revision, .. }
            | WipSet { revision, .. }
            | ReviewerSet { revision, .. }
            | LabelAttach { revision, .. }
            | Review { revision, .. }
            | Close { revision, .. }
            | Reopen { revision, .. }
            | Merge { revision, .. } => revision,
            _ => unreachable!(),
        };
        if revision(api, &mr, &pair) != *expected {
            return Err(stale());
        }
        summary.push_str(&format!(
            "\n{} → {}",
            pair.left.commit_id, pair.right.commit_id
        ));
        let mut choices = Session::new(api.clone());
        match &self {
            ReviewerSet {
                reviewer_ids: selected,
                ..
            }
            | SubscriberSet {
                subscriber_ids: selected,
                ..
            } => {
                let previous = if matches!(self, ReviewerSet { .. }) {
                    &mr.reviewers
                } else {
                    &mr.subscribers
                };
                let members = immediate(api.read_repository_members(&Read::Inline))?;
                people(
                    &mut summary,
                    &mut choices,
                    &members,
                    previous.as_deref().ok_or_else(stale)?,
                    selected,
                )?;
            }
            LabelAttach {
                label_ids, page, ..
            } => labels(&mut summary, &mut choices, api, label_ids, *page)?,
            WorkItemLink { work_item_id, .. } | WorkItemUnlink { work_item_id, .. } => {
                item(&mut summary, &mut choices, api, work_item_id)?;
                let expected = if let WorkItemUnlink { relation_id, .. } = &self {
                    Some(relation_id.as_str())
                } else {
                    None
                };
                if api.relation(&mr, work_item_id)?.as_deref() != expected {
                    return Err(stale());
                }
            }
            WipSet { wip, .. } => {
                let title = wip_title(&mr, *wip)?;
                summary.push_str(&format!("\n→ {title:?}"));
            }
            Review { draft_keys, .. } | DraftPublish { draft_keys, .. }
                if !draft_keys.is_empty() =>
            {
                if !mr.active() {
                    return Err(stale());
                }
                summary.push_str(&format!(
                    "\n{} {}",
                    tr("Private drafts to publish", "将公开的私有草稿数量"),
                    draft_keys.len()
                ));
                for row in api.selected_drafts(&mr, draft_keys)? {
                    describe_comment(&mut summary, &row);
                }
            }
            _ => (),
        }
        if !self.approve(ctx, api, &summary, started)? {
            return Ok(cancelled);
        }
        let change = match self {
            Update {
                title: Some(title),
                description: None,
                ..
            } => Change::Title { title },
            Update {
                title: None,
                description: Some(description),
                ..
            } => Change::Description { description },
            Update {
                title: Some(title),
                description: Some(description),
                ..
            } => Change::Metadata { title, description },
            SubscriberSet { subscriber_ids, .. } => Change::Subscribers {
                ids: subscriber_ids,
            },
            WorkItemLink { work_item_id, .. } => Change::WorkItem { id: work_item_id },
            WorkItemUnlink {
                work_item_id,
                relation_id,
                ..
            } => Change::UnlinkWorkItem {
                id: work_item_id,
                relation: relation_id,
            },
            DraftPublish { draft_keys, .. } => Change::PublishDrafts { drafts: draft_keys },
            WipSet { wip, .. } => Change::Title {
                title: wip_title(&mr, wip)?,
            },
            ReviewerSet { reviewer_ids, .. } => Change::Reviewers { ids: reviewer_ids },
            LabelAttach { label_ids, .. } => Change::Labels { ids: label_ids },
            Review {
                opinion,
                comment,
                draft_keys,
                ..
            } => Change::Review {
                opinion,
                comment,
                drafts: draft_keys,
            },
            Close { .. } => Change::Close,
            Reopen { .. } => Change::Reopen,
            Merge {
                strategy, message, ..
            } => Change::Merge {
                strategy,
                message,
                remove_source_branch: false,
            },
            _ => unreachable!(),
        };
        change.apply_checked(api, &mr, &pair, &choices, |live| {
            if !matches!(change, Change::Review { .. } | Change::Merge { .. }) {
                actions::require_latest(api, live, &pair)?;
            }
            if revision(api, live, &pair) != revision(api, &mr, &pair) {
                return Err(stale());
            }
            Ok(())
        })?;
        if matches!(change, Change::Review { .. })
            && let Err(e) = crate::view::save_checkpoint(api, &mr, &pair.right)
        {
            out["checkpointError"] = json!(e);
        }
        Ok(out)
    }
}

fn describe_comment(summary: &mut String, row: &Comment) {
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

fn wip_title(mr: &Mr, enabled: bool) -> ResultOf<String> {
    if !mr.active() || mr.wip() == enabled {
        return Err(stale());
    }
    let mut title = mr.title.trim();
    while title
        .get(..5)
        .is_some_and(|s| s.eq_ignore_ascii_case("[wip]"))
    {
        title = title[5..].trim_start();
    }
    let title = if enabled {
        format!("[WIP] {title}")
    } else {
        title.to_owned()
    };
    api::validate_title(&title)?;
    if title == mr.title {
        return Err(stale());
    }
    Ok(title)
}
