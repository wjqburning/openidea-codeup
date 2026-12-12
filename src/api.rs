//! Fixed-origin Codeup API, with review writes scoped to an explicit merge request.
use crate::{ResultOf, model::*, tr};
use base64::{Engine, engine::general_purpose::STANDARD};
use openidea_plugin::{HttpRequest, HttpResponse, host};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde::{Deserialize, de::DeserializeOwned};
use std::collections::HashSet;

const ROOT: &str = "https://openapi-rdc.aliyuncs.com/oapi/v1";
pub const PAGE: usize = 20;
pub const LABEL_COLORS: [&str; 12] = [
    "#006AD4", "#2FA6A4", "#6190AC", "#4B81D0", "#4D5DBB", "#A16AD7", "#3BA630", "#95B44F",
    "#AA945F", "#B36A53", "#FD842F", "#EF433B",
];
fn enc(s: &str) -> String {
    // Keep RFC 3986 unreserved bytes literal. Codeup returns HTTP 500 for
    // file extensions encoded with %2E, even when the blob exists.
    const ESCAPE: &AsciiSet = &NON_ALPHANUMERIC
        .remove(b'-')
        .remove(b'.')
        .remove(b'_')
        .remove(b'~');
    utf8_percent_encode(s, ESCAPE).to_string()
}

pub fn remote_path(remote: &str) -> Option<&str> {
    let path = [
        "https://codeup.aliyun.com/",
        "git@codeup.aliyun.com:",
        "ssh://git@codeup.aliyun.com/",
        "ssh://git@codeup.aliyun.com:22/",
    ]
    .into_iter()
    .find_map(|prefix| remote.strip_prefix(prefix))?
    .trim_end_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    (path.contains('/')
        && !path.contains(['?', '#', '\\'])
        && !path.split('/').any(|v| matches!(v, "" | "." | "..")))
    .then_some(path)
}

#[derive(Deserialize)]
struct Identity {
    id: String,
    #[serde(rename = "lastOrganization")]
    last: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Repo {
    id: u64,
    default_branch: Option<String>,
    web_url: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Blob {
    blob_id: String,
    encoding: String,
    content: String,
}
#[derive(Clone, Copy, PartialEq)]
enum Connection {
    Sample,
    Browser,
    Personal,
}

fn request<T: DeserializeOwned>(
    path: &str,
    body: Option<&str>,
    connection: Connection,
) -> ResultOf<T> {
    lookup(path, body.map(|json| ("POST", json)), connection)?.ok_or_else(not_found)
}

fn not_found() -> String {
    tr("Repository or version not found", "找不到代码库或版本").into()
}

fn lookup<T: DeserializeOwned>(
    path: &str,
    json: Option<(&str, &str)>,
    connection: Connection,
) -> ResultOf<Option<T>> {
    #[cfg(any(test, feature = "preview"))]
    if connection == Connection::Sample {
        return serde_json::from_value(crate::sample::response(path, json.map(|(_, body)| body))?)
            .map(Some)
            .map_err(|e| e.to_string());
    }

    decode(send(path, json, connection)?, json.is_some())
}

fn decode<T: DeserializeOwned>(res: HttpResponse, write: bool) -> ResultOf<Option<T>> {
    let reason = match res.status {
        204 if write => {
            return serde_json::from_slice(b"null")
                .map(Some)
                .map_err(|e| e.to_string());
        }
        200 | 201 => {
            return serde_json::from_slice(&res.body).map(Some).map_err(|e| {
                format!(
                    "{} ({}, {}:{})",
                    tr("Unexpected Codeup response", "云效返回格式异常"),
                    std::any::type_name::<T>().rsplit("::").next().unwrap_or(""),
                    e.line(),
                    e.column()
                )
            });
        }
        401 => tr(
            "Sign in again or check your personal token",
            "请重新登录云效或检查个人令牌",
        ),
        403 => tr(
            "Check your Codeup token and read permissions",
            "请检查云效令牌和读取权限",
        ),
        404 => return Ok(None),
        429 => tr("Rate limit reached. Retry later.", "请求频繁，请稍后重试"),
        _ => tr("Codeup request failed", "云效请求失败"),
    };
    Err(format!("{reason} (HTTP {})", res.status))
}

fn send(path: &str, json: Option<(&str, &str)>, connection: Connection) -> ResultOf<HttpResponse> {
    let url = format!("{ROOT}{path}");
    let mut req = HttpRequest::get(&url);
    if let Some((method, body)) = json {
        req.method = method.into();
        req.body = Some(body.as_bytes().to_vec());
        req = req.header("Content-Type", "application/json");
    }
    req = match connection {
        Connection::Browser => req.header("Authorization", "Bearer {{secret:oauth_access}}"),
        Connection::Personal => req.header("x-yunxiao-token", "{{secret:token}}"),
        Connection::Sample => return Err("Preview data unavailable".into()),
    }
    .header("Accept", "application/json");
    req.timeout_ms = Some(10000);
    host::fetch(&req).map_err(|e| e.to_string())
}

#[derive(Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Branch {
    pub name: String,
    #[serde(default)]
    pub default_branch: bool,
    pub commit: Option<CommitSummary>,
}

#[derive(Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitSummary {
    pub id: String,
    #[serde(default, skip_serializing)]
    pub parent_ids: Vec<String>,
    pub title: Option<String>,
    pub author_name: Option<String>,
    pub committed_date: Option<String>,
    #[serde(skip_serializing)]
    pub message: Option<String>,
    #[serde(skip_serializing)]
    pub web_url: Option<String>,
}

impl CommitSummary {
    pub fn body(&self) -> &str {
        commit_body(self.title.as_deref(), self.message.as_deref())
    }
}

pub fn commit_body<'a>(title: Option<&str>, message: Option<&'a str>) -> &'a str {
    let message = message.unwrap_or("");
    if message.lines().next().map(str::trim) == title.map(str::trim) {
        message.split_once('\n').map_or("", |(_, body)| body.trim())
    } else {
        message.trim()
    }
}

pub fn is_full_sha(id: &str) -> bool {
    matches!(id.len(), 40 | 64) && id.bytes().all(|byte| byte.is_ascii_hexdigit())
}

pub struct BranchComparison {
    pub commits: Vec<CommitSummary>,
    pub diffs: Vec<Change>,
    pub lines: ChangedLines,
}

