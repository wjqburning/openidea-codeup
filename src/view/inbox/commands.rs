//! Host entry points. A URL click and a search keystroke never wait on Codeup.
use super::*;
use crate::api::{Project, is_full_sha, request_link, request_number};
use openidea_plugin::{FileKind, RepositoryInfo, RevisionComparison, search::*};

fn configured(ctx: &Invocation, requested: Option<&str>) -> Option<(String, Option<String>)> {
    let mut workspace = Workspace::discover(ctx).ok()?;
    if !workspace.entries.is_empty() {
        let project = PaneId::new(ctx, [0; 4]).ok()?.project;
        let active = PANES.with_borrow(|panes| {
            let mut matching = panes.iter().filter(|(k, _)| k.project == project);
            let (_, pane) = matching.next()?;
            if matching.next().is_some() {
                return None;
            }
            pane.workspace.selected.clone()
        });
        if let Some(id) = active {
            workspace.select(&id).ok()?;
        }
        if let Some(repo) = requested
            && workspace.current()?.path != repo
        {
            let entry = workspace.entries.iter().find(|r| r.path == repo)?;
            workspace.selected = Some(entry.id.clone());
        }
    }
    match workspace.project(ctx).ok()?? {
        Project::Connected { repo, .. } if requested.is_none_or(|id| id == repo) => {
            Some((repo, workspace.selected))
        }
        _ => None,
    }
}

fn link(repo: &str, url: &str) -> Option<String> {
    let (path, url) = request_url(url)?;
    (path == repo).then_some(url)
}

fn request_url(raw: &str) -> Option<(&str, String)> {
    let (repo, number) = request_link(raw)?;
    let number = request_number(number)?;
    Some((
        repo,
        format!("https://codeup.aliyun.com/{repo}/change/{number}"),
    ))
}

