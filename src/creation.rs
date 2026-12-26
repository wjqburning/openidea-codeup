//! A keyed editor tab owns the draft's repository and the data offered in its pickers.
mod local;
mod remote;
use crate::{
    ResultOf,
    api::{
        Api, BranchComparison, CommitSummary, CreateError, NewMr, PAGE, TemplateCatalog,
        is_full_sha,
    },
    model::Mr,
    tr,
};
pub(crate) use remote::OptionsPage;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

#[derive(Default, Deserialize)]
pub struct Draft {
    pub source: String,
    pub target: String,
    pub title: String,
    pub description: String,
    #[serde(default)]
    pub reviewers: Vec<String>,
    #[serde(default)]
    pub(crate) wip: bool,
    #[serde(default)]
    pub(crate) ai_review: bool,
    #[serde(default)]
    pub(crate) labels: Vec<String>,
    #[serde(default)]
    pub(crate) work_items: Vec<String>,
}

impl Draft {
    pub fn payload(&self, repo: u64) -> NewMr<'_> {
        let title = self.title.trim();
        let has_wip = title
            .get(..5)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("[wip]"));
        NewMr {
            source_project_id: repo,
            target_project_id: repo,
            source_branch: &self.source,
            target_branch: &self.target,
            title: if self.wip && !has_wip && !title.is_empty() {
                format!("[wip] {title}")
            } else {
                title.into()
            },
            description: &self.description,
            reviewer_user_ids: self.reviewers.iter().map(String::as_str).collect(),
            trigger_ai_review: self.ai_review,
            work_item_ids: self.work_items.join(","),
        }
    }
}

