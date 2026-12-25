//! The clone dialog has no project. Use the signed-in account directly and
//! never give the dialog a token, a web URL or an arbitrary Git transport.
use super::*;
use serde::Serialize;

#[derive(Deserialize, Serialize)]
pub(crate) struct Organization {
    id: String,
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Repository {
    path_with_namespace: String,
    archived: bool,
}

#[derive(Serialize)]
pub(crate) struct Entry {
    path: String,
    archived: bool,
    ssh: String,
    https: String,
}

#[derive(Serialize)]
pub(crate) struct Page {
    rows: Vec<Entry>,
    more: bool,
    total: Option<usize>,
}

pub(crate) fn signed_in() -> bool {
    Connection::current().is_ok()
}

pub(crate) async fn organizations(io: &Read) -> ResultOf<Vec<Organization>> {
    let mut rows: Vec<Organization> = Connection::current()?
        .read(io, "/platform/organizations", None)
        .await?;
    if rows
        .iter()
        .any(|o| !valid_id(&o.id) || o.name.trim().is_empty())
    {
        return Err(tr("Invalid organization details", "云效返回的组织信息无效").into());
    }
    if let Some(preferred) = host::setting_string("organization") {
        rows.sort_by_key(|o| o.id != preferred.trim());
    }
    Ok(rows)
}

pub(crate) fn repository_url(path: &str) -> ResultOf<String> {
    let https = format!("https://codeup.aliyun.com/{path}.git");
    // Reject URL escapes, shell-style delimiters and ambiguous path segments
    // before deriving both URLs from the same Codeup namespace.
    if codeup_web_repo(&https) != Some(path)
        || !path
            .chars()
            .all(|c| c.is_alphanumeric() || "-._/".contains(c))
    {
        return Err(tr("Invalid Codeup repository path", "云效返回的代码库路径无效").into());
    }
    Ok(https)
}

fn entry(repo: Repository) -> ResultOf<Entry> {
    let path = repo.path_with_namespace;
    let https = repository_url(&path)?;
    Ok(Entry {
        ssh: format!("git@codeup.aliyun.com:{path}.git"),
        https,
        path,
        archived: repo.archived,
    })
}

pub(crate) async fn repositories(io: &Read, org: &str, query: &str, page: usize) -> ResultOf<Page> {
    if page > 150 {
        return Err(tr(
            "Narrow the search to see more repositories.",
            "请缩小搜索范围以查看更多代码库。",
        )
        .into());
    }
    if !valid_id(org) || page == 0 || query.len() > 1024 {
        return Err(tr("Invalid repository query", "代码库查询参数无效").into());
    }
    let mut path = format!(
        "{}/repositories?page={page}&perPage={PAGE}&orderBy=last_activity_at&sort=desc",
        organization_root(org)
    );
    if !query.trim().is_empty() {
        path.push_str("&search=");
        path.push_str(&enc(query.trim()));
    }
    let response = Connection::current()?.response(io, &path, None).await?;
    let total = response_total(&response);
    let next = response
        .headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case("x-next-page"))
        .map(|(_, v)| v.trim().parse::<usize>().ok() == Some(page + 1));
    let repos: Vec<Repository> = decode(response, false)?.ok_or_else(not_found)?;
    let more = next.unwrap_or_else(|| total.map_or(repos.len() == PAGE, |n| n > page * PAGE));
    let rows = repos.into_iter().map(entry).collect::<ResultOf<Vec<_>>>()?;
    Ok(Page { rows, total, more })
}
