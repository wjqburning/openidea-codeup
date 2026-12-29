//! Validate edits against the displayed MR and a fresh server snapshot before writing.
use crate::{
    ResultOf,
    api::{self, Api},
    creation::Session,
    model::{Mr, Pair},
    tr,
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub(crate) enum Opinion {
    Pass,
    NotPass,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Strategy {
    FfOnly,
    NoFastForward,
    Squash,
    Rebase,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(crate) enum Change {
    #[cfg(not(feature = "preview"))]
    #[serde(skip_deserializing)]
    PublishDrafts {
        drafts: Vec<String>,
    },
    Review {
        opinion: Opinion,
        comment: String,
        #[serde(default)]
        drafts: Vec<String>,
    },
    Merge {
        strategy: Strategy,
        #[serde(default, rename = "removeSourceBranch")]
        remove_source_branch: bool,
        message: String,
    },
    DeleteSource,
    Close,
    Reopen,
    #[cfg(not(feature = "preview"))]
    #[serde(skip_deserializing)]
    Metadata {
        title: String,
        description: String,
    },
    Title {
        title: String,
    },
    Description {
        description: String,
    },
    Subscribers {
        ids: Vec<String>,
    },
    Reviewers {
        ids: Vec<String>,
    },
    Labels {
        ids: Vec<String>,
    },
    WorkItem {
        id: String,
    },
    UnlinkWorkItem {
        id: String,
        relation: String,
    },
}

pub(crate) fn stale() -> String {
    tr(
        "This request has changed. Refresh and check it before retrying.",
        "合并请求已变更，请刷新并核对后再试。",
    )
    .into()
}
pub(crate) fn same_branches(live: &Mr, shown: &Mr) -> bool {
    live.source_project_id == shown.source_project_id
        && live.source_branch == shown.source_branch
        && live.target_project_id == shown.target_project_id
        && live.target_branch == shown.target_branch
}

pub(crate) fn current_request(api: &Api, shown: &Mr) -> ResultOf<Mr> {
    let live = api.detail(shown)?;
    if live.state() != shown.state() || !same_branches(&live, shown) {
        return Err(stale());
    }
    Ok(live)
}

pub(crate) fn require_latest(api: &Api, live: &Mr, pair: &Pair) -> ResultOf<()> {
    if !same_pair(pair, &Pair::latest(&api.patches(live)?)?) {
        return Err(stale());
    }
    Ok(())
}

pub(crate) fn same_pair(a: &Pair, b: &Pair) -> bool {
    [&a.left, &a.right]
        .into_iter()
        .zip([&b.left, &b.right])
        .all(|(x, y)| {
            !x.commit_id.is_empty()
                && x.patch_set_biz_id == y.patch_set_biz_id
                && x.commit_id == y.commit_id
        })
}

fn selected(ids: &[String], options: &HashSet<String>) -> bool {
    ids.len() == ids.iter().collect::<HashSet<_>>().len()
        && ids.iter().all(|id| !id.is_empty() && options.contains(id))
}
fn existing_people(people: &Option<Vec<crate::model::Person>>) -> ResultOf<HashSet<String>> {
    people
        .as_ref()
        .ok_or_else(stale)?
        .iter()
        .map(|r| {
            r.user_id
                .clone()
                .filter(|v| !v.is_empty())
                .ok_or_else(stale)
        })
        .collect()
}

impl Change {
    pub(crate) fn confirm(&self, m: &Mr, pair: &Pair) -> ResultOf<bool> {
        let action = match self {
            Self::Review {
                opinion: Opinion::Pass,
                ..
            } => tr("Approve review", "通过评审"),
            Self::Review {
                opinion: Opinion::NotPass,
                ..
            } => tr("Request changes", "评审不通过"),
            Self::Subscribers { .. } => tr("Update MR subscribers?", "确认更新合并请求订阅人？"),
            Self::DeleteSource => tr(
                "Delete remote source branch permanently?",
                "确认删除远程源分支？",
            ),
            Self::Merge {
                remove_source_branch: true,
                ..
            } => tr(
                "Merge and delete remote source branch?",
                "确认合并并删除远程源分支？",
            ),
            Self::Merge { .. } => tr("Merge and keep source branch", "合并并保留源分支"),
            Self::Close => tr("Close merge request", "关闭合并请求"),
            Self::Reopen => tr("Reopen merge request", "重新打开合并请求"),
            _ => return Ok(true),
        };
        let mut prompt = format!(
            "#{} · !{} {}\n{} → {}\n{}",
            m.target_project_id,
            m.local_id,
            m.title,
            m.source_branch,
            m.target_branch,
            pair.right.label()
        );
        if let Self::Review { drafts, .. } = self {
            prompt.push_str(&format!(
                "\n{} {}",
                tr("Drafts to publish", "将发布草稿"),
                drafts.len()
            ));
        }
        openidea_plugin::host::confirm(action, &prompt).map_err(|e| e.to_string())
    }

    pub(crate) fn apply(
        &self,
        api: &Api,
        shown: &Mr,
        pair: &Pair,
        choices: &Session,
    ) -> ResultOf<()> {
        self.apply_checked(api, shown, pair, choices, |_| Ok(()))
    }

    pub(crate) fn apply_checked(
        &self,
        api: &Api,
        shown: &Mr,
        pair: &Pair,
        choices: &Session,
        verify: impl FnOnce(&Mr) -> ResultOf<()>,
    ) -> ResultOf<()> {
        if api.repo != shown.target_project_id {
            return Err(api::repository_required());
        }
        let _task =
            openidea_plugin::host::begin_task(tr("Update merge request", "更新合并请求"), false);
        let live = current_request(api, shown)?;
        verify(&live)?;
        if matches!(
            self,
            Self::Review { .. } | Self::Merge { .. } | Self::DeleteSource
        ) {
            require_latest(api, &live, pair)?;
        }
        let allowed = match self {
            #[cfg(not(feature = "preview"))]
            Self::PublishDrafts { drafts } => live.active() && !drafts.is_empty(),
            Self::Review {
                opinion, comment, ..
            } => {
                api::validate_description(comment)?;
                match opinion {
                    Opinion::Pass => live.can_approve(&api.uid),
                    Opinion::NotPass => live.can_review(&api.uid, "NOT_PASS"),
                }
            }
            Self::DeleteSource => live.state() == Some("MERGED"),
            Self::Merge {
                strategy, message, ..
            } => {
                api::validate_description(message)?;
                live.can_merge()
                    && (!matches!(strategy, Strategy::FfOnly)
                        || live.support_merge_fast_forward_only == Some(true))
            }
            Self::Close => live.active(),
            Self::Reopen => live.state() == Some("CLOSED"),
            #[cfg(not(feature = "preview"))]
            Self::Metadata { title, description } => {
                api::validate_title(title)?;
                api::validate_description(description)?;
                if live.title != shown.title || live.description != shown.description {
                    return Err(stale());
                }
                live.can_edit_metadata()
                    && (live.title != title.trim()
                        || live.description.as_deref().unwrap_or("") != description)
            }
            Self::Title { title } => {
                api::validate_title(title)?;
                if live.title != shown.title {
                    return Err(stale());
                }
                live.can_edit_metadata() && live.title != title.trim()
            }
            Self::Description { description } => {
                api::validate_description(description)?;
                if live.description != shown.description {
                    return Err(stale());
                }
                live.can_edit_metadata() && live.description.as_deref().unwrap_or("") != description
            }
            Self::Reviewers { ids } | Self::Subscribers { ids } => {
                let subscribing = matches!(self, Self::Subscribers { .. });
                let (before, now) = if subscribing {
                    (&shown.subscribers, &live.subscribers)
                } else {
                    (&shown.reviewers, &live.reviewers)
                };
                let mut current = existing_people(now)?;
                if current != existing_people(before)? {
                    return Err(stale());
                }
                let changed = current != ids.iter().cloned().collect();
                current.extend(choices.reviewers.iter().cloned());
                if subscribing {
                    current.insert(api.uid.clone());
                }
                live.can_edit_metadata() && changed && selected(ids, &current)
            }
            Self::Labels { ids } => {
                live.can_edit_metadata() && !ids.is_empty() && selected(ids, &choices.labels)
            }
            Self::WorkItem { id } | Self::UnlinkWorkItem { id, .. } => {
                if !live.can_edit_metadata()
                    || !choices.work_items.contains(id)
                    || !api::valid_id(id)
                {
                    return Err(stale());
                }
                let expected = if let Self::UnlinkWorkItem { relation, .. } = self {
                    Some(relation.as_str())
                } else {
                    None
                };
                if api.relation(&live, id)?.as_deref() != expected {
                    return Err(stale());
                }
                true
            }
        };
        if !allowed {
            return Err(tr(
                "Action unavailable. Refresh and check your selection.",
                "操作不可用，请刷新并检查选择。",
            )
            .into());
        }
        if matches!(
            self,
            Self::DeleteSource
                | Self::Merge {
                    remove_source_branch: true,
                    ..
                }
        ) {
            api.check_source_for_deletion(&live, pair)?;
        }
        api.change_request(&live, self)?;
        match self {
            Self::WorkItem { id } => api.remember_items(&live, std::slice::from_ref(id), None),
            Self::UnlinkWorkItem { id, .. } => api.remember_items(&live, &[], Some(id)),
            _ => {}
        }
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Archive {
    Patch,
    Diff,
}
impl Archive {
    pub(crate) fn url(&self, mr: &Mr, pair: &Pair) -> ResultOf<String> {
        let root = mr
            .url()?
            .strip_suffix(&format!("/change/{}", mr.local_id))
            .filter(|s| !s.contains(['?', '#']))
            .ok_or("Invalid Codeup request URL")?;
        let file = match self {
            Self::Patch => "patch",
            Self::Diff => "diff",
        };
        let query = form_urlencoded::Serializer::new(String::new())
            .append_pair("local_id", &mr.local_id.to_string())
            .append_pair("from_patch_id", &pair.left.patch_set_biz_id)
            .append_pair("to_patch_id", &pair.right.patch_set_biz_id)
            .finish();
        Ok(format!("{root}/repository/codereview/{file}.zip?{query}"))
    }
}
