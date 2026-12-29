use super::*;
use crate::{
    actions::{self, Change, Opinion, Strategy, stale},
    api::{self, CommentEdit, CreateError, Publication},
    creation::{self, Session},
    host, tr,
};

use sha2::{Digest, Sha256};
use std::time::Instant;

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
    Create {
        source_branch: String,
        target_branch: String,
        title: String,
        #[serde(default)]
        description: String,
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

fn ids(values: &[String]) -> ResultOf<()> {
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
            Create {
                source_branch,
                target_branch,
                title,
                description,
            } => {
                if source_branch == target_branch
                    || [source_branch, target_branch].iter().any(|s| {
                        s.len() > 1024
                            || !valid_path(s)
                            || s.chars().any(|c| c.is_control() || c.is_whitespace())
                    })
                {
                    return Err("Choose distinct Codeup branches".into());
                }
                api::validate_title(title)?;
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
                    ReviewerSet { reviewer_ids, .. } => ids(reviewer_ids)?,
                    LabelAttach {
                        label_ids, page, ..
                    } => {
                        ids(label_ids)?;
                        if label_ids.is_empty() || !(1..=1000).contains(&page.unwrap_or(1)) {
                            return Err("Choose repository labels from one page".into());
                        }
                    }
                    Review { comment, .. }
                    | Merge {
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
            Create { .. } => tr("Create merge request", "新建合并请求"),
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
            Create {
                source_branch,
                target_branch,
                title,
                description,
            } => format!("{source_branch:?} → {target_branch:?}\n{title:?}\n{description:?}"),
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
            let Create {
                source_branch,
                target_branch,
                title,
                description,
            } = &self
            else {
                unreachable!()
            };
            let draft = creation::Draft {
                source: source_branch.clone(),
                target: target_branch.clone(),
                title: title.clone(),
                description: description.clone(),
                ..Default::default()
            };
            let tips = || -> ResultOf<_> {
                let tip = |name: &str| {
                    api.remote_branch(name)?
                        .commit
                        .map(|c| c.id)
                        .filter(|s| api::is_full_sha(s))
                        .ok_or_else(stale)
                };
                Ok((tip(source_branch)?, tip(target_branch)?))
            };
            let before = tips()?;
            if !self.approve(ctx, api, &format!("{} → {}", before.0, before.1), started)? {
                return Ok(cancelled);
            }
            let matches = immediate(crate::inbox::RequestList::branch_matches(
                api,
                &Read::Inline,
                source_branch,
                Some(target_branch),
            ))?;
            if !matches.rows.is_empty() || matches.more {
                return Err("Cannot rule out an existing open MR for these branches".into());
            }
            if tips()? != before {
                return Err(stale());
            }
            return match api.create(&draft.payload(api.repo)) {
                Ok(created) => Ok(json!({"status":"applied","number":created.local_id})),
                Err(CreateError::Rejected(e)) => Err(e),
                Err(CreateError::Unconfirmed) => {
                    Err("Creation unconfirmed. Check mr_list before retrying.".into())
                }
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
                summary.push_str(&format!("\n{:?}", row.author.name));
                if let Some(path) = &row.path {
                    summary.push_str(&format!(" · {path:?}"));
                    if let Some(line) = row.line_number {
                        summary.push_str(&format!(":{line}"));
                    }
                }
                summary.push_str(&format!("\n{:?}", row.content));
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
            ReviewerSet { reviewer_ids, .. } => {
                let members = immediate(api.read_repository_members(&Read::Inline))?;
                for m in mr.reviewers.iter().flatten().filter(|m| {
                    m.user_id
                        .as_ref()
                        .is_some_and(|id| !reviewer_ids.contains(id))
                }) {
                    summary.push_str(&format!(
                        "\n− {:?} ({})",
                        m.name,
                        m.user_id.as_deref().unwrap_or_default()
                    ));
                }
                for m in mr.reviewers.iter().flatten().filter(|m| {
                    m.user_id.as_ref().is_some_and(|id| {
                        reviewer_ids.contains(id) && !members.iter().any(|r| &r.user_id == id)
                    })
                }) {
                    summary.push_str(&format!(
                        "\n{:?} ({})",
                        m.name,
                        m.user_id.as_deref().unwrap_or_default()
                    ));
                }
                for m in members.iter().filter(|m| reviewer_ids.contains(&m.user_id)) {
                    summary.push_str(&format!("\n{:?} ({:?})", m.name, m.user_id));
                    choices.reviewers.insert(m.user_id.clone());
                }
                if reviewer_ids.iter().any(|id| {
                    !choices.reviewers.contains(id)
                        && !mr
                            .reviewers
                            .iter()
                            .flatten()
                            .any(|m| m.user_id.as_ref() == Some(id))
                }) {
                    return Err(stale());
                }
            }
            LabelAttach {
                label_ids, page, ..
            } => {
                for label in
                    immediate(api.read_repository_labels(&Read::Inline, page.unwrap_or(1), ""))?
                {
                    if label_ids.contains(&label.id) {
                        summary.push_str(&format!("\n{:?} ({:?})", label.name, label.id));
                        choices.labels.insert(label.id);
                    }
                }
                if choices.labels.len() != label_ids.len() {
                    return Err(stale());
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
            ReviewerSet { reviewer_ids, .. } => Change::Reviewers { ids: reviewer_ids },
            LabelAttach { label_ids, .. } => Change::Labels { ids: label_ids },
            Review {
                opinion, comment, ..
            } => Change::Review {
                opinion,
                comment,
                drafts: vec![],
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
        Ok(out)
    }
}