impl BranchComparison {
    // Codeup central defaults. Exact limits are inclusive.
    pub(crate) fn ai_review_limit(&self) -> Option<String> {
        let files = self.diffs.len();
        let changes = &self.lines;
        let commits = self.commits.len() as u64;
        const FILES: usize = 200;
        const LINES: u64 = 20_000;
        const COMMITS: u64 = 1_000;
        let mut reasons = Vec::new();
        let lines = changes.added.saturating_add(changes.deleted);
        if files > FILES {
            reasons.push(format!(
                "{} ({files}/{FILES})",
                tr("Too many changed files", "变更文件数超过限制")
            ));
        }
        if lines > LINES {
            let minimum = if changes.incomplete { "≥" } else { "" };
            reasons.push(format!(
                "{} ({minimum}{lines}/{LINES})",
                tr("Too many changed lines", "变更行数超过限制")
            ));
        }
        if commits > COMMITS {
            reasons.push(format!(
                "{} ({commits}/{COMMITS})",
                tr("Too many commits", "提交数超过限制")
            ));
        }
        (!reasons.is_empty()).then(|| reasons.join(tr(". ", "；")) + tr(".", "。"))
    }
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "camelCase")]
pub(crate) enum Action {
    CheckDuplicate {
        source: String,
        target: String,
    },
    OpenExisting {
        source: String,
        target: String,
        number: u64,
    },
    LocalForm,
    SaveForm {
        form: Option<local::Form>,
    },
    SelectBranch {
        name: String,
        sha: Option<String>,
    },
    Branches {
        page: usize,
        query: String,
    },
    ReviewerPage {
        page: usize,
        query: String,
    },
    RecentReviewers,
    ListTemplates,
    TemplateText {
        path: String,
    },
    Markdown {
        text: String,
    },
    Projects {
        page: usize,
        query: String,
    },
    ProjectWorkItems {
        project: String,
        page: usize,
        query: String,
    },
    Labels {
        page: usize,
        query: String,
    },
    #[serde(rename_all = "camelCase")]
    SaveLabel {
        label_id: Option<String>,
        name: String,
        color: String,
        description: String,
    },
    WorkItem {
        query: String,
    },
    CommitNotes {
        source: String,
        target: String,
    },
    AttachLabels,
    RetryLabels,
    OpenCreated,
    OpenProjex,
    OpenAiReviewDocs,
    #[serde(rename_all = "camelCase")]
    CheckConflicts {
        source: String,
        target: String,
        source_sha: String,
        target_sha: String,
    },
    CopySha {
        sha: String,
    },
    Compare {
        source: String,
        target: String,
        list: CompareList,
        offset: usize,
    },
    CommitDetails {
        source: String,
        target: String,
        sha: String,
    },
    PreviewCommit {
        source: String,
        target: String,
        sha: String,
    },
    OpenCommit {
        source: String,
        target: String,
        sha: String,
    },
    Submit {
        draft: Draft,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum CompareList {
    Commits,
    Files,
}

pub(crate) struct DraftReview {
    api: Api,
    left: String,
    right: String,
    bases: Vec<String>,
    pub files: crate::tree::Files,
    pub status: String,
    pub source: String,
    pub target: String,
}

impl DraftReview {
    pub fn preview(
        &mut self,
        key: &str,
    ) -> ResultOf<(&crate::model::Change, &crate::model::TextPair)> {
        let index = self
            .files
            .keys
            .iter()
            .position(|v| v == key)
            .ok_or_else(stale_comparison)?;
        self.files.preview(index, |change| {
            self.api.snapshot(
                (self.api.repo, &self.left),
                (self.api.repo, &self.right),
                change,
                || Ok(self.bases.clone()),
            )
        })
    }
}

struct CommitPreview {
    revision: u32,
    parent: String,
    sha: String,
    diffs: Vec<crate::model::Change>,
}

// Browsing newer results must not change the commit used by an open comparison.
struct BranchTip {
    selected: Option<String>,
    listed: Option<String>,
}

impl BranchTip {
    fn new(sha: Option<String>) -> Self {
        Self {
            selected: sha.clone(),
            listed: sha,
        }
    }
}

pub(crate) struct Session {
    api: Api,
    branches: HashMap<String, BranchTip>,
    pub(crate) reviewers: HashSet<String>,
    pub(crate) labels: HashSet<String>,
    pub(crate) work_items: HashSet<String>,
    projects: HashSet<String>,
    templates: Option<TemplateCatalog>,
    pending_labels: Vec<String>,
    label_error: Option<String>,
    wip_unconfirmed: bool,
    comparison: Option<(String, String, BranchComparison)>,
    comparison_id: u32,
    preview: Option<(u32, DraftReview)>,
    last_revision: u32,
    commit: Option<CommitPreview>,
    unconfirmed: bool,
    existing: Option<Mr>,
    pub(crate) created: Option<Mr>,
}

impl Session {
    pub(crate) fn new(api: Api) -> Self {
        Self {
            api,
            branches: HashMap::new(),
            reviewers: HashSet::new(),
            labels: HashSet::new(),
            work_items: HashSet::new(),
            projects: HashSet::new(),
            templates: None,
            pending_labels: vec![],
            label_error: None,
            wip_unconfirmed: false,
            comparison: None,
            comparison_id: 0,
            preview: None,
            last_revision: 0,
            commit: None,
            unconfirmed: false,
            existing: None,
            created: None,
        }
    }

    #[cfg(test)]
    pub(crate) fn handle(&mut self, action: Action) -> ResultOf<Value> {
        self.handle_in(action, None)
    }

    fn has_revision(&self, revision: u32) -> bool {
        revision != 0
            && (revision == self.comparison_id
                || self.commit.as_ref().is_some_and(|c| c.revision == revision))
    }

    pub(crate) fn draft_review(&mut self, revision: u32) -> ResultOf<&mut DraftReview> {
        if !self.has_revision(revision) {
            return Err(stale_comparison());
        }
        if self.preview.as_ref().is_none_or(|(id, _)| *id != revision) {
            let draft = self.review(revision)?;
            self.preview = Some((revision, draft));
        }
        self.preview
            .as_mut()
            .map(|(_, draft)| draft)
            .ok_or_else(stale_comparison)
    }

    pub(crate) fn handle_in(
        &mut self,
        action: Action,
        ctx: Option<&openidea_plugin::Invocation>,
    ) -> ResultOf<Value> {
        match action {
            Action::LocalForm | Action::SaveForm { .. } => Err(stale_comparison()),
            Action::SelectBranch { name, sha } => {
                let tip = self
                    .branches
                    .get_mut(&name)
                    .filter(|tip| tip.listed == sha)
                    .ok_or_else(stale_comparison)?;
                tip.selected = sha;
                self.existing = None;
                // Equal branches don't trigger a new comparison to retire the old one.
                self.comparison = None;
                self.comparison_id = 0;
                self.preview = None;
                self.commit = None;
                Ok(Value::Null)
            }
            pick @ (Action::Branches { .. }
            | Action::ReviewerPage { .. }
            | Action::Labels { .. }) => {
                let page = crate::reads::immediate(OptionsPage::load(
                    &self.api,
                    &crate::reads::Read::Inline,
                    pick,
                ))?;
                self.apply_options(page)
            }
            read @ (Action::RecentReviewers
            | Action::ListTemplates
            | Action::TemplateText { .. }
            | Action::PreviewCommit { .. }) => {
                let plan = remote::FormRead::prepare(self, read)?;
                crate::reads::immediate(plan.load(&self.api, &crate::reads::Read::Inline))?
                    .apply(self)
            }
            Action::Markdown { text } => {
                crate::markdown::render(&text).map(|html| json!({ "html": html }))
            }
            Action::Projects { page, query } => {
                let rows = self.api.projects(page, query.trim())?;
                self.projects.extend(
                    rows.iter()
                        .filter(|row| !row.id.is_empty() && !row.name.is_empty())
                        .map(|row| row.id.clone()),
                );
                Ok(json!({ "more": rows.len() >= PAGE, "rows": rows }))
            }
            Action::ProjectWorkItems {
                project,
                page,
                query,
            } => {
                if !self.projects.contains(&project) {
                    return Err(tr(
                        "Choose a project from the search results.",
                        "请从搜索结果中选择项目。",
                    )
                    .into());
                }
                let rows = self.api.project_work_items(&project, page, query.trim())?;
                self.work_items.extend(
                    rows.iter()
                        .filter(|row| !row.id.is_empty() && !row.id.contains(','))
                        .map(|row| row.id.clone()),
                );
                Ok(json!({ "more": rows.len() >= PAGE && page < 10_000 / PAGE, "rows": rows }))
            }
            Action::SaveLabel {
                label_id: id,
                name,
                color,
                description,
            } => {
                if id.as_ref().is_some_and(|key| !self.labels.contains(key)) {
                    return Err(tr(
                        "Choose a label from this repository.",
                        "请从当前仓库选择类标。",
                    )
                    .into());
                }
                let label = self
                    .api
                    .save_label(id.as_deref(), &name, &description, &color)?;
                self.labels.insert(label.id.clone());
                Ok(json!(label))
            }
            Action::OpenProjex => {
                openidea_plugin::host::open_url("https://devops.aliyun.com/projex/")
                    .map_err(|e| e.to_string())?;
                Ok(json!(null))
            }
            Action::OpenAiReviewDocs => {
                openidea_plugin::host::open_url(
                    "https://help.aliyun.com/zh/yunxiao/user-guide/ai-intelligent-code-review",
                )
                .map_err(|e| e.to_string())?;
                Ok(json!(null))
            }
            Action::WorkItem { query } => {
                let item = self.api.work_item(query.trim())?;
                self.work_items.insert(item.id.clone());
                Ok(json!(item))
            }
            Action::CommitNotes { source, target } => {
                let comparison = self.comparison(&source, &target)?;
                let mut notes = String::new();
                let mut length = 0;
                for title in comparison.commits.iter().filter_map(|c| c.title.as_deref()) {
                    let title = title.lines().next().unwrap_or("").trim();
                    if title.is_empty() {
                        continue;
                    }
                    length += title.chars().count() + 3;
                    if length > crate::api::MAX_DESCRIPTION_CHARS {
                        return Err(tr(
                            "The commit list exceeds the description limit. Copy individual titles from the Commits tab.",
                            "提交说明超过描述字数限制，可在「提交列表」中复制单条标题。",
                        ).into());
                    }
                    notes.push_str("- ");
                    notes.push_str(title);
                    notes.push('\n');
                }
                Ok(json!({ "text": notes }))
            }
            Action::AttachLabels => self.attach_pending_labels(self.label_error.is_some()),
            Action::RetryLabels => self.attach_pending_labels(true),
            Action::OpenCreated => self
                .receipt()
                .ok_or_else(|| "No created merge request".into()),
            Action::Compare {
                source,
                target,
                list,
                offset,
            } => {
                let comparison = self.comparison(&source, &target)?;
                let rows: Vec<Value> = match list {
                    CompareList::Commits => comparison.commits.iter().skip(offset).take(PAGE)
                        .map(|c| json!({
                            "id": bounded(&c.id, 64),
                            "title": bounded(c.title.as_deref().unwrap_or_default(), 256),
                            "authorName": bounded(c.author_name.as_deref().unwrap_or_default(), 100),
                            "committedDate": bounded(c.committed_date.as_deref().unwrap_or_default(), 48),
                            "canOpen": is_full_sha(&c.id),
                            "hasMessage": !c.body().is_empty()
                        })).collect(),
                    CompareList::Files => vec![],
                };
                let totals = &comparison.lines;
                let mut response = json!({
                    "commits": comparison.commits.len(), "files": comparison.diffs.len(), "rows": rows,
                    "aiReviewLimit": comparison.ai_review_limit(),
                    "lineCounts": (!totals.incomplete).then(|| json!({ "added": totals.added, "deleted": totals.deleted }))
                });
                response["revision"] = json!(self.comparison_id);
                Ok(response)
            }
            Action::CommitDetails {
                source,
                target,
                sha,
            } => {
                let commit = self.comparison_commit(&source, &target, &sha)?;
                Ok(json!({ "message": commit.body() }))
            }
            Action::CheckConflicts {
                source,
                target,
                source_sha,
                target_sha,
            } => {
                self.validate_branches(&source, &target)?;
                if self.branches[&source].selected.as_ref() != Some(&source_sha)
                    || self.branches[&target].selected.as_ref() != Some(&target_sha)
                    || !is_full_sha(&source_sha)
                    || !is_full_sha(&target_sha)
                {
                    return Err(stale_comparison());
                }
                let project = ctx.and_then(|ctx| ctx.project()).ok_or_else(|| {
                    tr(
                        "Open the local repository to check for conflicts.",
                        "请打开对应的本地仓库后检测冲突。",
                    )
                    .to_owned()
                })?;
                let conflicts =
                    crate::conflict::check(&project, &self.api, &target_sha, &source_sha)?;
                Ok(json!({ "conflicts": conflicts }))
            }
            Action::CopySha { sha } => {
                if !is_full_sha(&sha) {
                    return Err(stale_comparison());
                }
                openidea_plugin::host::copy_to_clipboard(&sha)
                    .inspect_err(crate::permission_hint)
                    .map_err(|error| error.to_string())?;
                Ok(json!(null))
            }
            Action::OpenCommit {
                source,
                target,
                sha,
            } => {
                let commit = self.comparison_commit(&source, &target, &sha)?;
                let url = self.api.commit_web_url(commit)?;
                openidea_plugin::host::open_url(&url).map_err(|error| error.to_string())?;
                Ok(json!(null))
            }
            Action::CheckDuplicate { .. } | Action::OpenExisting { .. } => Err(stale_comparison()),
            Action::Submit { draft } => self.submit(&draft),
        }
    }

    fn validate_branches(&self, source: &str, target: &str) -> ResultOf<()> {
        if source == target
            || source.is_empty()
            || target.is_empty()
            || !self.branches.contains_key(source)
            || !self.branches.contains_key(target)
        {
            return Err(tr(
                "Choose different source and target branches from Codeup.",
                "请从云效选择不同的源分支和目标分支。",
            )
            .into());
        }
        Ok(())
    }

    fn next_revision(&mut self) -> ResultOf<u32> {
        self.last_revision = self
            .last_revision
            .checked_add(1)
            .ok_or_else(stale_comparison)?;
        Ok(self.last_revision)
    }

    fn store_comparison(
        &mut self,
        source: &str,
        target: &str,
        comparison: BranchComparison,
    ) -> ResultOf<()> {
        self.comparison_id = self.next_revision()?;
        self.preview = None;
        self.commit = None;
        self.comparison = Some((source.to_owned(), target.to_owned(), comparison));
        Ok(())
    }

    fn comparison(&mut self, source: &str, target: &str) -> ResultOf<&BranchComparison> {
        self.validate_branches(source, target)?;
        if self.matching_comparison(source, target).is_none() {
            let comparison = self.api.compare_branches(source, target)?;
            self.store_comparison(source, target, comparison)?;
        }
        Ok(&self.comparison.as_ref().expect("comparison just loaded").2)
    }

    pub(crate) fn review(&self, revision: u32) -> ResultOf<DraftReview> {
        let (source, target, comparison) = self.comparison.as_ref().ok_or_else(stale_comparison)?;
        let reference = |name: &String| {
            self.branches
                .get(name)
                .and_then(|tip| tip.selected.clone())
                .filter(|value| !value.is_empty())
                .unwrap_or_else(|| name.clone())
        };
        let (left, right, bases, diffs, from, to) = if self.comparison_id == revision {
            let left = reference(target);
            let right = reference(source);
            let bases = crate::api::boundary_parents(
                comparison
                    .commits
                    .iter()
                    .map(|c| (c.id.as_str(), c.parent_ids.as_slice())),
                &left,
                &right,
            );
            (
                left,
                right,
                bases,
                &comparison.diffs,
                target.as_str(),
                source.as_str(),
            )
        } else {
            let c = self
                .commit
                .as_ref()
                .filter(|c| c.revision == revision)
                .ok_or_else(stale_comparison)?;
            (
                c.parent.clone(),
                c.sha.clone(),
                Vec::new(),
                &c.diffs,
                &c.parent[..8],
                &c.sha[..8],
            )
        };
        let repo_id = self.api.repo.to_string();
        let revision_id = revision.to_string();
        let files = crate::tree::Files::build(diffs.clone(), |change| {
            change.snapshot_key(&[&self.api.org, &repo_id, &left, &right, &revision_id])
        })?;
        let lines = &comparison.lines;
        let mut status = format!(
            "{} {} · {to} → {from}",
            files.changes.len(),
            tr("files", "个文件")
        );
        if revision == self.comparison_id && !lines.incomplete {
            status.push_str(&format!("  +{} −{}", lines.added, lines.deleted));
        }
        Ok(DraftReview {
            api: self.api.clone(),
            left,
            right,
            bases,
            files,
            status,
            source: to.into(),
            target: from.into(),
        })
    }

    fn receipt(&self) -> Option<Value> {
        self.created.as_ref().map(|mr| {
            let mut result = json!({ "created": mr.local_id });
            if !self.pending_labels.is_empty() {
                result["labelsPending"] = json!(true);
            }
            if let Some(error) = &self.label_error {
                result["labelError"] = json!(error);
            }
            if self.wip_unconfirmed {
                result["wipUnconfirmed"] = json!(true);
            }
            result
        })
    }

    fn attach_pending_labels(&mut self, retry: bool) -> ResultOf<Value> {
        let mr = self.created.as_ref().ok_or("No created merge request")?;
        if !self.pending_labels.is_empty() {
            self.label_error = self
                .api
                .attach_labels(mr, &self.pending_labels, retry)
                .err();
            if self.label_error.is_none() {
                self.pending_labels.clear();
            }
        }
        Ok(self.receipt().expect("existing merge request"))
    }

    fn matching_comparison(&self, source: &str, target: &str) -> Option<&BranchComparison> {
        self.comparison
            .as_ref()
            .filter(|(s, t, _)| s == source && t == target)
            .map(|(_, _, c)| c)
    }

    fn comparison_commit(&self, source: &str, target: &str, sha: &str) -> ResultOf<&CommitSummary> {
        self.matching_comparison(source, target)
            .and_then(|comparison| comparison.commits.iter().find(|commit| commit.id == sha))
            .ok_or_else(stale_comparison)
    }

    fn submit(&mut self, draft: &Draft) -> ResultOf<Value> {
        if let Some(receipt) = self.receipt() {
            return Ok(receipt);
        }
        if self.unconfirmed {
            return Ok(json!({ "unconfirmed": true }));
        }
        let repo = self.api.repo;
        let payload = draft.payload(repo);
        payload.validate(repo)?;
        let _task =
            openidea_plugin::host::begin_task(tr("Create merge request", "创建合并请求"), false);
        self.validate_branches(&draft.source, &draft.target)?;
        if draft.ai_review
            && let Some(reason) = self
                .comparison(&draft.source, &draft.target)?
                .ai_review_limit()
        {
            return Err(reason);
        }
        for (picked, offered, error) in [
            (
                &draft.reviewers,
                &self.reviewers,
                tr(
                    "Choose reviewers from the search results.",
                    "请从搜索结果中选择评审人。",
                ),
            ),
            (
                &draft.labels,
                &self.labels,
                tr(
                    "Choose labels from the repository.",
                    "请从代码库中选择类标。",
                ),
            ),
            (
                &draft.work_items,
                &self.work_items,
                tr(
                    "Look up each work item before linking it.",
                    "请查询并确认要关联的工作项。",
                ),
            ),
        ] {
            let unique: HashSet<_> = picked.iter().collect();
            if unique.len() != picked.len()
                || unique
                    .iter()
                    .any(|id| id.is_empty() || !offered.contains(*id))
            {
                return Err(error.into());
            }
        }
        match self.api.create(&payload) {
            Ok(mr) => {
                self.wip_unconfirmed = draft.wip && mr.state() != Some("UNDER_DEV");
                self.api.remember_items(&mr, &draft.work_items, None);
                self.created = Some(mr);
                // Send the creation receipt before starting the separate label write.
                self.pending_labels.clone_from(&draft.labels);
                Ok(self.receipt().expect("creation confirmed"))
            }
            Err(CreateError::Rejected(error)) => Err(error),
            Err(CreateError::Unconfirmed) => {
                self.unconfirmed = true;
                Ok(json!({ "unconfirmed": true }))
            }
        }
    }
}

fn template_required() -> String {
    tr(
        "Choose a template from the repository list.",
        "请从代码库模板列表中选择模板。",
    )
    .into()
}

fn stale_comparison() -> String {
    tr(
        "Comparison changed. Reload the preview.",
        "比较已变更，请重新加载预览。",
    )
    .into()
}

fn bounded(s: &str, bytes: usize) -> &str {
    &s[..s.floor_char_boundary(s.len().min(bytes))]
}

pub(crate) enum Origin {
    Existing,
    Created,
}

mod editor {
    use super::*;
    use openidea_plugin::{
        Error, Invocation, host,
        views::{ViewEvent, WebTab},
    };
    use std::cell::{Cell, RefCell};

    pub(crate) const TAB: &str = "create-mr";
    type OpenRequest = Box<dyn Fn(Mr, Origin) -> Result<(), Error>>;

    struct Editor {
        session: Session,
        local: local::Local,
        open_request: Option<OpenRequest>,
    }

    thread_local! {
        static NEXT_KEY: Cell<u64> = const { Cell::new(0) };
        static EDITORS: RefCell<HashMap<String, Editor>> = RefCell::new(HashMap::new());
    }

    pub(crate) fn new_key(session: &str) -> String {
        NEXT_KEY.with(|next| {
            let id = next.get();
            next.set(id + 1);
            // A restored WebView can outlive this counter and its original account.
            format!("new-mr-{session}-{id}")
        })
    }

    pub(crate) fn open(
        key: &str,
        api: &Api,
        source: Option<crate::api::Branch>,
        open_request: impl Fn(Mr, Origin) -> Result<(), Error> + 'static,
    ) -> Result<(), Error> {
        use sha2::{Digest, Sha256};
        // Branch commands must never replace a draft started in the inbox.
        let branch_key = source.as_ref().map(|b| {
            let scope = json!([key, b.name]);
            format!("new-mr-{:x}", Sha256::digest(scope.to_string()))
        });
        let key = branch_key.as_deref().unwrap_or(key);
        let mut title = tr("New merge request", "新建合并请求").to_owned();
        let mut current = None;
        if let Some(entry) = &api.checkout {
            title.push_str(&format!(" · {}", entry.directory()));
            if source.is_none() {
                let project = host::invoking_project().ok_or(Error::Stale)?;
                current = entry.info(&project).map_err(Error::Failed)?.branch;
            }
        }
        let mut tab = WebTab::new(TAB, key, &title);
        tab.params =
            Some(json!({"locale":host::locale(),"sample":api.demo(), "source":source, "currentBranch":current, "repository":api.checkout.as_ref().map(|r| r.caption())}).to_string());
        host::open_web_tab(&tab)?;
        EDITORS.with(|editors| {
            editors
                .borrow_mut()
                .entry(key.to_owned())
                .or_insert_with(|| {
                    let mut session = Session::new(api.clone());
                    let local = local::Local::new(api, source.as_ref().map(|b| b.name.as_str()));
                    if let Some(source) = source {
                        session.branches.insert(
                            source.name,
                            BranchTip::new(source.commit.map(|commit| commit.id)),
                        );
                    }
                    Editor {
                        session,
                        local,
                        open_request: Some(Box::new(open_request)),
                    }
                });
        });
        Ok(())
    }

    #[derive(Deserialize)]
    struct Request {
        id: u32,
        #[serde(flatten)]
        action: Action,
    }

    pub(crate) fn with_draft<T>(
        key: &str,
        revision: u32,
        f: impl FnOnce(&mut DraftReview) -> T,
    ) -> Option<T> {
        EDITORS.with(|editors| {
            let mut editors = editors.borrow_mut();
            let session = &mut editors.get_mut(key)?.session;
            Some(f(session.draft_review(revision).ok()?))
        })
    }

    fn with_session<T>(key: &str, apply: impl FnOnce(&mut Session) -> ResultOf<T>) -> ResultOf<T> {
        EDITORS.with_borrow_mut(|editors| {
            let editor = editors.get_mut(key).ok_or_else(stale_comparison)?;
            apply(&mut editor.session)
        })
    }

    pub(crate) fn handle(event: ViewEvent, ctx: &Invocation) -> Result<(), Error> {
        use crate::reads::{Lane, Owner};
        if let Some(key) = event.tab_closed() {
            Owner::Tab(TAB, key.clone()).cancel(&[]);
            EDITORS.with(|editors| editors.borrow_mut().remove(&key));
        }
        if let Some(message) = event.tab_message() {
            let request: Request = serde_json::from_str(&message.text)
                .map_err(|_| Error::Failed("Invalid creation form message".into()))?;
            let key = message.key.clone();
            let owner = Owner::Tab(TAB, key.clone());
            let Ok(api) = with_session(&key, |s| Ok(s.api.clone())) else {
                // Legacy tab keys do not identify the account or repository. Only
                // an explicit reopen can safely bind a saved form to its owner.
                let id = request.id;
                let reply = if matches!(request.action, Action::LocalForm) {
                    json!({"id":id,"data":{"expired":true}})
                } else {
                    let error = tr(
                        "Reopen the form from the same Codeup repository and branch.",
                        "请从原 Codeup 仓库和分支重新打开新建页。",
                    );
                    json!({"id":id,"error":error})
                };
                return crate::view::send_reply(TAB, &key, id, reply);
            };
            if let Some(lane) = remote::FormRead::lane(&request.action) {
                owner.start(lane, request.id, |io| async move {
                    let plan =
                        with_session(&key, |s| remote::FormRead::prepare(s, request.action))?;
                    let data = plan.load(&api, &io).await?;
                    with_session(&key, |s| data.apply(s))
                });
                return Ok(());
            }
            if let Some(lane) = OptionsPage::lane(&request.action) {
                owner.start(lane, request.id, |io| async move {
                    let page = OptionsPage::load(&api, &io, request.action).await?;
                    with_session(&key, |s| s.apply_options(page))
                });
                return Ok(());
            }
            if matches!(
                request.action,
                Action::SelectBranch { .. } | Action::Submit { .. }
            ) {
                owner.cancel(&[Lane::Compare, Lane::CommitPreview, Lane::Duplicate]);
            }
            if let Action::Compare { source, target, .. } | Action::CommitNotes { source, target } =
                &request.action
            {
                let (source, target) = (source.clone(), target.clone());
                owner.start(Lane::Compare, request.id, |io| async move {
                    let cached = with_session(&key, |s| {
                        s.validate_branches(&source, &target)?;
                        Ok(s.matching_comparison(&source, &target).is_some())
                    })?;
                    if !cached {
                        let comparison = api.read_compare_branches(&io, &source, &target).await?;
                        with_session(&key, |s| s.store_comparison(&source, &target, comparison))?;
                    }
                    with_session(&key, |s| s.handle_in(request.action, None))
                });
                return Ok(());
            }
            if let Action::OpenExisting {
                source,
                target,
                number,
            } = &request.action
            {
                let result = EDITORS.with_borrow(|editors| {
                    let editor = editors.get(&key).ok_or_else(stale_comparison)?;
                    let mr = editor
                        .session
                        .existing
                        .as_ref()
                        .filter(|m| {
                            m.local_id == *number
                                && m.source_branch == *source
                                && m.target_branch == *target
                        })
                        .ok_or_else(stale_comparison)?;
                    let open = editor.open_request.as_ref().ok_or_else(stale_comparison)?;
                    open(mr.clone(), Origin::Existing).map_err(|e| e.to_string())?;
                    Ok::<_, String>(Value::Null)
                });
                owner.reply(request.id, result);
                return Ok(());
            }
            let (result, completion) = EDITORS.with(|editors| {
                let mut editors = editors.borrow_mut();
                let editor = editors.get_mut(&message.key).ok_or(Error::Stale)?;
                let explicit_open = matches!(request.action, Action::OpenCreated);
                let should_open = matches!(
                    request.action,
                    Action::Submit { .. }
                        | Action::AttachLabels
                        | Action::RetryLabels
                        | Action::OpenCreated
                );
                let result = match request.action {
                    Action::LocalForm => editor.local.restore(&mut editor.session),
                    Action::SaveForm { form } => editor.local.save(&editor.session, form),
                    other => editor.session.handle_in(other, Some(ctx)),
                };
                if should_open && (editor.session.created.is_some() || editor.session.unconfirmed) {
                    editor.local.finish(&editor.session);
                }
                let ready = should_open
                    && editor.session.created.is_some()
                    && (explicit_open
                        || (editor.session.pending_labels.is_empty()
                            && !editor.session.wip_unconfirmed));
                let completion = if ready {
                    editor
                        .session
                        .created
                        .clone()
                        .zip(editor.open_request.take())
                } else {
                    None
                };
                Ok::<_, Error>((result, completion))
            })?;
            let response = match result {
                Ok(data) => json!({ "id": request.id, "data": data }),
                Err(error) => json!({ "id": request.id, "error": error }),
            };
            crate::view::send_reply(TAB, &message.key, request.id, response)?;
            if let Some((mr, open_created)) = completion
                && open_created(mr, Origin::Created).is_ok()
            {
                host::close_web_tab(TAB, &message.key)?;
            }
        }
        Ok(())
    }
}

pub(crate) use editor::{TAB, handle, new_key, open, with_draft};
