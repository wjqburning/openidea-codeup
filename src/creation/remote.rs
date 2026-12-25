use super::*;
use crate::{
    api::{Branch, Member, RepositoryLabel},
    reads::{Lane, Read},
};

pub(crate) enum OptionsPage {
    Branches(Vec<Branch>),
    Members(Vec<Member>, bool),
    Labels(Vec<RepositoryLabel>),
}

impl OptionsPage {
    pub(crate) fn lane(action: &Action) -> Option<Lane> {
        match action {
            Action::Branches { page: 1, query } if query.trim().is_empty() => {
                Some(Lane::InitialBranches)
            }
            Action::Branches { .. } => Some(Lane::Branches),
            Action::ReviewerPage { .. } => Some(Lane::Members),
            Action::Labels { .. } => Some(Lane::Labels),
            _ => None,
        }
    }

    pub(crate) async fn load(api: &Api, io: &Read, action: Action) -> ResultOf<Self> {
        Ok(match action {
            Action::Branches { page, query } => {
                Self::Branches(api.read_branches(io, page, query.trim()).await?)
            }
            Action::ReviewerPage { page, query } => {
                let (rows, more) = Self::reviewer_candidates(api, io, page, &query).await?;
                Self::Members(rows, more)
            }
            Action::Labels { page, query } => {
                Self::Labels(api.read_repository_labels(io, page, query.trim()).await?)
            }
            _ => return Err("Unknown picker".into()),
        })
    }

    // An empty reviewer search must not offer the entire organization for assignment.
    async fn reviewer_candidates(
        api: &Api,
        io: &Read,
        page: usize,
        query: &str,
    ) -> ResultOf<(Vec<crate::api::Member>, bool)> {
        let query = query.trim();
        if !(1..=1000).contains(&page) || query.len() > 1024 || (query.is_empty() && page != 1) {
            return Err("Invalid reviewer page".into());
        }
        let mut rows = if query.is_empty() {
            api.read_repository_members(io).await?
        } else {
            api.read_members(io, page, query).await?
        };
        let more = !query.is_empty() && rows.len() >= PAGE && page < 1000;
        let mut seen = HashSet::new();
        rows.retain(|m| {
            !m.name.is_empty() && !m.user_id.is_empty() && seen.insert(m.user_id.clone())
        });
        Ok((rows, more))
    }
}
impl Session {
    pub(crate) fn apply_options(&mut self, page: OptionsPage) -> ResultOf<Value> {
        match page {
            OptionsPage::Branches(rows) => {
                for branch in &rows {
                    let sha = branch.commit.as_ref().map(|commit| commit.id.clone());
                    if let Some(tip) = self.branches.get_mut(&branch.name) {
                        tip.listed = sha;
                    } else {
                        self.branches
                            .insert(branch.name.clone(), BranchTip::new(sha));
                    }
                }
                Ok(json!({ "more": rows.len() >= PAGE, "rows": rows }))
            }

            OptionsPage::Members(members, more) => {
                let rows: Vec<_> = members
                    .into_iter()
                    .map(|member| {
                        self.reviewers.insert(member.user_id.clone());
                        member.picker_row()
                    })
                    .collect();
                Ok(json!({"rows":rows,"more":more,"viewer":self.api.uid}))
            }

            OptionsPage::Labels(rows) => {
                self.labels.extend(
                    rows.iter()
                        .filter(|label| !label.name.is_empty())
                        .map(|label| label.id.clone()),
                );
                Ok(
                    json!({ "more": rows.len() >= PAGE, "rows": rows, "colors": crate::api::LABEL_COLORS }),
                )
            }
        }
    }
}

