//! MCP tools scoped to the invoking project's Codeup checkouts.
//! Never accept a project path, remote URL, organization or arbitrary API path.
use crate::{
    Codeup, ResultOf,
    api::{Api, MrView, PAGE, Project, RequestLink},
    model::{Choice, Comment, Filter, ListQuery, ListState, Mr, Pair},
    reads::{Read, immediate},
    report,
    workspace::Workspace,
};
use openidea_plugin::{Error, Invocation, McpProvider};
use serde::Deserialize;
use serde_json::{Value, json};

mod confirmation;
mod diff;
mod history;
mod review;
mod write;
pub(crate) use confirmation::confirm;

#[derive(Deserialize)]
#[serde(untagged)]
enum Tool {
    Query(Query),
    Write(write::Write),
}
use openidea_plugin::ReviewSide;

#[cfg(test)]
mod tests;

#[derive(Deserialize)]
#[serde(
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Query {
    RepoList {},
    RepoMemberList {
        page: Option<usize>,
    },
    RepoLabelList {
        page: Option<usize>,
    },
    MrWriteStatus {
        request_id: String,
    },
    MrList {
        state: Option<String>,
        scope: Option<String>,
        search: Option<String>,
        source_branch: Option<String>,
        target_branch: Option<String>,
        #[serde(default)]
        reviewer_ids: Vec<String>,
        #[serde(default)]
        label_ids: Vec<String>,
        page: Option<usize>,
    },
    MrOpen {
        number: u64,
        view: Option<String>,
        path: Option<String>,
        line: Option<u32>,
        side: Option<ReviewSide>,
    },
    MrGet {
        number: u64,
    },
    MrListForCurrentBranch {},
    MrFileDiff(diff::DiffQuery),
    MrChangesSinceReview {
        number: u64,
        page: Option<usize>,
    },
    MrActivityList {
        number: u64,
        page: Option<usize>,
    },
    MrWorkItemList {
        number: u64,
        page: Option<usize>,
        #[serde(default)]
        work_item_ids: Vec<String>,
    },
    MrVersionList {
        number: u64,
        page: Option<usize>,
    },
    MrCommitList {
        number: u64,
        page: Option<usize>,
    },
    MrDraftList {
        number: u64,
        page: Option<usize>,
    },
    MrDraftCreate(review::Message),
    MrFileList {
        from_patch_set_id: Option<String>,
        to_patch_set_id: Option<String>,
        number: u64,
        page: Option<usize>,
    },
    MrCommentList {
        number: u64,
        page: Option<usize>,
        path: Option<String>,
        #[serde(default)]
        group_by_thread: bool,
        unresolved_only: Option<bool>,
    },
    MrChecksGet {
        number: u64,
        page: Option<usize>,
    },
}

const MR_NUMBERS: std::ops::RangeInclusive<u64> = 1..=9_007_199_254_740_991;

fn invalid() -> Error {
    Error::Invalid("Invalid Codeup tool or arguments".into())
}