fn mr_link(mr: &Mr) -> Option<(&str, String)> {
    let (repo, url) = request_url(mr.url().ok()?)?;
    url.ends_with(&format!("/change/{}", mr.local_id))
        .then_some((repo, url))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Reference {
    Web,
    Link,
    Source,
    Target,
}

impl Reference {
    pub(super) fn run(self, inbox: &Inbox, row: &str) -> Result<(), Error> {
        // The WebView supplies a row key, never a URL or clipboard payload.
        let mr = inbox.current_row(row)?;
        let url;
        let text = match self {
            Self::Source => &mr.source_branch,
            Self::Target => &mr.target_branch,
            Self::Link | Self::Web => {
                let (path, link) = mr_link(mr).ok_or(Error::Stale)?;
                if inbox.api.checkout.as_ref().is_some_and(|c| c.path != path) {
                    return Err(Error::Stale);
                }
                if matches!(self, Self::Web) {
                    return host::open_url(&link);
                }
                url = link;
                &url
            }
        };
        if text.is_empty() {
            return Err(Error::Stale);
        }
        host::copy_to_clipboard(text).inspect_err(crate::permission_hint)
    }
}

pub(super) fn created(mr: &Mr) {
    use openidea_plugin::{NotificationAction, NotificationLevel};
    let Some((repo, url)) = mr_link(mr) else {
        return;
    };
    let reference = json!([repo, url]).to_string();
    let body = format!(
        "{} !{}",
        tr("Created merge request", "已创建合并请求"),
        mr.local_id
    );
    if let Err(error) = host::notify_with_actions(
        NotificationLevel::Info,
        "Codeup",
        &body,
        &[
            NotificationAction::new(tr("View request", "查看合并请求"), "open-result")
                .argument(reference),
            NotificationAction::new(tr("Open in Codeup", "在云效打开"), "web-request")
                .argument(url),
        ],
    ) {
        host::log(openidea_plugin::LogLevel::Warn, &error.to_string());
    }
}

pub(crate) fn run(id: &str, ctx: &Invocation, arg: Option<&str>) -> Result<Option<String>, Error> {
    match (id, arg) {
        ("open-link", _) => {
            let Some((url, checkout)) = arg.and_then(request_url).and_then(|(path, url)| {
                let (_, checkout) = configured(ctx, Some(path))?;
                Some((url, checkout))
            }) else {
                return Ok(Some("unhandled".into()));
            };
            send_to("search", json!(url), checkout.as_deref())?;
        }
        ("pending", Some(target)) => {
            let (repo, checkout): (String, Option<String>) =
                serde_json::from_str(target).map_err(|_| Error::Stale)?;
            let mut workspace = Workspace::discover(ctx).map_err(Error::Failed)?;
            if let Some(id) = &checkout {
                workspace.select(id).map_err(Error::Failed)?;
            }
            if workspace.selected != checkout
                || !matches!(workspace.project(ctx).map_err(Error::Failed)?,
                    Some(Project::Connected { repo: path, .. }) if path == repo)
            {
                return Err(Error::Stale);
            }
            send_to("scope", json!("pending"), checkout.as_deref())?;
        }
        ("open-result", _) => {
            let (repo, reference): (String, String) =
                serde_json::from_str(arg.ok_or(Error::Stale)?).map_err(|_| Error::Stale)?;
            let (_, checkout) = configured(ctx, Some(&repo)).ok_or(Error::Stale)?;
            if !(reference
                .strip_prefix('!')
                .and_then(request_number)
                .is_some()
                || link(&repo, &reference).is_some())
            {
                return Err(Error::Stale);
            }
            send_to("search", json!(reference), checkout.as_deref())?;
        }
        ("web-request", _) => {
            let (_, url) = arg.and_then(request_url).ok_or(Error::Stale)?;
            host::open_url(&url)?;
        }
        ("web-file" | "web-commit" | "copy-commit", _) => {
            let url = git_url(ctx, id == "web-file")?;
            if id == "copy-commit" {
                host::copy_to_clipboard(&url).inspect_err(crate::permission_hint)?;
            } else {
                host::open_url(&url)?;
            }
        }
        ("permissions", _) => host::open_permissions()?,
        _ => run_command(id, ctx)?,
    }
    Ok(None)
}

fn remote(info: &RepositoryInfo) -> Result<&str, Error> {
    crate::workspace::remote(&info.remotes).ok_or_else(|| {
        Error::Failed(tr("No Codeup remote for this repository", "该仓库没有云效远端").into())
    })
}

fn git_url(ctx: &Invocation, file: bool) -> Result<String, Error> {
    let project = ctx.project().ok_or(Error::Stale)?;
    let invalid = || {
        Error::Invalid(
            tr(
                "Select one tracked file or commit in a Codeup repository.",
                "请在云效仓库中选择一个已跟踪文件或一个提交。",
            )
            .into(),
        )
    };
    if file {
        let paths = ctx.selected_paths();
        let [path] = paths.as_slice() else {
            return Err(invalid());
        };
        if project.stat(path)?.kind != FileKind::File {
            return Err(invalid());
        }
        let info = project.vcs_repository_at(path)?.ok_or_else(invalid)?;
        let sha = info
            .commit
            .as_deref()
            .filter(|s| is_full_sha(s))
            .ok_or_else(invalid)?;
        let path = info
            .relative_path
            .split('/')
            .map(crate::api::enc)
            .collect::<Vec<_>>()
            .join("/");
        Ok(format!(
            "https://codeup.aliyun.com/{}/blob/{sha}/{path}",
            remote(&info)?
        ))
    } else {
        let commits = ctx.git_action_commits();
        let [commit] = commits.as_slice() else {
            return Err(invalid());
        };
        let info = project
            .vcs_repository_at(&commit.repository)?
            .ok_or_else(invalid)?;
        if info.root != commit.repository || !is_full_sha(&commit.hash) {
            return Err(invalid());
        }
        Ok(format!(
            "https://codeup.aliyun.com/{}/commit/{}",
            remote(&info)?,
            commit.hash
        ))
    }
}

pub(crate) fn compare(api: &Api, mr: &Mr, pair: &crate::model::Pair) -> ResultOf<()> {
    let project = host::invoking_project().ok_or_else(crate::actions::stale)?;
    let info = match &api.checkout {
        Some(entry) => entry.info(&project)?,
        None => project
            .vcs_repository_at(".")
            .map_err(|e| e.to_string())?
            .ok_or_else(crate::actions::stale)?,
    };
    if link(remote(&info).map_err(|e| e.to_string())?, mr.url()?).is_none() {
        return Err(tr(
            "The current checkout does not match this request.",
            "当前本地仓库与合并请求不匹配。",
        )
        .into());
    }
    host::open_revision_comparison(&RevisionComparison {
        repository: info.root,
        left: pair.left.commit_id.clone(),
        right: pair.right.commit_id.clone(),
        left_label: Some(pair.left.label()),
        right_label: Some(pair.right.label()),
    })
    .map_err(|e| e.to_string())
}

impl SearchProvider for crate::Codeup {
    fn search(
        &mut self,
        category: &str,
        query: &str,
        limit: u32,
        ctx: &Invocation,
    ) -> Result<SearchPage, Error> {
        let mut page = SearchPage::default();
        if category != "requests" || limit == 0 {
            return Ok(page);
        }
        let Some((repo, _)) = configured(ctx, None) else {
            return Ok(page);
        };
        let project = PaneId::new(ctx, [0; 4])?.project;
        let query = query.trim();
        let number = query.strip_prefix(['!', '#']).unwrap_or(query);
        let direct = if request_number(number).is_some() {
            Some(format!("!{number}"))
        } else {
            link(&repo, query)
        };
        let add = |id: String, title: String, reference: String| SearchItem {
            id,
            title,
            description: Some(repo.clone()),
            target: SearchTarget::Command {
                id: "open-result".into(),
                arg: Some(json!([repo, reference]).to_string()),
            },
        };
        if let Some(reference) = direct {
            page.items
                .push(add("direct".into(), reference.clone(), reference));
            return Ok(page);
        }
        let needle = query.to_lowercase();
        // Different windows can hold distinct accounts for the same project.
        PANES.with_borrow(|panes| {
            let mut matching = panes.iter().filter(|(key, _)| key.project == project);
            let Some((_, pane)) = matching.next() else {
                return;
            };
            if matching.next().is_some() {
                return;
            }
            let slot = pane.state.borrow();
            let Ok(Some(i)) = &*slot else { return };
            let mut seen = std::collections::HashSet::new();
            for mr in i
                .list
                .rows
                .iter()
                .chain(i.saved.iter().flat_map(|s| s.list.rows.iter()))
            {
                let Some(url) = link(&repo, &mr.detail_url) else {
                    continue;
                };
                if !mr.title.to_lowercase().contains(&needle) || !seen.insert(mr.local_id) {
                    continue;
                }
                if page.items.len() >= limit as usize {
                    page.has_more = true;
                    break;
                }
                let id = format!("!{}", mr.local_id);
                let title: String = mr
                    .title
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(230)
                    .collect();
                page.items
                    .push(add(id.clone(), format!("{id} {title}"), url));
            }
        });
        Ok(page)
    }
}

#[test]
fn creation_shortcuts_and_local_comparison_validate_the_request_destination() {
    let (host, api) = crate::tests::wire();
    let host = host.with_capabilities(&[
        "project.read",
        "vcs.read",
        "net:openapi-rdc.aliyuncs.com",
        "secrets",
        "storage",
    ]);
    host.set_project_root(Some("/demo"));
    host.set_vcs_repositories(vec![RepositoryInfo {
        root: "/demo".into(),
        remotes: vec![(
            "origin".into(),
            "git@codeup.aliyun.com:sample/cart.git".into(),
        )],
        ..Default::default()
    }]);
    host.set_vcs_remotes(&[("origin", "git@codeup.aliyun.com:sample/cart.git")]);
    let mut mr = api
        .list(&ListQuery::opened(Filter::All), 1)
        .unwrap()
        .rows
        .remove(0);
    let mut pair = crate::model::Pair::latest(&api.patches(&mr).unwrap()).unwrap();
    pair.left.commit_id = crate::sample::SAMPLE_PARENT.into();
    pair.right.commit_id = crate::sample::SAMPLE_HEAD.into();
    let before = host.requests().len();
    created(&mr);
    assert!(host.notifications_with_actions().is_empty());
    assert!(compare(&api, &mr, &pair).is_err());
    mr.detail_url = format!(
        "https://codeup.aliyun.com/sample/cart/change/{}",
        mr.local_id
    );
    created(&mr);
    let notifications = host.notifications_with_actions();
    let buttons = &notifications[0].actions;
    assert_eq!(buttons.len(), 2);
    for action in buttons {
        run(
            &action.command,
            &host.invocation(),
            action.argument.as_deref(),
        )
        .unwrap();
    }
    assert_eq!(host.opened_urls(), [mr.detail_url.clone()]);
    assert!(
        run(
            "web-request",
            &host.invocation(),
            Some("https://other.example/sample/cart/change/1")
        )
        .is_err()
    );
    compare(&api, &mr, &pair).unwrap();
    let comparisons = host.revision_comparisons();
    assert_eq!(comparisons.len(), 1);
    assert_eq!(comparisons[0].left, pair.left.commit_id);
    assert_eq!(comparisons[0].right, pair.right.commit_id);
    assert_eq!(host.requests().len(), before);
}