// Copy only validated inputs before yielding the editor to other messages.
pub(super) enum FormRead {
    Duplicate(String, String),
    Recent,
    Catalog,
    Template(String, crate::api::TemplateFile),
    Commit {
        comparison: u32,
        parent: String,
        sha: String,
    },
}
pub(super) enum FormData {
    Duplicate(Option<Box<Mr>>, bool),
    Recent(Vec<Member>),
    Catalog(TemplateCatalog),
    Template(ResultOf<String>),
    Commit {
        comparison: u32,
        parent: String,
        sha: String,
        diffs: Vec<crate::model::Change>,
    },
}
impl FormRead {
    pub(super) fn lane(action: &Action) -> Option<Lane> {
        match action {
            Action::CheckDuplicate { .. } => Some(Lane::Duplicate),
            Action::RecentReviewers => Some(Lane::RecentReviewers),
            Action::ListTemplates | Action::TemplateText { .. } => Some(Lane::Templates),
            Action::PreviewCommit { .. } => Some(Lane::CommitPreview),
            _ => None,
        }
    }
    pub(super) fn prepare(s: &Session, action: Action) -> ResultOf<Self> {
        Ok(match action {
            Action::CheckDuplicate { source, target } if !s.api.demo() && s.created.is_none() => {
                s.validate_branches(&source, &target)?;
                Self::Duplicate(source, target)
            }
            Action::RecentReviewers => Self::Recent,
            Action::ListTemplates => Self::Catalog,
            Action::TemplateText { path } => {
                let catalog = s.templates.as_ref().ok_or_else(template_required)?;
                let file = catalog
                    .files
                    .iter()
                    .find(|f| f.path == path)
                    .ok_or_else(template_required)?;
                Self::Template(catalog.reference.clone(), file.clone())
            }
            Action::PreviewCommit {
                source,
                target,
                sha,
            } => {
                let commit = s.comparison_commit(&source, &target, &sha)?;
                let parent = crate::model::first_parent(&sha, &commit.parent_ids)?.to_owned();
                if !is_full_sha(&sha) || !is_full_sha(&parent) {
                    return Err(stale_comparison());
                }
                Self::Commit {
                    comparison: s.comparison_id,
                    parent,
                    sha,
                }
            }
            _ => return Err(stale_comparison()),
        })
    }
    pub(super) async fn load(self, api: &Api, io: &Read) -> ResultOf<FormData> {
        Ok(match self {
            Self::Duplicate(source, target) => {
                let list =
                    crate::inbox::RequestList::branch_matches(api, io, &source, Some(&target))
                        .await?;
                let found = list
                    .rows
                    .into_iter()
                    .find(|m| m.active() && m.target_project_id == api.repo);
                FormData::Duplicate(found.map(Box::new), list.more)
            }
            Self::Recent => FormData::Recent(api.read_recent_reviewers(io).await?),
            Self::Catalog => FormData::Catalog(api.templates(io).await?),
            Self::Template(reference, file) => {
                FormData::Template(api.template_text(io, &reference, &file).await)
            }
            Self::Commit {
                comparison,
                parent,
                sha,
            } => {
                let diffs = api
                    .read_exact_changes_in(io, api.repo, &parent, &sha)
                    .await?;
                FormData::Commit {
                    comparison,
                    parent,
                    sha,
                    diffs,
                }
            }
        })
    }
}
impl FormData {
    pub(super) fn apply(self, s: &mut Session) -> ResultOf<Value> {
        match self {
            Self::Duplicate(found, partial) => {
                s.existing = found.map(|m| *m);
                Ok(
                    json!({"partial":partial,"existing":s.existing.as_ref().map(|mr|json!({"number":mr.local_id,"title":mr.title}))}),
                )
            }
            Self::Recent(rows) => {
                s.reviewers
                    .extend(rows.iter().map(|member| member.user_id.clone()));
                Ok(json!(rows))
            }
            Self::Catalog(catalog) => {
                let result = json!({"reference":catalog.reference,"files":catalog.files});
                s.templates = Some(catalog);
                Ok(result)
            }
            Self::Template(result) => match result {
                Ok(text) => Ok(json!({"text":text})),
                Err(e) => {
                    s.templates = None;
                    Err(e)
                }
            },
            Self::Commit {
                comparison,
                parent,
                sha,
                diffs,
            } => {
                if s.comparison_id != comparison {
                    return Err(stale_comparison());
                }
                let revision = s.next_revision()?;
                s.commit = Some(CommitPreview {
                    revision,
                    parent,
                    sha,
                    diffs,
                });
                Ok(json!({"revision":revision}))
            }
        }
    }
}