impl McpProvider for Codeup {
    fn call(&mut self, tool: &str, arguments: &str, ctx: &Invocation) -> Result<String, Error> {
        let mut input: serde_json::Map<String, Value> =
            serde_json::from_str(arguments).map_err(|_| invalid())?;
        let checkout = input.remove("checkout");
        let tool: Tool = serde_json::from_value(json!({(tool):input})).map_err(|_| invalid())?;
        if ctx.project().is_none() {
            return Err(Error::Failed("Open a local project first".into()));
        }
        let mut workspace = Workspace::discover(ctx).map_err(Error::Failed)?;
        if matches!(tool, Tool::Query(Query::RepoList {})) {
            if checkout.is_some() {
                return Err(invalid());
            }
            let mut rows = Vec::new();
            for r in &workspace.entries {
                crate::api::catalog::repository_url(&r.path).map_err(Error::Failed)?;
                rows.push(json!({"checkout":r.id,"repository":r.path,"directory":r.directory()}));
            }
            if rows.is_empty()
                && let Some(Project::Connected { repo, .. }) =
                    workspace.project(ctx).map_err(Error::Failed)?
            {
                crate::api::catalog::repository_url(&repo).map_err(Error::Failed)?;
                rows.push(json!({"repository":repo}));
            }
            return Ok(json!({"repositories": rows}).to_string());
        }
        if let Some(id) = checkout {
            workspace
                .select(id.as_str().ok_or_else(invalid)?)
                .map_err(Error::Invalid)?;
        } else if workspace.entries.len() > 1 {
            return Err(Error::Invalid(
                "Choose a checkout returned by repo_list".into(),
            ));
        }
        let project = workspace
            .project(ctx)
            .map_err(Error::Failed)?
            .ok_or_else(|| Error::Failed("No Codeup remote found in this project".into()))?;
        let query = match tool {
            Tool::Write(write) => {
                return confirmation::request(ctx, project, write)
                    .map(|v| v.to_string())
                    .map_err(Error::Failed);
            }
            Tool::Query(Query::MrWriteStatus { request_id }) => {
                let api = immediate(connect(project)).map_err(Error::Failed)?;
                return confirmation::status(ctx, &api, &request_id)
                    .map(|v| v.to_string())
                    .map_err(Error::Failed);
            }
            Tool::Query(q) => q,
        };
        if let Query::MrOpen {
            number,
            view,
            path,
            line,
            side,
        } = query
        {
            use crate::view::inbox::{Destination, FileTarget};
            let view = view
                .as_deref()
                .unwrap_or(if path.is_some() { "files" } else { "overview" });
            if !MR_NUMBERS.contains(&number)
                || !matches!(
                    view,
                    "overview" | "files" | "checks" | "commits" | "unresolved"
                )
                || path
                    .as_deref()
                    .is_some_and(|p| view != "files" || !valid_path(p))
                || line == Some(0)
                || (line.is_some() && path.is_none())
                || (side.is_some() && line.is_none())
            {
                return Err(invalid());
            }
            let Project::Connected { repo, .. } = project;
            crate::api::catalog::repository_url(&repo).map_err(Error::Failed)?;
            let link = RequestLink {
                repo: &repo,
                number,
                view: if view == "files" {
                    MrView::Files
                } else {
                    MrView::Overview
                },
            };
            // The inbox rechecks the repository and fetches the MR asynchronously.
            let (action, key) = if path.is_none() && matches!(view, "overview" | "files") {
                ("search", json!(link.url()))
            } else {
                let destination = Destination {
                    page: view.into(),
                    target: path.map(|path| FileTarget { path, line, side }),
                };
                (
                    "openReview",
                    json!({"url":link.url(),"destination":destination}),
                )
            };
            crate::view::inbox::send_to(action, key, workspace.selected.as_deref())?;
            return Ok(json!({"status":"requested", "number":number, "view":view}).to_string());
        }
        // MCP has a single synchronous result. Use the same budgeted inline reads as review commands.
        let result = immediate(query.run(project)).map_err(Error::Failed)?;
        let text = result.to_string();
        if text.len() > 4 << 20 {
            return Err(Error::Failed(
                "Codeup result exceeds the MCP size limit".into(),
            ));
        }
        Ok(text)
    }
}

