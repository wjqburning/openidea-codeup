//! Read-only MCP queries scoped to the invoking project's Codeup checkouts.
//! Never accept a project path, remote URL, organization or arbitrary API path.
use crate::{
    Codeup, ResultOf,
    api::{Api, PAGE, Project},
    model::{Comment, Filter, ListQuery, ListState, Mr, Pair},
    reads::{Read, immediate},
    report,
    workspace::Workspace,
};
use openidea_plugin::{Error, Invocation, McpProvider};
use serde::Deserialize;
use serde_json::{Value, json};

#[cfg(test)]
mod tests;

#[derive(Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum Query {
    ListRepositories {},
    ListMrs {
        state: Option<String>,
        scope: Option<String>,
        search: Option<String>,
        page: Option<usize>,
    },
    GetMr {
        number: u64,
    },
    ListMrFiles {
        number: u64,
        page: Option<usize>,
    },
    ListMrComments {
        number: u64,
        page: Option<usize>,
        #[serde(rename = "unresolvedOnly")]
        unresolved_only: Option<bool>,
    },
    GetMrChecks {
        number: u64,
        page: Option<usize>,
    },
}

fn invalid() -> Error {
    Error::Invalid("Invalid Codeup tool or arguments".into())
}

impl McpProvider for Codeup {
    fn call(&mut self, tool: &str, arguments: &str, ctx: &Invocation) -> Result<String, Error> {
        let mut input: serde_json::Map<String, Value> =
            serde_json::from_str(arguments).map_err(|_| invalid())?;
        let checkout = input.remove("checkout");
        let query: Query = serde_json::from_value(json!({(tool):input})).map_err(|_| invalid())?;
        if ctx.project().is_none() {
            return Err(Error::Failed("Open a local project first".into()));
        }
        let mut workspace = Workspace::discover(ctx).map_err(Error::Failed)?;
        if matches!(query, Query::ListRepositories {}) {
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
                // A free-form setting can contain a pasted URL with embedded credentials.
                if !repo.parse::<u64>().is_ok_and(|id| id > 0) {
                    crate::api::catalog::repository_url(&repo).map_err(Error::Failed)?;
                }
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
                "Choose a checkout returned by list_repositories".into(),
            ));
        }
        let project = workspace
            .project(ctx)
            .map_err(Error::Failed)?
            .ok_or_else(|| {
                Error::Failed("No Codeup repository configured for this project".into())
            })?;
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
            Self::ListRepositories {} => unreachable!(),
            Self::ListMrs { page, .. } => (None, *page),
            Self::GetMr { number } => (Some(*number), None),
            Self::ListMrFiles { number, page }
            | Self::ListMrComments { number, page, .. }
            | Self::GetMrChecks { number, page } => (Some(*number), *page),
        };
        let page = page.unwrap_or(1);
        if !(1..=10000).contains(&page)
            || number.is_some_and(|n| !(1..=9_007_199_254_740_991).contains(&n))
        {
            return Err("Invalid page or MR number".into());
        }
        if let Self::ListMrs {
            state,
            scope,
            search,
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
            let query = ListQuery {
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
                json!({"repositoryId":api.repo,"items":items,"page":page,"nextPage":list.more.then_some(page+1)}),
            );
        }
        let number = number.ok_or("Missing MR number")?;
        let api = connect(project).await?;
        let mr = api.read_mr_number(io, number).await?;
        let mut data = json!({"repositoryId":api.repo,"number":number});
        match self {
            Self::GetMr { .. } => {
                data["mr"] = summary(&mr);
                data["description"] = json!(mr.description);
                data["reviewers"] = json!(mr.reviewers.as_ref().map(|rows|rows.iter().map(|p|{
                    json!({"name":p.name,"opinion":p.review_opinion_status,"reviewed":p.has_reviewed})
                }).collect::<Vec<_>>()));
                data["requirementsPassed"] = json!(mr.all_requirements_pass);
                data["conflictStatus"] = json!(mr.conflict_check_status);
            }
            Self::ListMrComments {
                unresolved_only, ..
            } => {
                let comments = api.comments(&mr, unresolved_only.unwrap_or(false))?;
                let rows = comment_rows(&comments);
                paginate(&mut data, page, &rows, |(c, parent)| {
                    json!({
                        "id":c.comment_biz_id,"parentId":parent,"author":c.author.name,
                        "content":c.content,"createdAt":c.comment_time,"resolved":c.resolved,
                        "path":c.path,"line":c.line_number,"outdated":c.out_dated,
                        "version":c.patch.as_ref().map(|p|p.version_no)
                    })
                });
            }
            Self::ListMrFiles { .. } | Self::GetMrChecks { .. } => {
                let pair = Pair::latest(&api.read_patches(io, &mr).await?)?;
                data["version"] = json!(pair.right.version_no);
                data["commit"] = json!(pair.right.commit_id);
                if matches!(self, Self::ListMrFiles { .. }) {
                    data["targetCommit"] = json!(pair.left.commit_id);
                    let files = api.read_tree(io, &mr, &pair).await?;
                    paginate(&mut data, page, &files, |f| {
                        json!({
                            "path":f.name(),"oldPath":f.old_path,"status":f.status(),
                            "binary":f.is_binary,"added":f.add_lines,"deleted":f.del_lines
                        })
                    });
                } else {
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
