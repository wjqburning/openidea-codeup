use crate::{ResultOf, tr};
use serde::{Deserialize, Deserializer, Serialize};
use sha2::{Digest, Sha256};
use std::cell::OnceCell;

#[derive(Deserialize)]
#[serde(untagged)]
enum Flag {
    Bool(bool),
    Text(String),
}
fn flag<'de, D: Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    match Flag::deserialize(d)? {
        Flag::Bool(v) => Ok(v),
        Flag::Text(v) => v.parse().map_err(serde::de::Error::custom),
    }
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Person {
    pub name: String,
    pub user_id: Option<String>,
    pub has_commented: Option<bool>,
    pub has_reviewed: Option<bool>,
    pub review_opinion_status: Option<String>,
    pub review_time: Option<String>,
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Mr {
    pub create_time: Option<String>,
    #[serde(alias = "updatedAt")]
    pub update_time: Option<String>,
    pub local_id: u64,
    pub ahead: Option<u64>,
    pub behind: Option<u64>,
    pub source_project_id: u64,
    pub target_project_id: u64,
    pub title: String,
    pub author: Person,
    pub source_branch: String,
    pub target_branch: String,
    pub detail_url: String,
    pub description: Option<String>,
    pub reviewers: Option<Vec<Person>>,
    pub subscribers: Option<Vec<Person>>,
    pub has_reverted: Option<bool>,
    pub can_revert_or_cherry_pick: Option<bool>,
    pub labels: Option<Vec<LabelRef>>,
    pub conflict_check_status: Option<String>,
    // ListChangeRequests returns state, GetChangeRequest returns status.
    #[serde(alias = "state")]
    pub status: Option<String>,
    pub merged_revision: Option<String>,
    pub total_comment_count: Option<u64>,
    pub all_requirements_pass: Option<bool>,
    pub support_merge_fast_forward_only: Option<bool>,
    pub un_resolved_comment_count: Option<u64>,
}

impl Mr {
    pub(crate) fn retain_missing_fields(&mut self, previous: &Mr) {
        if self.state().is_none() {
            self.status = previous.state().map(str::to_owned);
        }
        if self.labels.is_none() {
            self.labels.clone_from(&previous.labels);
        }
    }

    // Local IDs are unique only within the target repository.
    pub(crate) fn identity(&self) -> (u64, u64) {
        (self.target_project_id, self.local_id)
    }

    pub fn state(&self) -> Option<&str> {
        self.status.as_deref().or_else(|| {
            self.merged_revision
                .as_ref()
                .filter(|s| !s.is_empty())
                .map(|_| "MERGED")
        })
    }
    pub fn wip(&self) -> bool {
        self.state() == Some("UNDER_DEV")
            || self
                .title
                .get(..5)
                .is_some_and(|s| s.eq_ignore_ascii_case("[wip]"))
    }
    pub fn active(&self) -> bool {
        ListState::of(self) == Some(ListState::Opened)
    }
    pub(crate) fn can_edit_metadata(&self) -> bool {
        // Codeup keeps metadata editable after merge or close. Unknown states stay read-only.
        ListState::of(self).is_some()
    }
    pub fn can_approve(&self, user: &str) -> bool {
        self.can_review(user, "PASS")
    }
    pub fn can_review(&self, user: &str, opinion: &str) -> bool {
        self.active()
            && !self.wip()
            && self.reviewers.as_ref().is_some_and(|people| {
                people.is_empty()
                    || people.iter().any(|p| {
                        p.user_id.as_deref() == Some(user)
                            && p.review_opinion_status.as_deref() != Some(opinion)
                    })
            })
    }
    pub fn can_merge(&self) -> bool {
        self.active()
            && !self.wip()
            && self.all_requirements_pass == Some(true)
            && self.conflict_check_status.as_deref() == Some("NO_CONFLICT")
    }
    pub fn pending(&self, user: &str) -> bool {
        self.reviewers
            .iter()
            .flatten()
            .any(|p| p.user_id.as_deref() == Some(user) && p.has_reviewed == Some(false))
    }
    pub fn url(&self) -> ResultOf<&str> {
        if self.detail_url.starts_with("https://codeup.aliyun.com/")
            && !self.detail_url.contains(['\r', '\n', '\\'])
        {
            Ok(&self.detail_url)
        } else {
            Err("Unexpected Codeup URL".into())
        }
    }
}

#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Side {
    MergeTarget,
    MergeSource,
}
#[derive(Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Patch {
    pub create_time: Option<String>,
    pub patch_set_biz_id: String,
    pub commit_id: String,
    pub version_no: u32,
    pub related_merge_item_type: Side,
}
impl Patch {
    pub fn label(&self) -> String {
        let side = match self.related_merge_item_type {
            Side::MergeSource => tr("Source", "源"),
            Side::MergeTarget => tr("Target", "目标"),
        };
        format!("{side} v{} · {:.8}", self.version_no, self.commit_id)
    }
}