impl Query {
    async fn run(self, project: Project) -> ResultOf<Value> {
        let io = &Read::Inline;
        let (number, page) = match &self {
            Self::RepoList {} | Self::MrOpen { .. } | Self::MrWriteStatus { .. } => unreachable!(),
            Self::RepoMemberList { page } | Self::RepoLabelList { page } => {
                let page = page.unwrap_or(1);
                if !(1..=1000).contains(&page) {
                    return Err("Invalid page".into());
                }
                let api = connect(project).await?;
                let mut data = json!({"repositoryId":api.repo});
                if matches!(self, Self::RepoMemberList { .. }) {
                    let rows = api.read_repository_members(io).await?;
                    data["viewerId"] = json!(api.uid);
                    paginate(
                        &mut data,
                        page,
                        &rows,
                        |m| json!({"id":m.user_id,"name":m.name}),
                    );
                } else {
                    let rows = api.read_repository_labels(io, page, "").await?;
                    data["page"] = json!(page);
                    data["nextPage"] =
                        json!((rows.len() >= PAGE && page < 1000).then_some(page + 1));
                    data["allowedColors"] = json!(crate::api::LABEL_COLORS);
                    data["items"] = json!(rows)
                }
                return Ok(data);
            }
            Self::MrList { page, .. } => (None, *page),
            Self::MrGet { number } => (Some(*number), None),
            Self::MrListForCurrentBranch {} => {
                return review::branch(&connect(project).await?, io).await;
            }
            Self::MrFileDiff(q) => {
                q.validate()?;
                (Some(q.number), q.page)
            }
            Self::MrDraftCreate(d) => {
                d.validate()?;
                (Some(d.number), None)
            }
            Self::MrWorkItemList {
                number,
                page,
                work_item_ids,
            } => {
                write::ids(work_item_ids)?;
                (Some(*number), *page)
            }
            Self::MrChangesSinceReview { number, page }
            | Self::MrActivityList { number, page }
            | Self::MrVersionList { number, page }
            | Self::MrCommitList { number, page }
            | Self::MrDraftList { number, page }
            | Self::MrFileList { number, page, .. }
            | Self::MrCommentList { number, page, .. }
            | Self::MrChecksGet { number, page } => (Some(*number), *page),
        };
        let page = page.unwrap_or(1);
        if !(1..=10000).contains(&page) || number.is_some_and(|n| !MR_NUMBERS.contains(&n)) {
            return Err("Invalid page or MR number".into());
        }
        if let Self::MrList {
            state,
            scope,
            search,
            source_branch,
            target_branch,
            reviewer_ids,
            label_ids,
            ..
        } = self
        {
            let scope = match scope.as_deref().unwrap_or("all") {
                "all" => Filter::All,
                "mine" => Filter::Mine,
                "pending" => Filter::Pending,
                _ => return Err("Unknown review scope".into()),
            };
            let state = ListState::OPTIONS
                .into_iter()
                .find(|s| s.key() == state.as_deref().unwrap_or("opened"))
                .ok_or("Invalid MR state")?;
            if scope == Filter::Pending && state != ListState::Opened {
                return Err("Pending reviews require state opened".into());
            }
            let search = search.unwrap_or_default();
            if search.chars().count() > 200 {
                return Err("Search exceeds 200 characters".into());
            }
            if [source_branch.as_deref(), target_branch.as_deref()]
                .into_iter()
                .flatten()
                .any(|b| b.trim().is_empty() || b.len() > 1024 || b.contains(['\n', '\r', '\0']))
                || (scope == Filter::Pending && !reviewer_ids.is_empty())
            {
                return Err("Invalid branch or reviewer filter".into());
            }
            let query = ListQuery {
                source: source_branch,
                target: target_branch,
                reviewers: choices(reviewer_ids)?,
                labels: choices(label_ids)?,
                scope,
                state,
                search: search.trim().into(),
                ..Default::default()
            };
            let api = connect(project).await?;
            let list = api.read_list(io, &query, page).await?;
            if list
                .rows
                .iter()
                .any(|m| m.target_project_id != api.repo || m.local_id == 0)
            {
                return Err("Mismatched merge request list".into());
            }
            let items: Vec<_> = list.rows.iter().map(summary).collect();
            return Ok(
                json!({"repositoryId":api.repo,"items":items,"complete":!list.more,"page":page,"nextPage":list.more.then_some(page+1)}),
            );
        }
        if let Self::MrFileList {
            from_patch_set_id,
            to_patch_set_id,
            ..
        } = &self
        {
            review::validate_ids(from_patch_set_id.as_deref(), to_patch_set_id.as_deref())?;
        }
        if let Self::MrCommentList { path: Some(p), .. } = &self
            && !valid_path(p)
        {
            return Err("Invalid file path".into());
        }
        let number = number.ok_or("Missing MR number")?;
        let Project::Connected { repo, .. } = &project;
        crate::api::catalog::repository_url(repo)?;
        let url = RequestLink {
            repo,
            number,
            view: MrView::Overview,
        }
        .url();
        let api = connect(project).await?;
        let mr = api.read_mr_number(io, number).await?;
        let mut data = json!({"repositoryId":api.repo,"number":number});
        match self {
            Self::MrGet { .. } => {
                data["mr"] = summary(&mr);
                data["description"] = json!(mr.description);
                data["reviewers"] = json!(mr.reviewers.as_ref().map(|rows|rows.iter().map(|p|{
                    json!({"id":p.user_id,"name":p.name,"opinion":p.review_opinion_status,"reviewed":p.has_reviewed})
                }).collect::<Vec<_>>()));
                data["requirementsPassed"] = json!(mr.all_requirements_pass);
                data["conflictStatus"] = json!(mr.conflict_check_status);
                data["url"] = json!(url);
                data["subscribers"] = json!(mr.subscribers.as_ref().map(|rows| {
                    rows.iter()
                        .map(|p| json!({"name":p.name,"id":p.user_id}))
                        .collect::<Vec<_>>()
                }));
                match api.read_attached_labels(io, &mr).await {
                    Ok(labels) => data["labels"] = json!(labels),
                    Err(e) => data["metadataErrors"]["labels"] = json!(e),
                }
                match api
                    .read_patches(io, &mr)
                    .await
                    .and_then(|p| Pair::latest(&p))
                {
                    Ok(pair) => {
                        data["revision"] = json!(write::revision(&api, &mr, &pair));
                        review::describe(&mut data, &pair)
                    }
                    Err(e) => data["metadataErrors"]["version"] = json!(e),
                }
            }
            Self::MrCommentList {
                unresolved_only,
                path,
                group_by_thread,
                ..
            } => {
                let comments = api.comments(&mr, unresolved_only.unwrap_or(false))?;
                review::discussion(
                    &mut data,
                    &api,
                    &mr,
                    &comments,
                    page,
                    path.as_deref(),
                    group_by_thread,
                );
            }
            Self::MrDraftList { .. } => {
                let drafts = api.read_drafts(io, &mr).await?;
                review::discussion(&mut data, &api, &mr, &drafts, page, None, false);
                data["private"] = json!(true);
            }
            Self::MrDraftCreate(draft) => {
                let epoch = Api::review_epoch();
                let result = draft
                    .post(&mut data, &api, &mr, io, crate::api::Publication::Draft)
                    .await;
                if Api::review_epoch() != epoch {
                    crate::view::mr_changed(&api, number);
                }
                result?
            }
            Self::MrFileDiff(q) => q.render(&mut data, &api, &mr, io, page).await?,
            Self::MrActivityList { .. } => {
                history::activity(&mut data, &api, &mr, io, page).await?
            }
            Self::MrChangesSinceReview { .. } => {
                history::since_review(&mut data, &api, &mr, io, page).await?
            }
            Self::MrWorkItemList { work_item_ids, .. } => {
                history::work_items(&mut data, &api, &mr, io, page, work_item_ids).await?
            }
            Self::MrVersionList { .. } => {
                let patches = api.read_patches(io, &mr).await?;
                review::describe(&mut data, &Pair::latest(&patches)?);
                paginate(&mut data, page, &patches, review::version);
            }
            Self::MrCommitList { .. } => {
                let pair = Pair::latest(&api.read_patches(io, &mr).await?)?;
                review::describe(&mut data, &pair);
                let rows = api.read_commits(io, &mr, &pair).await?;
                paginate(
                    &mut data,
                    page,
                    &rows,
                    |c| json!({"id":c.id,"title":c.title,"message":c.message,"author":c.author_name,"committedAt":c.committed_date,"parentIds":c.parent_ids}),
                );
            }
            Self::MrFileList {
                from_patch_set_id,
                to_patch_set_id,
                ..
            } => {
                let pair = review::comparison(
                    &api.read_patches(io, &mr).await?,
                    from_patch_set_id.as_deref(),
                    to_patch_set_id.as_deref(),
                )?;
                review::describe(&mut data, &pair);
                let files = api.read_tree(io, &mr, &pair).await?;
                paginate(&mut data, page, &files, review::file);
            }
            Self::MrChecksGet { .. } => {
                let pair = Pair::latest(&api.read_patches(io, &mr).await?)?;
                review::describe(&mut data, &pair);
                let ci = api.read_checks(io, &mr, &pair).await?;
                data["status"] = if ci.has_no_runs() {
                    Value::Null
                } else {
                    json!(ci.status)
                };
                data["latest"] = json!(ci.latest);
                let report = report::check_report(&mr, &pair, || Ok(ci));
                let tasks = report["tasks"].as_array().ok_or("Missing check results")?;
                // Build links may carry signed query parameters. Return only selected fields.
                paginate(&mut data, page, tasks, |t| {
                    json!({
                        "name":t["name"],"state":t["state"],"group":t["tag"],"invalid":t["invalid"]
                    })
                });
            }
            _ => unreachable!(),
        }
        Ok(data)
    }
}