// Prefer recent merge parents. Bound remote reads on merge-heavy histories.
pub(crate) fn boundary_parents<'a>(
    newest_first: impl Iterator<Item = &'a CommitSummary> + Clone,
    left: &'a str,
    right: &'a str,
) -> Vec<String> {
    let mut seen: HashSet<_> = newest_first.clone().map(|c| c.id.as_str()).collect();
    seen.extend([left, right, ""]);
    newest_first
        .flat_map(|c| c.parent_ids.iter().rev())
        .filter(|id| seen.insert(id.as_str()))
        .take(4)
        .cloned()
        .collect()
}

#[derive(Default)]
pub struct ChangedLines {
    pub added: u64,
    pub deleted: u64,
    pub incomplete: bool,
}

impl ChangedLines {
    pub(crate) fn include(&mut self, change: &Change) {
        if let (Some(added), Some(deleted)) = (change.add_lines, change.del_lines) {
            self.added = self.added.saturating_add(added);
            self.deleted = self.deleted.saturating_add(deleted);
        } else if !change.is_binary
            && !(change.old_object_id == change.new_object_id
                && change
                    .old_object_id
                    .as_ref()
                    .is_some_and(|id| !id.is_empty()))
        {
            self.incomplete = true;
        }
    }
}

#[derive(Deserialize)]
struct ComparedFile {
    #[serde(flatten)]
    pub change: Change,
    pub diff: Option<String>,
}

impl ComparedFile {
    fn line_counts(&self) -> Option<(u64, u64)> {
        if let (Some(added), Some(deleted)) = (self.change.add_lines, self.change.del_lines) {
            return Some((added, deleted));
        }
        let mut hunk = false;
        let (mut added, mut deleted) = (0, 0);
        for line in self.diff.as_deref()?.lines() {
            if line.starts_with("@@ ") {
                hunk = true;
            } else if hunk {
                match line.as_bytes().first() {
                    Some(b'+') => added += 1,
                    Some(b'-') => deleted += 1,
                    _ => {}
                }
            }
        }
        hunk.then_some((added, deleted))
    }
}

#[derive(Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Member {
    pub user_id: String,
    pub name: String,
    pub username: Option<String>,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewMr<'a> {
    pub source_project_id: u64,
    pub target_project_id: u64,
    pub source_branch: &'a str,
    pub target_branch: &'a str,
    pub title: String,
    pub description: &'a str,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub reviewer_user_ids: Vec<&'a str>,
    #[serde(
        rename = "triggerAIReviewRun",
        skip_serializing_if = "std::ops::Not::not"
    )]
    pub trigger_ai_review: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub work_item_ids: String,
}

#[derive(Deserialize, serde::Serialize)]
pub struct RepositoryLabel {
    pub id: String,
    pub name: String,
    pub color: Option<String>,
    pub description: Option<String>,
}

#[derive(Deserialize, serde::Serialize)]
pub struct WorkItemName {
    pub name: Option<String>,
}

#[derive(Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkItem {
    pub id: String,
    pub subject: String,
    pub serial_number: Option<String>,
    pub category_id: Option<String>,
    pub assigned_to: Option<WorkItemName>,
    pub space: Option<WorkItemName>,
}

#[derive(Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjexProject {
    pub id: String,
    pub name: String,
    pub custom_code: Option<String>,
}

#[derive(Deserialize)]
struct TemplateEntry {
    id: String,
    name: String,
    path: String,
    #[serde(rename = "type")]
    kind: String,
    mode: String,
    #[serde(default, rename = "isLFS")]
    is_lfs: bool,
}

pub struct TemplateCatalog {
    pub reference: String,
    pub files: Vec<TemplateFile>,
}

#[derive(serde::Serialize)]
pub struct TemplateFile {
    pub path: String,
    #[serde(skip)]
    blob_id: String,
}

#[derive(Debug)]
pub enum CreateError {
    Rejected(String),
    Unconfirmed,
}

pub struct CommentAnchor<'a> {
    pub patch: &'a str,
    /// Path, 1-based line, and the ordered patch set IDs.
    pub file: Option<(&'a str, u32, &'a str, &'a str)>,
    pub parent: Option<&'a str>,
}

pub fn repository_required() -> String {
    tr(
        "Open a Codeup repository or set the repository in the plugin settings",
        "请打开一个 Codeup 代码库，或在插件设置里指定代码库",
    )
    .into()
}

pub(crate) fn validate_title(title: &str) -> ResultOf<()> {
    let trimmed = title.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("[wip]")
        || title.chars().count() > 256
        || title.contains(['\r', '\n', '\0'])
    {
        return Err(tr(
            "Enter a title of 1 to 256 characters",
            "请输入 1 到 256 个字符的标题",
        )
        .into());
    }
    Ok(())
}
pub(crate) fn validate_description(description: &str) -> ResultOf<()> {
    if description.chars().count() > 10_000 || description.contains('\0') {
        return Err(tr(
            "Enter a description of up to 10,000 characters",
            "说明最多 10,000 个字符",
        )
        .into());
    }
    Ok(())
}

impl NewMr<'_> {
    pub fn validate(&self, repo: u64) -> ResultOf<()> {
        if repo == 0 || self.source_project_id != repo || self.target_project_id != repo {
            return Err(repository_required());
        }
        if self.source_branch.trim().is_empty()
            || self.target_branch.trim().is_empty()
            || self.source_branch == self.target_branch
        {
            return Err(tr(
                "Choose different source and target branches",
                "请选择不同的源分支和目标分支",
            )
            .into());
        }
        validate_title(&self.title)?;
        validate_description(self.description)?;
        Ok(())
    }
}

pub struct RequestPage {
    pub rows: Vec<Mr>,
    pub scanned: usize,
    pub last: Option<(u64, u64)>,
    pub more: bool,
    pub total: Option<usize>,
}

#[derive(Clone)]
pub struct Api {
    pub org: String,
    pub repo: u64,
    pub uid: String,
    connection: Connection,
}
fn organization_root(org: &str) -> String {
    format!("/codeup/organizations/{}", enc(org))
}

impl Api {
    pub fn demo(&self) -> bool {
        self.connection == Connection::Sample
    }

    // A normal OpenIDEA call has five seconds for all its I/O combined. Keep the
    // progress handle for the whole operation, not one per page or HTTP request.
    pub(crate) fn task(&self, title: &str) -> Option<host::Task> {
        (!self.demo()).then(|| host::begin_task(title, false))
    }