#[derive(Clone, Debug)]
pub struct Pair {
    pub left: Patch,
    pub right: Patch,
    base_candidates: OnceCell<Vec<String>>,
}
impl Pair {
    pub fn latest(patches: &[Patch]) -> ResultOf<Self> {
        let pick = |side| {
            patches
                .iter()
                .filter(|p| p.related_merge_item_type == side)
                .max_by_key(|p| p.version_no)
                .cloned()
                .ok_or_else(|| tr("Missing review version", "缺少评审版本").to_owned())
        };
        Ok(Self {
            left: pick(Side::MergeTarget)?,
            right: pick(Side::MergeSource)?,
            base_candidates: OnceCell::new(),
        })
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangeTree {
    pub changed_tree_items: Vec<Change>,
    pub count: usize,
}
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub old_path: Option<String>,
    pub new_path: Option<String>,
    // The comparison and change-tree endpoints use different object and binary keys.
    #[serde(alias = "oldId")]
    pub old_object_id: Option<String>,
    #[serde(alias = "newId")]
    pub new_object_id: Option<String>,
    #[serde(deserialize_with = "flag")]
    pub new_file: bool,
    #[serde(deserialize_with = "flag")]
    pub deleted_file: bool,
    #[serde(deserialize_with = "flag")]
    pub renamed_file: bool,
    #[serde(deserialize_with = "flag")]
    #[serde(alias = "binary")]
    pub is_binary: bool,
    pub add_lines: Option<u64>,
    pub del_lines: Option<u64>,
}

pub(crate) enum ChangeStatus {
    Added,
    Deleted,
    Renamed,
    Modified,
}

impl ChangeStatus {
    pub(crate) fn as_str(&self) -> &'static str {
        match self {
            Self::Added => "added",
            Self::Deleted => "deleted",
            Self::Renamed => "renamed",
            Self::Modified => "modified",
        }
    }
}

impl Serialize for ChangeStatus {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl Change {
    pub(crate) fn status(&self) -> ChangeStatus {
        if self.new_file {
            ChangeStatus::Added
        } else if self.deleted_file {
            ChangeStatus::Deleted
        } else if self.renamed_file {
            ChangeStatus::Renamed
        } else {
            ChangeStatus::Modified
        }
    }