async fn connect(project: Project) -> ResultOf<Api> {
    Api::resolve(&Read::Inline, Some(project))
        .await?
        .ok_or_else(|| "Missing Codeup connection".into())
}

fn summary(mr: &Mr) -> Value {
    json!({"number":mr.local_id,"title":mr.title,"state":mr.state(),"draft":mr.wip(),
        "author":mr.author.name,"sourceBranch":mr.source_branch,"targetBranch":mr.target_branch,
        "updatedAt":mr.update_time,"comments":mr.total_comment_count,"unresolved":mr.un_resolved_comment_count})
}

fn paginate<T>(out: &mut Value, page: usize, rows: &[T], render: impl Fn(&T) -> Value) {
    out["items"] = Value::Array(
        rows.iter()
            .skip((page - 1) * PAGE)
            .take(PAGE)
            .map(render)
            .collect(),
    );
    out["total"] = json!(rows.len());
    out["page"] = json!(page);
    out["nextPage"] = json!((page * PAGE < rows.len()).then_some(page + 1));
}

fn comment_rows(items: &[Comment]) -> Vec<(&Comment, Option<&str>)> {
    let mut stack: Vec<_> = items.iter().rev().map(|c| (c, None)).collect();
    let mut rows = Vec::new();
    while let Some((comment, parent)) = stack.pop() {
        rows.push((comment, parent));
        if let Some(replies) = &comment.child_comments_list {
            stack.extend(
                replies
                    .iter()
                    .rev()
                    .map(|r| (r, comment.comment_biz_id.as_deref())),
            );
        }
    }
    rows
}

fn valid_path(p: &str) -> bool {
    p.len() <= 1024
        && !p.contains(['\r', '\n', '\0'])
        && !p.split('/').any(|part| matches!(part, "" | "." | ".."))
}

fn choices(ids: Vec<String>) -> ResultOf<Vec<Choice>> {
    if ids.len() > 20 || ids.iter().any(|id| !crate::api::valid_id(id)) {
        return Err("Invalid reviewer or label IDs".into());
    }
    Ok(ids
        .into_iter()
        .map(|id| Choice {
            name: id.clone(),
            id,
        })
        .collect())
}