    pub fn for_project(ctx: &openidea_plugin::Invocation<'_>) -> ResultOf<Option<Self>> {
        if cfg!(feature = "preview") {
            return Self::connect(true, None, "7").map(Some);
        }
        let configured = |key| {
            host::setting_string(key)
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
        };
        let mut repo = configured("repository");
        let mut org = configured("organization");
        if repo.is_none()
            && let Some(project) = ctx.project()
        {
            let mut remotes = project.vcs_remotes().map_err(|e| e.to_string())?;
            remotes.sort_by_key(|(name, _)| name != "origin");
            repo = remotes
                .iter()
                .find_map(|(_, url)| remote_path(url).map(str::to_owned));
        }
        let Some(repo) = repo else {
            return Ok(None);
        };
        if org.is_none()
            && let Some((s, _)) = repo.split_once('/')
            && s.len() == 24
            && s.bytes().all(|b| b.is_ascii_hexdigit())
        {
            org = Some(s.to_owned());
        }
        Self::connect(false, org, &repo).map(Some)
    }

    pub fn same_scope(&self, other: &Self) -> bool {
        self.repo == other.repo && self.org == other.org && self.uid == other.uid
    }

    pub fn connect(demo: bool, org: Option<String>, repository: &str) -> ResultOf<Self> {
        let repository = repository.trim();
        let id = repository.parse::<u64>().ok();
        if repository.is_empty() || id == Some(0) {
            return Err(repository_required());
        }
        let connection = if demo {
            Connection::Sample
        } else if host::secret_is_set("oauth_access") {
            Connection::Browser
        } else if host::secret_is_set("token") {
            Connection::Personal
        } else {
            return Err(tr(
                "Sign in to Yunxiao or set a personal token in plugin settings",
                "点击上方「登录云效」，或在插件设置中填写个人令牌",
            )
            .into());
        };
        let _task = (!demo).then(|| host::begin_task(tr("Connect to Codeup", "连接云效"), false));
        let user: Identity = request("/platform/user", None, connection)?;
        let org = org
            .or(user.last)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| tr("Set the organization ID", "请配置组织 ID").to_owned())?;
        let repo = match id {
            Some(id) => id,
            None => {
                let path = format!(
                    "{}/repositories/{}",
                    organization_root(&org),
                    enc(repository)
                );
                let id = request::<Repo>(&path, None, connection)?.id;
                if id == 0 {
                    return Err(repository_required());
                }
                id
            }
        };
        Ok(Self {
            org,
            repo,
            uid: user.id,
            connection,
        })
    }
    fn root(&self) -> String {
        organization_root(&self.org)
    }
    fn get<T: DeserializeOwned>(&self, tail: &str) -> ResultOf<T> {
        request(&format!("{}/{tail}", self.root()), None, self.connection)
    }
    fn mr(m: &Mr) -> String {
        format!(
            "repositories/{}/changeRequests/{}",
            m.target_project_id, m.local_id
        )
    }
    fn list_path(&self, query: &ListQuery, state: ListState, page: usize, size: usize) -> String {
        let id = self.repo;
        let mut path = format!(
            "changeRequests?page={page}&perPage={size}&orderBy=updated_at&sort=desc&projectIds={id}"
        );
        for (key, fixed, people) in [
            ("authorIds", Filter::Mine, &query.authors),
            ("reviewerIds", Filter::Pending, &query.reviewers),
        ] {
            if query.scope == fixed {
                path += &format!("&{key}={}", enc(&self.uid));
            } else if !people.is_empty() {
                let ids = people
                    .iter()
                    .map(|p| enc(&p.id))
                    .collect::<Vec<_>>()
                    .join(",");
                path += &format!("&{key}={ids}");
            }
        }
        if state != ListState::All {
            path += &format!("&state={}", state.key());
        }
        if !query.search.is_empty() {
            path += &format!("&search={}", enc(&query.search));
        }
        path
    }

    fn list_response(&self, path: &str) -> ResultOf<(Vec<Mr>, Option<usize>)> {
        #[cfg(any(test, feature = "preview"))]
        if self.demo() {
            return self.get(path).map(|rows| (rows, None));
        }
        let response = send(&format!("{}/{path}", self.root()), None, self.connection)?;
        let total = response
            .headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case("x-total"))
            .and_then(|(_, value)| value.trim().parse().ok());
        let rows = decode(response, false)?.ok_or_else(not_found)?;
        Ok((rows, total))
    }

    pub fn state_total(&self, query: &ListQuery, state: ListState) -> ResultOf<Option<usize>> {
        let size = if self.demo() { PAGE } else { 1 };
        let path = self.list_path(query, state, 1, size);
        let (rows, total) = self.list_response(&path)?;
        Ok(total.or_else(|| (rows.len() < size).then_some(rows.len())))
    }

    pub fn list(&self, query: &ListQuery, page: usize) -> ResultOf<RequestPage> {
        // Keep a single host invocation small when Codeup needs per-MR lookups.
        let size = if !query.labels.is_empty() || !query.kinds.is_empty() {
            5
        } else {
            PAGE
        };
        let state = if query.scope == Filter::Pending || !query.kinds.is_empty() {
            ListState::Opened
        } else {
            query.state
        };
        let path = self.list_path(query, state, page, size);
        let (mut list, total) = self.list_response(&path)?;
        let more = total.map_or(list.len() == size, |n| page * size < n);
        let scanned = list.len();
        let last = list.last().map(|mr| (mr.target_project_id, mr.local_id));
        if list.is_empty() && more {
            return Err(tr(
                "Codeup returned an empty page. Refresh the list.",
                "云效返回了空页，请刷新列表。",
            )
            .into());
        }
        if state != ListState::All {
            for mr in &mut list {
                if mr.state().is_none() {
                    mr.status = Some(state.key().to_ascii_uppercase());
                }
            }
        } else if list.iter().any(|m| m.state().is_none()) {
            // Older responses omit state. Match the same scoped query in batches.
            for scope in [ListState::Opened, ListState::Closed] {
                if list.iter().all(|m| m.state().is_some()) {
                    break;
                }
                let prefix = self.list_path(query, scope, 1, (page * size).min(100));
                let matches: Vec<Mr> = self.get(&prefix)?;
                for m in list.iter_mut().filter(|m| m.state().is_none()) {
                    if matches.iter().any(|n| {
                        (n.target_project_id, n.local_id) == (m.target_project_id, m.local_id)
                    }) {
                        m.status = Some(scope.key().to_ascii_uppercase());
                    }
                }
            }
        }
        let mut rows = Vec::new();
        for mut mr in list {
            if !query.matches_basic(&mr, &self.uid) {
                continue;
            }
            if !query.kinds.is_empty() && mr.state() == Some("OPENED") {
                mr = self.detail(&mr)?;
                if matches!(mr.state(), None | Some("OPENED")) {
                    return Err(tr(
                        "Codeup did not return a review type.",
                        "云效没有返回该合并请求的评审类型。",
                    )
                    .into());
                }
            }
            if !query.matches_kind(&mr) {
                continue;
            }
            if !query.labels.is_empty() && mr.labels.is_none() {
                mr.labels = Some(self.get(&format!("{}/labels", Self::mr(&mr)))?);
            }
            if query.matches(&mr, &self.uid) {
                rows.push(mr);
            }
        }
        Ok(RequestPage {
            rows,
            more,
            scanned,
            last,
            total,
        })
    }
    pub fn branches(&self, page: usize, search: &str) -> ResultOf<Vec<Branch>> {
        let repo = self.repo;
        self.get(&format!(
            "repositories/{repo}/branches?page={page}&perPage={PAGE}&sort=updated_desc&search={}",
            enc(search)
        ))
    }

    pub fn compare_branches(&self, source: &str, target: &str) -> ResultOf<BranchComparison> {
        let repo = self.repo;
        #[derive(Deserialize)]
        struct Response {
            commits: Vec<CommitSummary>,
            diffs: Vec<ComparedFile>,
        }
        let _task = self.task(tr("Compare Codeup branches", "对比云效分支"));
        let mut comparison: Response = self.get(&format!(
            "repositories/{repo}/compares?from={}&to={}&sourceType=branch&targetType=branch&straight=false",
            enc(target),
            enc(source)
        ))?;
        comparison.commits.sort_by_cached_key(|commit| {
            std::cmp::Reverse(
                commit
                    .committed_date
                    .as_deref()
                    .and_then(|date| chrono::DateTime::parse_from_rfc3339(date).ok()),
            )
        });
        let mut lines = ChangedLines::default();
        let mut diffs = Vec::with_capacity(comparison.diffs.len());
        for mut file in comparison.diffs {
            file.change.validate()?;
            if let Some((added, deleted)) = file.line_counts() {
                file.change.add_lines = Some(added);
                file.change.del_lines = Some(deleted);
            }
            lines.include(&file.change);
            diffs.push(file.change);
        }
        Ok(BranchComparison {
            commits: comparison.commits,
            diffs,
            lines,
        })
    }

    pub fn commit_web_url(&self, commit: &CommitSummary) -> ResultOf<String> {
        if !is_full_sha(&commit.id) {
            return Err(not_found());
        }
        if let Some(url) = &commit.web_url
            && let Some((repo_url, sha)) = url.rsplit_once("/commit/")
            && sha == commit.id
            && codeup_web_repo(repo_url).is_some()
        {
            return Ok(url.clone());
        }
        Ok(format!(
            "https://codeup.aliyun.com/{}/commit/{}",
            self.repository_path()?,
            commit.id
        ))
    }

    pub(crate) fn repository_path(&self) -> ResultOf<String> {
        let repo = self.repo;
        let details: Repo = self.get(&format!("repositories/{repo}"))?;
        let path = details
            .web_url
            .as_deref()
            .filter(|_| details.id == repo)
            .and_then(codeup_web_repo)
            .ok_or_else(not_found)?;
        Ok(path.to_owned())
    }

    pub fn repository_members(&self) -> ResultOf<Vec<Member>> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Entry {
            member_type: String,
            state: Option<String>,
            user_id: Option<String>,
            name: String,
            username: Option<String>,
        }
        let repo = self.repo;
        let entries: Vec<Entry> = self.get(&format!("repositories/{repo}/members"))?;
        let mut seen = HashSet::new();
        Ok(entries
            .into_iter()
            .filter_map(|entry| {
                let id = entry.user_id?;
                if entry.member_type != "USERS"
                    || entry.state.as_deref() == Some("blocked")
                    || id.is_empty()
                    || entry.name.is_empty()
                    || !seen.insert(id.clone())
                {
                    return None;
                }
                Some(Member {
                    user_id: id,
                    name: entry.name,
                    username: entry.username,
                })
            })
            .collect())
    }

    pub fn members(&self, page: usize, search: &str) -> ResultOf<Vec<Member>> {
        let path = format!("/platform/organizations/{}/members:search", enc(&self.org));
        let body = serde_json::json!({
            "query": search, "statuses": ["ENABLED"], "page": page, "perPage": PAGE
        });
        request(&path, Some(&body.to_string()), self.connection)
    }

    pub fn recent_reviewers(&self) -> ResultOf<Vec<Member>> {
        let repo = self.repo;
        let recent: Vec<Mr> = self.get(&format!(
            "changeRequests?page=1&perPage={PAGE}&projectIds={repo}&authorIds={}&orderBy=created_at&sort=desc",
            enc(&self.uid)
        ))?;
        let mut seen = HashSet::new();
        let reviewers = recent
            .into_iter()
            .filter(|mr| {
                mr.target_project_id == repo && mr.author.user_id.as_deref() == Some(&self.uid)
            })
            .filter_map(|mr| mr.reviewers)
            .flatten()
            .filter_map(|person| {
                let user_id = person.user_id?;
                if user_id.is_empty() || person.name.is_empty() || !seen.insert(user_id.clone()) {
                    return None;
                }
                Some(Member {
                    name: person.name,
                    user_id,
                    username: None,
                })
            })
            .take(6)
            .collect();
        Ok(reviewers)
    }

    pub fn projects(&self, page: usize, search: &str) -> ResultOf<Vec<ProjexProject>> {
        self.projex_search("projects", "name", page, search, serde_json::json!({}))
    }

    pub fn project_work_items(
        &self,
        project: &str,
        page: usize,
        search: &str,
    ) -> ResultOf<Vec<WorkItem>> {
        let mut body = serde_json::json!({
            "spaceId": project,
            "spaceType": "Project",
            "category": "Req,Task,Bug,Risk,Request,Topic"
        });
        if search.is_empty() {
            let related = ["assignedTo", "creator"].map(|field| {
                [serde_json::json!({
                    "fieldIdentifier":field, "operator":"CONTAINS", "value":[self.uid],
                    "toValue":null, "className":"user", "format":"list"
                })]
            });
            body["conditions"] =
                serde_json::json!(serde_json::json!({"conditionGroups": related}).to_string());
        }
        self.projex_search("workitems", "subject", page, search, body)
    }

    fn projex_search<T: DeserializeOwned>(
        &self,
        resource: &str,
        field: &str,
        page: usize,
        search: &str,
        mut body: serde_json::Value,
    ) -> ResultOf<T> {
        let path = format!("/projex/organizations/{}/{resource}:search", enc(&self.org));
        body["page"] = serde_json::json!(page);
        body["perPage"] = serde_json::json!(PAGE);
        if !search.is_empty() {
            let filters = serde_json::json!({
                "conditionGroups": [[{
                    "fieldIdentifier": field,
                    "operator": "CONTAINS",
                    "value": [search],
                    "toValue": null,
                    "className": "string",
                    "format": "input"
                }]]
            });
            body["conditions"] = serde_json::json!(filters.to_string());
        }
        request(&path, Some(&body.to_string()), self.connection)
    }

    pub fn templates(&self) -> ResultOf<TemplateCatalog> {
        let repo = self.repo;
        let _task = self.task(tr("Load merge request templates", "加载合并请求模板"));
        let info: Repo = self.get(&format!("repositories/{repo}"))?;
        let reference = info
            .default_branch
            .filter(|name| !name.is_empty())
            .ok_or_else(|| {
                tr(
                    "The repository has no default branch.",
                    "代码库没有默认分支。",
                )
                .to_owned()
            })?;
        let mut files = Vec::new();
        for root in self.template_entries(repo, &reference, "")? {
            let directory = root.name.to_ascii_lowercase();
            if root.kind != "tree"
                || !matches!(
                    directory.as_str(),
                    ".aliyun" | ".github" | ".gitee" | ".gitlab"
                )
            {
                continue;
            }
            if directory == ".gitlab" {
                for child in self.template_entries(repo, &reference, &root.path)? {
                    if child.kind == "tree"
                        && child.name.eq_ignore_ascii_case("merge_request_templates")
                    {
                        files.extend(
                            self.template_entries(repo, &reference, &child.path)?
                                .into_iter()
                                .filter(|file| file.name.eq_ignore_ascii_case("default.md")),
                        );
                    }
                }
            } else {
                for child in self.template_entries(repo, &reference, &root.path)? {
                    if child.kind == "tree"
                        && child.name.eq_ignore_ascii_case("PULL_REQUEST_TEMPLATE")
                    {
                        files.extend(
                            self.template_entries(repo, &reference, &child.path)?
                                .into_iter()
                                .filter(|file| file.name.to_ascii_lowercase().ends_with(".md")),
                        );
                    } else if child.name.eq_ignore_ascii_case("pull_request_template.md") {
                        files.push(child);
                    }
                }
            }
        }
        let mut files: Vec<_> = files
            .into_iter()
            .filter(|entry| {
                entry.kind == "blob"
                    && matches!(entry.mode.as_str(), "100644" | "100755")
                    && !entry.is_lfs
                    && !entry.id.is_empty()
            })
            .map(|entry| TemplateFile {
                path: entry.path,
                blob_id: entry.id,
            })
            .collect();
        files.sort_by(|a, b| a.path.cmp(&b.path));
        files.dedup_by(|a, b| a.path == b.path);
        Ok(TemplateCatalog { reference, files })
    }

    fn template_entries(
        &self,
        repo: u64,
        reference: &str,
        directory: &str,
    ) -> ResultOf<Vec<TemplateEntry>> {
        let entries: Vec<TemplateEntry> = self.get(&format!(
            "repositories/{repo}/files/tree?type=DIRECT&ref={}&path={}",
            enc(reference),
            enc(directory)
        ))?;
        Ok(entries
            .into_iter()
            .filter(|file| {
                !file.name.is_empty()
                    && !matches!(file.name.as_str(), "." | "..")
                    && !file.name.contains(['/', '\\', '\0'])
                    && file
                        .path
                        .rsplit_once('/')
                        .unwrap_or(("", file.path.as_str()))
                        == (directory, file.name.as_str())
            })
            .collect())
    }

    pub fn template_text(&self, reference: &str, file: &TemplateFile) -> ResultOf<String> {
        let repo = self.repo;
        let blob: Blob = self.get(&format!(
            "repositories/{repo}/files/{}?ref={}",
            enc(&file.path),
            enc(reference)
        ))?;
        if blob.blob_id != file.blob_id {
            return Err(tr(
                "The template changed. Reopen the template menu to reload it.",
                "模板已更新，请重新打开模板菜单以加载最新版本。",
            )
            .into());
        }
        let text = Self::decode(blob)?;
        if text.chars().count() > 10_000 {
            return Err(tr(
                "The template exceeds the description limit.",
                "模板超过描述的字数限制。",
            )
            .into());
        }
        Ok(text)
    }

    pub fn repository_labels(&self, page: usize, search: &str) -> ResultOf<Vec<RepositoryLabel>> {
        let repo = self.repo;
        self.get(&format!(
            "repositories/{repo}/labels?page={page}&per_page={PAGE}&search={}",
            enc(search)
        ))
    }

    pub fn save_label(
        &self,
        id: Option<&str>,
        name: &str,
        description: &str,
        color: &str,
    ) -> ResultOf<RepositoryLabel> {
        let repo = self.repo;
        if self.demo() || name.trim().is_empty() || !LABEL_COLORS.contains(&color) {
            return Err(tr("Check the label name and color.", "请检查类标名称及颜色。").into());
        }
        let _task = self.task(tr("Save Codeup label", "保存云效类标"));
        let mut path = format!("{}/repositories/{repo}/labels", self.root());
        let method = if let Some(id) = id {
            path.push('/');
            path.push_str(&enc(id));
            "PUT"
        } else {
            "POST"
        };
        let body = serde_json::json!({
            "label_name": name.trim(), "label_color": color, "label_description": description
        })
        .to_string();
        let uncertain = || {
            tr(
                "Save not confirmed. Check the repository labels before retrying.",
                "保存结果未确认，请核对仓库类标后再试。",
            )
            .to_owned()
        };
        let response =
            send(&path, Some((method, &body)), self.connection).map_err(|_| uncertain())?;
        match response.status {
            200 | 201 => {
                let label: RepositoryLabel =
                    serde_json::from_slice(&response.body).map_err(|_| uncertain())?;
                if label.id.is_empty() || id.is_some_and(|id| id != label.id) {
                    return Err(uncertain());
                }
                Ok(label)
            }
            401 | 403 => Err(tr(
                "Check your permission to edit repository labels.",
                "请检查仓库类标编辑权限。",
            )
            .into()),
            400 | 409 | 422 => Err(tr(
                "Check the label name for duplicates or invalid characters.",
                "请检查类标名称是否重复或包含无效字符。",
            )
            .into()),
            _ => Err(uncertain()),
        }
    }

    pub fn work_item(&self, id: &str) -> ResultOf<WorkItem> {
        if id.is_empty()
            || id.len() > 128
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Err(tr(
                "Enter a valid Yunxiao work item ID.",
                "请输入有效的云效工作项 ID。",
            )
            .into());
        }
        let path = format!(
            "/projex/organizations/{}/workitems/{}",
            enc(&self.org),
            enc(id)
        );
        match lookup::<WorkItem>(&path, None, self.connection)? {
            Some(item) if item.id == id => Ok(item),
            _ => Err(tr(
                "Work item not found in this organization.",
                "当前组织中找不到该工作项。",
            )
            .into()),
        }
    }

    pub fn attach_labels(&self, mr: &Mr, ids: &[String], retry: bool) -> ResultOf<()> {
        if self.repo != mr.target_project_id {
            return Err(repository_required());
        }
        let _task = self.task(tr("Attach merge request labels", "关联合并请求类标"));
        let tail = format!("{}/labels", Self::mr(mr));
        let mut missing: Vec<_> = ids.iter().collect();
        if retry {
            let attached = self.attached_labels(mr)?;
            missing.retain(|id| !attached.iter().any(|label| &label.id == *id));
        }
        if missing.is_empty() {
            return Ok(());
        }
        #[derive(Deserialize)]
        struct AttachResult {
            result: bool,
        }
        let path = format!("{}/{tail}", self.root());
        let body = serde_json::json!({ "label_id_list": missing }).to_string();
        let response: AttachResult = request(&path, Some(&body), self.connection)?;
        if response.result {
            Ok(())
        } else {
            Err(tr("Codeup did not confirm the labels.", "云效未确认关联类标。").into())
        }
    }

    pub fn create(&self, draft: &NewMr<'_>) -> Result<Mr, CreateError> {
        let repo = self.repo;
        draft.validate(repo).map_err(CreateError::Rejected)?;
        let path = format!("{}/repositories/{repo}/changeRequests", self.root());
        let body =
            serde_json::to_string(draft).map_err(|e| CreateError::Rejected(e.to_string()))?;

        #[cfg(any(feature = "preview", test))]
        let response = if self.connection == Connection::Sample {
            crate::sample::response(&path, Some(&body))
                .and_then(|value| serde_json::from_value(value).map_err(|e| e.to_string()))
                .map_err(CreateError::Rejected)?
        } else {
            self.send_create(&path, &body)?
        };
        #[cfg(not(any(feature = "preview", test)))]
        let response = self.send_create(&path, &body)?;

        let mr: Mr = response;
        if mr.local_id == 0
            || mr.target_project_id != repo
            || mr.source_project_id != repo
            || mr.source_branch != draft.source_branch
            || mr.target_branch != draft.target_branch
        {
            return Err(CreateError::Unconfirmed);
        }
        Ok(mr)
    }

    fn send_create(&self, path: &str, body: &str) -> Result<Mr, CreateError> {
        let response = send(path, Some(("POST", body)), self.connection)
            .map_err(|_| CreateError::Unconfirmed)?;
        let reason = match response.status {
            200 | 201 => {
                return serde_json::from_slice(&response.body)
                    .map_err(|_| CreateError::Unconfirmed);
            }
            401 | 403 => tr(
                "Check your Codeup sign-in and permission to create merge requests",
                "请检查云效登录状态及新建合并请求权限",
            ),
            404 => tr(
                "Repository or branch no longer exists",
                "代码库或分支已不存在",
            ),
            409 => tr(
                "A matching merge request may already exist. Check the list in Codeup.",
                "可能已有相同的合并请求，请在云效查看列表",
            ),
            400 | 422 => tr(
                "Codeup could not create this request. Check the branches and reviewers.",
                "云效无法创建合并请求，请核对分支和评审人",
            ),
            429 => tr("Rate limit reached. Retry later.", "请求频繁，请稍后重试"),
            _ => return Err(CreateError::Unconfirmed),
        };
        Err(CreateError::Rejected(format!(
            "{reason} (HTTP {})",
            response.status
        )))
    }

    pub fn detail(&self, m: &Mr) -> ResultOf<Mr> {
        let d: Mr = self.get(&Self::mr(m))?;
        if d.target_project_id != m.target_project_id || d.local_id != m.local_id {
            return Err("Mismatched merge request".into());
        }
        Ok(d)
    }
    pub fn patches(&self, m: &Mr) -> ResultOf<Vec<Patch>> {
        self.get(&format!("{}/diffs/patches", Self::mr(m)))
    }
    pub fn tree(&self, m: &Mr, p: &Pair) -> ResultOf<Vec<Change>> {
        if p.range().review_bases.is_none() {
            return self.exact_changes(m, p.range());
        }
        let tree: ChangeTree = self.get(&format!(
            "{}/diffs/changeTree?fromPatchSetId={}&toPatchSetId={}",
            Self::mr(m),
            enc(&p.left.patch_set_biz_id),
            enc(&p.right.patch_set_biz_id)
        ))?;
        if tree.count != tree.changed_tree_items.len() {
            return Err(tr(
                "Incomplete change tree. Open in Codeup.",
                "变更列表不完整，请在云效查看",
            )
            .into());
        }
        for c in &tree.changed_tree_items {
            c.validate()?;
        }
        Ok(tree.changed_tree_items)
    }
    fn comparison_repo(m: &Mr, range: Range<'_>) -> u64 {
        if range.right.side == Side::MergeTarget {
            m.target_project_id
        } else {
            m.source_project_id
        }
    }
    fn compare<T: DeserializeOwned>(
        &self,
        repo: u64,
        left: &str,
        right: &str,
        straight: bool,
    ) -> ResultOf<T> {
        self.get(&format!(
            "repositories/{repo}/compares?from={}&to={}&straight={straight}",
            enc(left),
            enc(right)
        ))
    }
    pub fn commits(&self, m: &Mr, patches: &[Patch]) -> ResultOf<Vec<Commit>> {
        #[derive(Deserialize)]
        struct History {
            commits: Vec<Commit>,
        }
        let latest = Pair::latest(patches)?;
        let range = latest.range();
        let _task = self.task(tr("Load merge request commits", "加载合并请求提交记录"));
        let history: History = self.compare(
            Self::comparison_repo(m, range),
            range.left.sha,
            range.right.sha,
            false,
        )?;
        if history.commits.iter().any(|c| c.id.is_empty()) {
            return Err("Missing commit ID".into());
        }
        Ok(history.commits)
    }
    pub fn exact_changes(&self, m: &Mr, range: Range<'_>) -> ResultOf<Vec<Change>> {
        self.exact_changes_in(
            Self::comparison_repo(m, range),
            range.left.sha,
            range.right.sha,
        )
    }
    pub fn exact_changes_in(&self, repo: u64, left: &str, right: &str) -> ResultOf<Vec<Change>> {
        #[derive(Deserialize)]
        struct Changes {
            diffs: Vec<Change>,
        }
        let data: Changes = self.compare(repo, left, right, true)?;
        for c in &data.diffs {
            c.validate()?;
        }
        Ok(data.diffs)
    }
    pub fn comments(&self, m: &Mr, unresolved: bool) -> ResultOf<Vec<Comment>> {
        let _task = self.task(tr("Load Codeup discussions", "加载云效讨论"));
        let path = format!("{}/{}/comments/list", self.root(), Self::mr(m));
        // Without a comment type Codeup can return only the global discussion.
        let mut items = Vec::new();
        for kind in ["INLINE_COMMENT", "GLOBAL_COMMENT"] {
            for resolved in [false, true] {
                if unresolved && resolved {
                    break;
                }
                let body =
                    serde_json::json!({"state":"OPENED","resolved":resolved,"commentType":kind})
                        .to_string();
                let page: Vec<Comment> = request(&path, Some(&body), self.connection)?;
                items.extend(page.into_iter().filter(|c| !c.is_deleted));
            }
        }
        Ok(items)
    }
    fn write(&self, m: &Mr, method: &str, endpoint: &str, body: serde_json::Value) -> ResultOf<()> {
        let _task = self.task(tr("Update Codeup discussion", "更新云效讨论"));
        let url = format!("{}/{}/{endpoint}", self.root(), Self::mr(m));
        let reply: serde_json::Value =
            lookup(&url, Some((method, &body.to_string())), self.connection)?
                .ok_or_else(not_found)?;
        if reply == false
            || reply.get("result").is_some_and(|value| value == false)
            || reply.get("success").is_some_and(|value| value == false)
        {
            return Err(tr("Codeup rejected the review action", "云效未接受此评审操作").into());
        }
        Ok(())
    }

    pub fn post_comment(&self, m: &Mr, anchor: CommentAnchor<'_>, content: &str) -> ResultOf<()> {
        let content = content.trim();
        if content.is_empty() || content.chars().count() > 65_535 {
            return Err(tr("Enter 1 to 65,535 characters", "请输入 1 到 65,535 个字符").into());
        }
        let mut body = serde_json::json!({
            "comment_type": if anchor.file.is_some() { "INLINE_COMMENT" } else { "GLOBAL_COMMENT" },
            "content": content,
            "draft": false,
            "resolved": false,
            "patchset_biz_id": anchor.patch,
        });
        if let Some((path, line, from, to)) = anchor.file {
            body["file_path"] = serde_json::json!(path);
            body["line_number"] = serde_json::json!(line);
            body["from_patchset_biz_id"] = serde_json::json!(from);
            body["to_patchset_biz_id"] = serde_json::json!(to);
        }
        if let Some(parent) = anchor.parent {
            body["parent_comment_biz_id"] = serde_json::json!(parent);
        }
        self.write(m, "POST", "comments", body)
    }

    pub fn resolve(&self, m: &Mr, id: &str) -> ResultOf<()> {
        if id.is_empty() {
            return Err("Missing discussion ID".into());
        }
        self.write(
            m,
            "PUT",
            &format!("comments/{}", enc(id)),
            serde_json::json!({"resolved":true}),
        )
    }

    pub(crate) fn attached_labels(&self, mr: &Mr) -> ResultOf<Vec<RepositoryLabel>> {
        self.get(&format!("{}/labels", Self::mr(mr)))
    }

    pub(crate) fn change_request(&self, m: &Mr, change: &crate::actions::Change) -> ResultOf<()> {
        use crate::actions::Change::*;
        use serde_json::json;
        if self.demo() {
            return Err("Sample is read-only".into());
        }
        let base = format!("{}/{}", self.root(), Self::mr(m));
        let (method, url, body) = match change {
            Review { opinion, comment } => {
                let mut body = json!({"reviewOpinion": opinion});
                if !comment.trim().is_empty() {
                    body["reviewComment"] = json!(comment.trim())
                }
                ("POST", format!("{base}/review"), body)
            }
            Merge { strategy, message } => {
                let mut body = json!({"mergeType":strategy,"removeSourceBranch":false});
                if !message.trim().is_empty() {
                    body["mergeMessage"] = json!(message.trim())
                }
                ("POST", format!("{base}/merge"), body)
            }
            Close => ("POST", format!("{base}/close"), json!({})),
            Reopen => ("POST", format!("{base}/reopen"), json!({})),
            Title { title } => ("PUT", base, json!({"title":title.trim()})),
            Description { description } => ("PUT", base, json!({"description":description})),
            Reviewers { ids } => (
                "POST",
                format!("{base}/person/REVIEWER"),
                json!({"userIds":ids}),
            ),
            Labels { ids } => return self.attach_labels(m, ids, true),
            WorkItem { id } => (
                "POST",
                format!(
                    "/projex/organizations/{}/workitems/{}/extRelationRecords",
                    enc(&self.org),
                    enc(id)
                ),
                json!({"category":"codeupMergeRequest","projectId":m.target_project_id.to_string(),
                  "mergeRequestId":m.local_id.to_string(),"url":m.url()?,"title":m.title,
                  "sourceBranch":m.source_branch,"targetBranch":m.target_branch}),
            ),
        };
        let uncertain = || {
            tr(
                "Result unknown. Check Codeup before retrying.",
                "操作结果未确认，请先在云效核对，避免重复提交。",
            )
            .to_owned()
        };
        let response = send(&url, Some((method, &body.to_string())), self.connection)
            .map_err(|_| uncertain())?;
        match response.status {
            200 | 201 => {
                let result: serde_json::Value =
                    serde_json::from_slice(&response.body).map_err(|_| uncertain())?;
                if result == false
                    || result.get("result") == Some(&json!(false))
                    || result.get("success") == Some(&json!(false))
                {
                    return Err(tr("Codeup rejected this action.", "云效未接受此操作。").into());
                }
                let confirmed = match change {
                    Merge { .. } => {
                        result["localId"] == m.local_id
                            && result["targetProjectId"] == m.target_project_id
                            && result["status"] == "MERGED"
                    }
                    WorkItem { .. } => result["id"].as_str().is_some_and(|id| !id.is_empty()),
                    _ => result == true || result["result"] == true,
                };
                if confirmed { Ok(()) } else { Err(uncertain()) }
            }
            401 | 403 => Err(tr(
                "Check your sign-in and write permissions.",
                "请检查登录状态和操作权限。",
            )
            .into()),
            409 => Err(crate::actions::stale()),
            400..=499 => Err(format!(
                "{} (HTTP {})",
                tr("Codeup rejected this action.", "云效未接受此操作。"),
                response.status
            )),
            _ => Err(uncertain()),
        }
    }

    pub fn ci(&self, m: &Mr, p: &Pair) -> ResultOf<Ci> {
        let _task = self.task(tr("Load automated checks", "加载自动化检查"));
        self.get(&format!(
            "{}/ciCheckList?patchSetBizId={}",
            Self::mr(m),
            enc(&p.right.patch_set_biz_id)
        ))
    }
    // The compare endpoint exposes the commits after the merge base, but not
    // the base SHA. Parents outside that set are candidates, never proof.
    fn base_candidates(&self, m: &Mr, range: Range<'_>) -> ResultOf<Vec<String>> {
        #[derive(Deserialize)]
        struct Graph {
            commits: Vec<CommitSummary>,
        }
        let graph: Graph = self.compare(
            Self::comparison_repo(m, range),
            range.left.sha,
            range.right.sha,
            false,
        )?;
        Ok(boundary_parents(
            graph.commits.iter().rev(),
            range.left.sha,
            range.right.sha,
        ))
    }

    fn blob(
        &self,
        repo: u64,
        reference: &str,
        path: Option<&str>,
        expected: Option<&str>,
        bases: impl FnOnce() -> ResultOf<Vec<String>>,
    ) -> ResultOf<String> {
        let path = path.filter(|s| !s.is_empty()).ok_or("Missing file path")?;
        let id = expected
            .filter(|s| !s.is_empty())
            .ok_or("Missing file object ID")?;
        let url = format!(
            "{}/repositories/{repo}/files/{}?ref=",
            self.root(),
            enc(path)
        );
        let read = |sha: &str| -> ResultOf<Option<Blob>> {
            lookup(&format!("{url}{}", enc(sha)), None, self.connection)
        };
        let initial = read(reference)?;
        let missing = initial.is_none();
        if let Some(b) = initial
            && b.blob_id == id
        {
            return Self::decode(b);
        }
        for sha in bases()? {
            if let Some(b) = read(&sha)?
                && b.blob_id == id
            {
                return Self::decode(b);
            }
        }
        if missing {
            return Err(not_found());
        }
        Err(tr(
            "File differs from the reviewed snapshot. Open in Codeup.",
            "文件与评审基准不符，请在云效查看",
        )
        .into())
    }

    fn decode(b: Blob) -> ResultOf<String> {
        let msg = tr("Unsupported or binary content", "不支持的编码或二进制内容");
        let txt = match b.encoding.as_str() {
            "base64" => String::from_utf8(STANDARD.decode(b.content.as_bytes()).map_err(|_| msg)?)
                .map_err(|_| msg)?,
            "text" => b.content,
            _ => return Err(msg.into()),
        };
        if txt.contains('\0') {
            return Err(msg.into());
        }
        if txt.len() > 1024 * 1024 {
            return Err(tr(
                "File over 1 MiB. Open in Codeup.",
                "文件超过 1 MiB，请在云效查看",
            )
            .into());
        }
        Ok(txt)
    }
    pub fn diff(&self, m: &Mr, p: Range<'_>, c: &Change) -> ResultOf<TextPair> {
        let repo = |side| match side {
            Side::MergeSource => m.source_project_id,
            Side::MergeTarget => m.target_project_id,
        };
        self.snapshot(
            (repo(p.left.side), p.left.sha),
            (repo(p.right.side), p.right.sha),
            c,
            || {
                let Some(bases) = p.review_bases else {
                    return Ok(vec![]);
                };
                if let Some(ids) = bases.get() {
                    return Ok(ids.clone());
                }
                let ids = self.base_candidates(m, p)?;
                Ok(bases.get_or_init(|| ids).clone())
            },
        )
    }
    pub fn snapshot(
        &self,
        left_ref: (u64, &str),
        right_ref: (u64, &str),
        c: &Change,
        bases: impl FnOnce() -> ResultOf<Vec<String>>,
    ) -> ResultOf<TextPair> {
        if c.is_binary {
            return Err(tr("Binary file · no text preview", "二进制文件，无法预览文本").into());
        }
        let _task = self.task(tr("Load Codeup file changes", "加载云效文件改动"));
        let left = (!c.new_file)
            .then(|| {
                self.blob(
                    left_ref.0,
                    left_ref.1,
                    c.old_path.as_deref(),
                    c.old_object_id.as_deref(),
                    bases,
                )
            })
            .transpose()?;
        let right = (!c.deleted_file)
            .then(|| {
                self.blob(
                    right_ref.0,
                    right_ref.1,
                    c.new_path.as_deref(),
                    c.new_object_id.as_deref(),
                    || Ok(vec![]),
                )
            })
            .transpose()?;
        Ok(TextPair { left, right })
    }
}