    pub fn name(&self) -> &str {
        if self.deleted_file {
            &self.old_path
        } else {
            &self.new_path
        }
        .as_deref()
        .unwrap_or("")
    }
    pub fn validate(&self) -> ResultOf<()> {
        if self.name().is_empty()
            || self.name().len() > 1024
            || self.name().contains(['\r', '\n', '\0'])
            || (self.new_file && self.deleted_file)
        {
            return Err(tr(
                "Unsupported file name or change type",
                "不支持的文件名或变更类型",
            )
            .into());
        }
        Ok(())
    }
    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        if self.renamed_file {
            parts.push(format!("← {}", self.old_path.as_deref().unwrap_or("?")));
        }
        if self.is_binary {
            parts.push(tr("Binary", "二进制").into())
        } else if let (Some(a), Some(d)) = (self.add_lines, self.del_lines) {
            parts.push(format!("+{a} −{d}"))
        }
        parts.join(" · ")
    }
    pub fn key(&self, org: &str, mr: &Mr, pair: Range<'_>) -> String {
        self.snapshot_key(&[
            org,
            &mr.target_project_id.to_string(),
            &mr.source_project_id.to_string(),
            &mr.local_id.to_string(),
            pair.left.patch_id,
            pair.left.sha,
            pair.right.patch_id,
            pair.right.sha,
        ])
    }
    pub fn snapshot_key(&self, identity: &[&str]) -> String {
        let mut h = Sha256::new();
        for v in identity.iter().copied().chain([
            self.old_path.as_deref().unwrap_or(""),
            self.new_path.as_deref().unwrap_or(""),
            self.old_object_id.as_deref().unwrap_or(""),
            self.new_object_id.as_deref().unwrap_or(""),
        ]) {
            h.update(v.as_bytes());
            h.update([0]);
        }
        format!("{:x}", h.finalize())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct TextPair {
    pub left: Option<String>,
    pub right: Option<String>,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CommentPatch {
    pub patch_set_biz_id: String,
    pub version_no: u32,
}
#[derive(Deserialize, Debug)]
pub struct CommentLocation {
    pub can_located: Option<bool>,
    pub located_file_path: Option<String>,
    pub located_line_number: Option<i64>,
    pub located_patch_set_biz_id: Option<String>,
}
#[derive(Deserialize, Debug)]
pub struct Reaction {
    pub emoji: Option<String>,
    pub reply_user_list: Option<Vec<ReactionUser>>,
}
#[derive(Deserialize, Debug)]
pub struct ReactionUser {
    pub reply_user: Option<Person>,
}
#[derive(Deserialize, Debug)]
pub struct Comment {
    pub expression_reply_list: Option<Vec<Reaction>>,
    pub out_dated: Option<bool>,
    pub location: Option<CommentLocation>,
    pub state: Option<String>,
    pub comment_time: Option<String>,
    pub last_edit_time: Option<String>,
    pub last_edit_user: Option<Person>,
    pub last_resolved_status_change_time: Option<String>,
    pub last_resolved_status_change_user: Option<Person>,
    pub comment_biz_id: Option<String>,
    #[serde(default)]
    pub is_deleted: bool,
    pub from_patchset_biz_id: Option<String>,
    pub to_patchset_biz_id: Option<String>,
    pub author: Person,
    pub content: String,
    #[serde(rename = "filePath")]
    pub path: Option<String>,
    pub line_number: Option<i64>,
    pub resolved: Option<bool>,
    #[serde(rename = "related_patchset")]
    pub patch: Option<CommentPatch>,
    pub child_comments_list: Option<Vec<Comment>>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Ci {
    pub item_count: Option<u64>,
    pub status: Option<String>,
    pub check_list: Option<Vec<Check>>,
    pub check_runs: Option<CheckRuns>,
    pub latest: Option<bool>,
    pub check_stat_info: Option<CheckStats>,
    pub commit_statuses: Option<Vec<Check>>,
}

impl Ci {
    pub(crate) fn has_no_runs(&self) -> bool {
        self.item_count == Some(0)
            && self.check_runs.as_ref().is_none_or(|r| {
                r.tiled_check_runs.as_ref().is_none_or(Vec::is_empty)
                    && r.grouped_check_runs.as_ref().is_none_or(Vec::is_empty)
            })
            && self.check_list.as_ref().is_none_or(Vec::is_empty)
            && self.commit_statuses.as_ref().is_none_or(Vec::is_empty)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckRuns {
    pub tiled_check_runs: Option<Vec<CheckRun>>,
    pub grouped_check_runs: Option<Vec<CheckSuite>>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckSuite {
    pub name: Option<String>,
    pub check_runs: Option<Vec<CheckRun>>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckRun {
    pub name: Option<String>,
    pub status: Option<String>,
    pub conclusion: Option<String>,
    pub details_url: Option<String>,
}
#[derive(Deserialize)]
pub struct TriggerUser {
    pub name: Option<String>,
    pub username: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Check {
    pub build_url: Option<String>,
    pub trigger_user: Option<TriggerUser>,
    pub invalid: Option<bool>,
    pub task_name: Option<String>,
    pub context: Option<String>,
    pub required: Option<bool>,
    pub description: Option<String>,
    pub consume_time: Option<String>,
    pub pipeline_id: Option<u64>,
    pub target_url: Option<String>,
    pub blocker_count: Option<u64>,
    pub critical_count: Option<u64>,
    pub major_count: Option<u64>,
    pub gate_list: Option<Vec<Gate>>,
    pub state: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Default, Serialize, Deserialize)]
pub enum Filter {
    Pending,
    Mine,
    #[default]
    All,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Gate {
    pub gate_type: String,
    pub math_symbols: String,
    pub rule_count: i64,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckStats {
    pub success_count: Option<u64>,
    pub failure_count: Option<u64>,
    pub running_count: Option<u64>,
    pub error_count: Option<u64>,
    pub in_progress_count: Option<u64>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Commit {
    pub id: String,
    pub title: String,
    pub author_name: String,
    pub committed_date: Option<String>,
    pub message: Option<String>,
    pub parent_ids: Vec<String>,
}

// Both endpoints of a single commit belong to the source repository.
// Keeping them distinct from patch IDs prevents querying CI with a Git SHA.
#[derive(Clone, Copy)]
pub struct Revision<'a> {
    pub side: Side,
    pub sha: &'a str,
    pub patch_id: &'a str,
}
#[derive(Clone, Copy)]
pub struct Range<'a> {
    pub left: Revision<'a>,
    pub right: Revision<'a>,
    pub review_bases: Option<&'a OnceCell<Vec<String>>>,
}
impl Pair {
    pub fn range(&self) -> Range<'_> {
        fn rev(p: &Patch) -> Revision<'_> {
            Revision {
                side: p.related_merge_item_type,
                sha: &p.commit_id,
                patch_id: &p.patch_set_biz_id,
            }
        }
        Range {
            left: rev(&self.left),
            right: rev(&self.right),
            review_bases: (self.left.related_merge_item_type == Side::MergeTarget
                && self.right.related_merge_item_type == Side::MergeSource)
                .then_some(&self.base_candidates),
        }
    }
    pub fn select(patches: &[Patch], left: &str, right: &str) -> ResultOf<Self> {
        if left == right {
            return Err("Choose two different patches".into());
        }
        let find = |id: &str| {
            patches
                .iter()
                .find(|p| p.patch_set_biz_id == id)
                .cloned()
                .ok_or("Unknown patch")
        };
        Ok(Self {
            left: find(left)?,
            right: find(right)?,
            base_candidates: OnceCell::new(),
        })
    }
}
pub fn first_parent<'a>(id: &str, parents: &'a [String]) -> ResultOf<&'a str> {
    parents
        .first()
        .map(String::as_str)
        .filter(|s| !s.is_empty() && *s != id)
        .ok_or(
            tr(
                "No first parent for comparison",
                "该提交没有可比较的第一父提交",
            )
            .into(),
        )
}
impl Commit {
    pub fn range(&self) -> ResultOf<Range<'_>> {
        let parent = first_parent(&self.id, &self.parent_ids)?;
        Ok(Range {
            review_bases: None,
            left: Revision {
                side: Side::MergeSource,
                sha: parent,
                patch_id: "",
            },
            right: Revision {
                side: Side::MergeSource,
                sha: &self.id,
                patch_id: "",
            },
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ListState {
    Opened,
    Merged,
    Closed,
    #[default]
    All,
}

impl ListState {
    pub const OPTIONS: [Self; 4] = [Self::Opened, Self::Merged, Self::Closed, Self::All];

    pub fn key(self) -> &'static str {
        match self {
            Self::Opened => "opened",
            Self::Merged => "merged",
            Self::Closed => "closed",
            Self::All => "all",
        }
    }

    pub fn of(mr: &Mr) -> Option<Self> {
        match mr.state()? {
            "MERGED" => Some(Self::Merged),
            "CLOSED" => Some(Self::Closed),
            "OPENED" | "UNDER_DEV" | "UNDER_REVIEW" | "TO_BE_MERGED" => Some(Self::Opened),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Choice {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ListOrder {
    #[default]
    UpdatedDesc,
    UpdatedAsc,
    CreatedDesc,
    CreatedAsc,
}
impl ListOrder {
    pub fn params(self) -> (&'static str, &'static str) {
        match self {
            Self::UpdatedDesc => ("updated_at", "desc"),
            Self::UpdatedAsc => ("updated_at", "asc"),
            Self::CreatedDesc => ("created_at", "desc"),
            Self::CreatedAsc => ("created_at", "asc"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ListOptions {
    pub order: ListOrder,
    pub from: Option<String>,
    pub through: Option<String>,
}
impl ListOptions {
    pub fn validate(&self) -> ResultOf<()> {
        let parse = |s: &str| {
            chrono::DateTime::parse_from_rfc3339(s)
                .map_err(|_| tr("Invalid creation date", "无效的创建日期").to_owned())
        };
        let from = self.from.as_deref().map(parse).transpose()?;
        let through = self.through.as_deref().map(parse).transpose()?;
        if from.zip(through).is_some_and(|(a, b)| a > b) {
            return Err(tr("End date precedes start date", "结束日期不能早于开始日期").into());
        }
        Ok(())
    }
    fn is_default(&self) -> bool {
        self == &Self::default()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ListQuery {
    #[serde(default, skip_serializing_if = "ListOptions::is_default")]
    pub options: ListOptions,
    pub scope: Filter,
    pub state: ListState,
    pub search: String,
    pub authors: Vec<Choice>,
    pub reviewers: Vec<Choice>,
    pub kinds: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    pub target: Option<String>,
    pub labels: Vec<Choice>,
}

impl ListQuery {
    pub fn opened(scope: Filter) -> Self {
        Self {
            scope,
            state: ListState::Opened,
            ..Self::default()
        }
    }

    pub fn local_filter(&self) -> bool {
        self.scope == Filter::Pending
            || self.source.is_some()
            || self.target.is_some()
            || !self.kinds.is_empty()
    }

    pub fn matches_basic(&self, mr: &Mr, uid: &str) -> bool {
        (self.state == ListState::All || ListState::of(mr) == Some(self.state))
            && (self.scope != Filter::Mine || mr.author.user_id.as_deref() == Some(uid))
            && (self.scope != Filter::Pending || mr.pending(uid))
            && (self.authors.is_empty()
                || self
                    .authors
                    .iter()
                    .any(|a| mr.author.user_id.as_ref() == Some(&a.id)))
            && (self.reviewers.is_empty()
                || mr.reviewers.iter().flatten().any(|p| {
                    self.reviewers
                        .iter()
                        .any(|r| p.user_id.as_ref() == Some(&r.id))
                }))
            && self.source.as_ref().is_none_or(|s| {
                *s == mr.source_branch && mr.source_project_id == mr.target_project_id
            })
            && self.target.as_ref().is_none_or(|t| *t == mr.target_branch)
    }

    pub fn matches_kind(&self, mr: &Mr) -> bool {
        self.kinds.is_empty() || self.kinds.iter().any(|k| mr.state() == Some(k))
    }

    pub fn matches_labels(&self, mr: &Mr) -> bool {
        self.labels.is_empty()
            || mr
                .labels
                .iter()
                .flatten()
                .any(|tag| self.labels.iter().any(|l| tag.id == l.id))
    }

    pub fn matches(&self, mr: &Mr, uid: &str) -> bool {
        self.matches_basic(mr, uid) && self.matches_kind(mr) && self.matches_labels(mr)
    }
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct LabelRef {
    pub id: String,
}