fn codeup_web_repo(url: &str) -> Option<&str> {
    (url.starts_with("https://codeup.aliyun.com/")
        && !url.chars().any(|c| c.is_control() || c.is_whitespace()))
    .then(|| remote_path(url))
    .flatten()
}

impl Comment {
    pub fn reply_anchor(&self) -> ResultOf<CommentAnchor<'_>> {
        let missing = || {
            tr(
                "The thread has no complete review coordinates. Open it in Codeup.",
                "讨论缺少完整的评审定位信息，请在云效打开",
            )
            .to_owned()
        };
        let patch = self
            .patch
            .as_ref()
            .map(|p| p.patch_set_biz_id.as_str())
            .filter(|p| !p.is_empty())
            .ok_or_else(missing)?;
        let parent = self
            .comment_biz_id
            .as_deref()
            .filter(|id| !id.is_empty())
            .ok_or_else(missing)?;
        let file = self
            .path
            .as_deref()
            .filter(|p| !p.is_empty())
            .map(|path| {
                let line = self
                    .line_number
                    .and_then(|n| u32::try_from(n).ok())
                    .filter(|n| *n > 0)
                    .ok_or_else(missing)?;
                let from = self
                    .from_patchset_biz_id
                    .as_deref()
                    .filter(|p| !p.is_empty())
                    .ok_or_else(missing)?;
                let to = self
                    .to_patchset_biz_id
                    .as_deref()
                    .filter(|p| !p.is_empty())
                    .ok_or_else(missing)?;
                if patch != from && patch != to {
                    return Err(missing());
                }
                Ok((path, line, from, to))
            })
            .transpose()?;
        Ok(CommentAnchor {
            patch,
            parent: Some(parent),
            file,
        })
    }
}
