//! Fixed-origin Codeup API, with review writes scoped to an explicit merge request.
mod cache;
pub(crate) mod catalog;
mod comments;
mod links;
mod pending;
use crate::reads::{Read, immediate};

mod templates;
use crate::{ResultOf, model::*, tr};
use base64::{Engine, engine::general_purpose::STANDARD};
#[cfg(not(feature = "preview"))]
pub(crate) use comments::text as comment_text;
pub(crate) use comments::{CommentEdit, Publication};
#[cfg(not(feature = "preview"))]
pub(crate) use links::MrView;
pub(crate) use links::{RequestLink, request_number, valid_id};
use openidea_plugin::{HttpRequest, HttpResponse, host};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde::{Deserialize, de::DeserializeOwned};
use std::collections::HashSet;
pub(crate) use templates::{TemplateCatalog, TemplateFile};

const ROOT: &str = "https://openapi-rdc.aliyuncs.com/oapi/v1";
pub(crate) const MAX_DESCRIPTION_CHARS: usize = 10_000;
pub(crate) const MAX_COMMENT_CHARS: usize = 65_535;
pub const PAGE: usize = 20;
pub const LABEL_COLORS: [&str; 12] = [
    "#006AD4", "#2FA6A4", "#6190AC", "#4B81D0", "#4D5DBB", "#A16AD7", "#3BA630", "#95B44F",
    "#AA945F", "#B36A53", "#FD842F", "#EF433B",
];
pub(crate) fn enc(s: &str) -> String {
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
    #[cfg(any(test, feature = "preview"))]
    Sample,
    Browser,
    Personal,
}

impl Connection {
    fn current() -> ResultOf<Self> {
        if host::secret_is_set(crate::auth::ACCESS) {
            Ok(Self::Browser)
        } else if host::secret_is_set("token") {
            Ok(Self::Personal)
        } else {
            Err(tr(
                "Sign in to Yunxiao or set a personal token in plugin settings",
                "点击上方「登录云效」，或在插件设置中填写个人令牌",
            )
            .into())
        }
    }

    fn identity(self) -> ResultOf<Identity> {
        request::<Identity>("/platform/user", None, self)?.checked()
    }

    async fn read_account(self, io: &Read, repository: &str) -> ResultOf<(String, String)> {
        let (namespace, _) = repository.split_once('/').ok_or_else(repository_required)?;
        let user = self
            .read::<Identity>(io, "/platform/user", None)
            .await?
            .checked()?;
        let org = if namespace.len() == 24 && namespace.bytes().all(|b| b.is_ascii_hexdigit()) {
            namespace.to_owned()
        } else {
            user.last.filter(|s| !s.is_empty()).ok_or_else(|| {
                tr(
                    "Could not identify the organization. Check the Codeup remote and your active organization in Yunxiao.",
                    "无法识别组织，请检查 Codeup 远端和云效当前组织。",
                ).to_owned()
            })?
        };
        Ok((user.id, org))
    }

    // Only a failed transport or a temporary HTTP status can preserve a
    // previously verified list. Authentication and decoding errors cannot.
    async fn connect_get<T>(
        self,
        io: &Read,
        path: &str,
        parse: impl FnOnce(HttpResponse) -> ResultOf<T>,
    ) -> Result<T, ConnectError> {
        let response = match self.response(io, path, None).await {
            Ok(response) => response,
            Err(SendError::Transport(e @ openidea_plugin::Error::Failed(_))) => {
                return Err(ConnectError::Offline(e.to_string()));
            }
            Err(e) => return Err(ConnectError::Failed(e.into())),
        };
        let temporary = matches!(response.status, 408 | 429 | 500..=599);
        parse(response).map_err(|error| {
            if temporary {
                ConnectError::Offline(error)
            } else {
                ConnectError::Failed(error)
            }
        })
    }
}

impl Identity {
    fn checked(self) -> ResultOf<Self> {
        if self.id.trim().is_empty() {
            return Err(tr("Missing Codeup user ID", "云效未返回用户 ID").into());
        }
        Ok(self)
    }
}

pub(crate) enum ConnectError {
    Offline(String),
    Failed(String),
}

impl From<String> for ConnectError {
    fn from(message: String) -> Self {
        Self::Failed(message)
    }
}

impl From<ConnectError> for String {
    fn from(error: ConnectError) -> Self {
        match error {
            ConnectError::Offline(message) | ConnectError::Failed(message) => message,
        }
    }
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
    decode(send(path, json, connection, Intent::Read)?, json.is_some())
}

fn response_total(response: &HttpResponse) -> Option<usize> {
    response
        .headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case("x-total"))
        .and_then(|(_, value)| value.trim().parse().ok())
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
        413 => tr("Data exceeds Codeup's size limit", "数据量超出云效接口限制"),
        429 => tr("Rate limit reached. Retry later.", "请求频繁，请稍后重试"),
        _ => tr("Codeup request failed", "云效请求失败"),
    };
    Err(format!("{reason} (HTTP {})", res.status))
}

pub(crate) enum SendError {
    BeforeSend(String),
    Transport(openidea_plugin::Error),
}

impl SendError {
    fn write_error(self, uncertain: impl FnOnce() -> String) -> String {
        match self {
            Self::BeforeSend(reason) => reason,
            Self::Transport(_) => uncertain(),
        }
    }
}

impl From<SendError> for String {
    fn from(error: SendError) -> Self {
        match error {
            SendError::BeforeSend(reason) => reason,
            SendError::Transport(error) => error.to_string(),
        }
    }
}

enum Intent {
    Read,
    Write,
}

const HTTP_TIMEOUT_MS: u32 = 10_000;

fn read_timeout_ms() -> Result<u32, SendError> {
    // Leave time to decode the response and deliver it to the host.
    let budget = host::call_budget();
    let remaining = budget
        .interrupt_ms
        .min(budget.answer_ms.unwrap_or(u32::MAX));
    let available = remaining.saturating_sub(250);
    if available == 0 {
        return Err(SendError::BeforeSend(
            tr(
                "Not enough time left to load Codeup data. Refresh to retry.",
                "本次调用剩余时间不足，请刷新重试。",
            )
            .into(),
        ));
    }
    Ok(available.min(HTTP_TIMEOUT_MS))
}

fn build_request(
    path: &str,
    json: Option<(&str, &str)>,
    connection: Connection,
) -> Result<HttpRequest, SendError> {
    let url = format!("{ROOT}{path}");
    let mut req = HttpRequest::get(&url);
    if let Some((method, body)) = json {
        req.method = method.into();
        if method != "DELETE" {
            // Preserve literal placeholders in user text when OpenIDEA expands body secrets.
            req.body = Some(body.replace("{{secret:", r"\u007b{secret:").into_bytes());
            req = req.header("Content-Type", "application/json");
        }
    }
    req = match connection {
        #[cfg(any(test, feature = "preview"))]
        Connection::Sample => return Err(SendError::BeforeSend("Sample is read-only".into())),
        Connection::Browser => req.header(
            "Authorization",
            &format!("Bearer {}", crate::auth::placeholder(crate::auth::ACCESS)),
        ),
        Connection::Personal => req.header("x-yunxiao-token", "{{secret:token}}"),
    }
    .header("Accept", "application/json");
    Ok(req)
}

fn send(
    path: &str,
    json: Option<(&str, &str)>,
    connection: Connection,
    intent: Intent,
) -> Result<HttpResponse, SendError> {
    let mut req = build_request(path, json, connection)?;
    // OAuth renewal consumes time too. Measure again before each actual read.
    let mut fetch = || {
        req.timeout_ms = Some(match intent {
            Intent::Read => read_timeout_ms()?,
            Intent::Write => HTTP_TIMEOUT_MS,
        });
        host::fetch(&req).map_err(SendError::Transport)
    };
    if connection == Connection::Browser {
        return crate::auth::send(fetch);
    }
    fetch()
}

#[test]
fn user_text_cannot_expand_secrets_and_an_uncertain_write_is_never_replayed() {
    let h = openidea_plugin::mock::MockHost::install().with_capabilities(&[
        "secrets",
        "storage",
        "net:openapi-rdc.aliyuncs.com",
    ]);
    h.declare_secret(crate::auth::ACCESS);
    h.set_secret(crate::auth::ACCESS, "test-access");
    h.on_fetch(|req| {
        let body = std::str::from_utf8(req.body.as_deref().unwrap()).unwrap();
        assert!(!body.contains("{{secret:"));
        assert_eq!(
            serde_json::from_str::<String>(body).unwrap(),
            "{{secret:oauth_refresh}}"
        );
        Err(openidea_plugin::Error::Failed("timeout".into()))
    });
    let result = send(
        "/example",
        Some(("POST", r#""{{secret:oauth_refresh}}""#)),
        Connection::Browser,
        Intent::Write,
    );
    assert!(matches!(result, Err(SendError::Transport(_))));
    assert_eq!(h.requests().len(), 1);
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

// A missing side can be encoded as an all-zero object ID.
pub(crate) fn has_blob_identity(id: &str) -> bool {
    is_full_sha(id) && id.bytes().any(|b| b != b'0')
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
    newest_first: impl Iterator<Item = (&'a str, &'a [String])> + Clone,
    left: &'a str,
    right: &'a str,
) -> Vec<String> {
    let mut seen: HashSet<_> = newest_first.clone().map(|(id, _)| id).collect();
    seen.extend([left, right, ""]);
    newest_first
        .flat_map(|(_, parents)| parents.iter().rev())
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    access_level: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    avatar_url: Option<String>,
}

impl Member {
    pub(crate) fn picker_row(&self) -> serde_json::Value {
        // The host only permits inline images. Never forward remote avatar URLs.
        let avatar = self
            .avatar_url
            .as_deref()
            .filter(|url| url.starts_with("data:image/"));
        serde_json::json!({
            "id": self.user_id, "name": self.name, "username": self.username,
            "email": self.email, "accessLevel": self.access_level, "avatar": avatar,
        })
    }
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
        "Open a Git repository with a Codeup remote",
        "请打开有 Codeup 远端的 Git 仓库",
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
    if description.chars().count() > MAX_DESCRIPTION_CHARS || description.contains('\0') {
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
    pub totals: [Option<usize>; 4],
}

#[derive(Clone)]
pub struct Api {
    pub checkout: Option<crate::workspace::Checkout>,
    pub(crate) remote: String,
    pub org: String,
    pub repo: u64,
    pub uid: String,
    connection: Connection,
}
fn organization_root(org: &str) -> String {
    format!("/codeup/organizations/{}", enc(org))
}

pub(crate) enum Project {
    #[cfg(feature = "preview")]
    Sample,
    Connected {
        checkout: Option<crate::workspace::Checkout>,
        repo: String,
    },
}

impl Api {
    #[cfg(any(test, feature = "preview"))]
    pub(crate) fn sample() -> ResultOf<Self> {
        let connection = Connection::Sample;
        let user = connection.identity()?;
        Ok(Self {
            org: user.last.ok_or("Missing sample organization")?,
            repo: 7,
            remote: "sample/cart".into(),
            checkout: None,
            uid: user.id,
            connection,
        })
    }

    pub(crate) fn demo(&self) -> bool {
        #[cfg(any(test, feature = "preview"))]
        if self.connection == Connection::Sample {
            return true;
        }
        false
    }

    pub(crate) fn task(&self, title: &str) -> Option<host::Task> {
        (!self.demo()).then(|| host::begin_task(title, false))
    }

    #[cfg(test)]
    pub fn for_project(ctx: &openidea_plugin::Invocation<'_>) -> ResultOf<Option<Self>> {
        immediate(Self::resolve(&Read::Inline, Self::project(ctx)?))
    }

    #[cfg(test)]
    pub(crate) fn project(ctx: &openidea_plugin::Invocation<'_>) -> ResultOf<Option<Project>> {
        crate::workspace::Workspace::discover(ctx)?.project(ctx)
    }

    pub(crate) async fn resolve(io: &Read, project: Option<Project>) -> ResultOf<Option<Self>> {
        Self::reconnect(io, project, None).await.map_err(Into::into)
    }

    pub(crate) async fn reconnect(
        io: &Read,
        project: Option<Project>,
        previous: Option<&Api>,
    ) -> Result<Option<Self>, ConnectError> {
        match project {
            None => Ok(None),
            #[cfg(feature = "preview")]
            Some(Project::Sample) => Ok(Some(Self::sample()?)),
            Some(Project::Connected { repo, checkout }) => {
                let previous =
                    previous.filter(|api| api.remote == repo && api.checkout == checkout);
                let mut api = Self::read_connection(io, &repo, previous).await?;
                api.checkout = checkout;
                Ok(Some(api))
            }
        }
    }

    pub(crate) fn checkout_id(&self) -> Option<&str> {
        self.checkout.as_ref().map(|r| r.id.as_str())
    }

    pub fn same_scope(&self, other: &Self) -> bool {
        self.repo == other.repo
            && self.org == other.org
            && self.uid == other.uid
            && self.checkout == other.checkout
    }

    #[cfg(test)]
    pub fn connect(repository: &str) -> ResultOf<Self> {
        immediate(async { Ok(Self::read_connection(&Read::Inline, repository, None).await?) })
    }

    async fn read_connection(
        io: &Read,
        repository: &str,
        previous: Option<&Api>,
    ) -> Result<Self, ConnectError> {
        let title = tr("Connect to Codeup", "连接云效");
        // Keychain access is synchronous. Only a call-scoped task extends the
        // current invocation's budget. Detached progress spans the network waits.
        let access = host::begin_task(title, false);
        let connection = Connection::current()?;
        let _task = match io {
            Read::Inline => Some(access),
            Read::Deferred { .. } => {
                drop(access);
                io.task(title)?
            }
        };
        let previous = previous.filter(|api| api.connection == connection);
        let (uid, org) = connection.read_account(io, repository).await?;
        let path = format!(
            "{}/repositories/{}",
            organization_root(&org),
            enc(repository)
        );
        let same_account = previous.is_some_and(|api| api.uid == uid && api.org == org);
        let repo = connection
            .connect_get(io, &path, |response| {
                decode::<Repo>(response, false)?.ok_or_else(not_found)
            })
            .await
            .map_err(|error| {
                if same_account {
                    error
                } else {
                    ConnectError::Failed(error.into())
                }
            })?
            .id;
        if repo == 0 {
            return Err(repository_required().into());
        }
        Ok(Self {
            org,
            repo,
            remote: repository.to_owned(),
            checkout: None,
            uid,
            connection,
        })
    }

    // A WebView may hold a background refresh ticket while hidden. Recheck
    // the account before sending the saved query, even for the same PAT slot.
    pub(crate) async fn verify_list_account(&self, io: &Read) -> ResultOf<()> {
        if self.demo() {
            return Ok(());
        }
        let current = Connection::current()?;
        if current == self.connection {
            let (uid, org) = current.read_account(io, &self.remote).await?;
            if uid == self.uid && org == self.org {
                return Ok(());
            }
        }
        Err(tr(
            "Codeup account or organization changed. Refresh the list.",
            "云效账号或组织已变更，请刷新列表。",
        )
        .into())
    }

    fn send_write(&self, path: &str, method: &str, body: &str) -> Result<HttpResponse, SendError> {
        if self.demo() {
            return Err(SendError::BeforeSend("Sample is read-only".into()));
        }
        // Tabs outlive credential edits. The host injects the current secret, not the one used on open.
        let unchecked = |reason: String| {
            SendError::BeforeSend(format!(
                "{} {reason}",
                tr(
                    "Could not verify the Codeup account. No change was sent.",
                    "无法核对云效账号，本次未发送变更。"
                )
            ))
        };
        let active = Connection::current().map_err(unchecked)?;
        if active != self.connection || active.identity().map_err(unchecked)?.id != self.uid {
            return Err(SendError::BeforeSend(tr(
                "Codeup account changed. Refresh the list and reopen the request or creation form.",
                "云效账号已更换，请刷新列表并重新打开详情或新建页面。",
            ).into()));
        }
        // A timeout can still mean the server applied the write.
        self.invalidate_reviews();
        send(path, Some((method, body)), active, Intent::Write)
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
        let (order, sort) = query.options.order.params();
        let mut path = format!(
            "changeRequests?page={page}&perPage={size}&orderBy={order}&sort={sort}&projectIds={id}"
        );
        if let Some(start) = &query.options.from {
            path += &format!("&createdAfter={}", enc(start));
        }
        if let Some(end) = &query.options.through {
            path += &format!("&createdBefore={}", enc(end));
        }
        // ListChangeRequests matches any of the comma-separated label IDs.
        for (key, fixed, choices) in [
            ("authorIds", Some(Filter::Mine), &query.authors),
            ("reviewerIds", Some(Filter::Pending), &query.reviewers),
            ("labelIds", None, &query.labels),
        ] {
            if fixed == Some(query.scope) {
                path += &format!("&{key}={}", enc(&self.uid));
            } else if !choices.is_empty() {
                let ids = choices
                    .iter()
                    .map(|choice| enc(&choice.id))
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

    async fn read_list_response(
        &self,
        io: &Read,
        path: &str,
    ) -> Result<(Vec<Mr>, Option<usize>), ConnectError> {
        if self.demo() {
            return Ok((self.get(path)?, None));
        }
        self.connection
            .connect_get(io, &format!("{}/{path}", self.root()), Self::decode_list)
            .await
    }

    pub(crate) fn decode_list(response: HttpResponse) -> ResultOf<(Vec<Mr>, Option<usize>)> {
        let total = response_total(&response);
        let rows = decode(response, false)?.ok_or_else(not_found)?;
        Ok((rows, total))
    }

    #[cfg(test)]
    pub fn state_total(&self, query: &ListQuery, state: ListState) -> ResultOf<Option<usize>> {
        immediate(self.read_state_total(&Read::Inline, query, state))
    }
    pub(crate) async fn read_state_total(
        &self,
        io: &Read,
        query: &ListQuery,
        state: ListState,
    ) -> ResultOf<Option<usize>> {
        let size = if self.demo() { PAGE } else { 1 };
        let path = self.list_path(query, state, 1, size);
        let (rows, total) = self.read_list_response(io, &path).await?;
        Ok(Self::list_total(&rows, total, size))
    }

    pub(crate) fn list_total(rows: &[Mr], total: Option<usize>, size: usize) -> Option<usize> {
        total.or_else(|| (rows.len() < size).then_some(rows.len()))
    }

    fn list_scope(query: &ListQuery) -> (ListState, usize) {
        // Keep a single host invocation small when Codeup needs per-MR lookups.
        let size = if query.kinds.is_empty() { PAGE } else { 5 };
        let state = if query.scope == Filter::Pending || !query.kinds.is_empty() {
            ListState::Opened
        } else {
            query.state
        };
        (state, size)
    }

    #[cfg(test)]
    pub fn list(&self, query: &ListQuery, page: usize) -> ResultOf<RequestPage> {
        immediate(async { Ok(self.read_list(&Read::Inline, query, page).await?) })
    }
    pub(crate) async fn read_list(
        &self,
        io: &Read,
        query: &ListQuery,
        page: usize,
    ) -> Result<RequestPage, ConnectError> {
        let (state, size) = Self::list_scope(query);
        if page == 0 || page.checked_mul(size).is_none() {
            return Err("Invalid merge request page".to_owned().into());
        }
        let path = self.list_path(query, state, page, size);
        self.read_list_page(io, query, page, self.read_list_response(io, &path).await?)
            .await
    }

    async fn read_list_page(
        &self,
        io: &Read,
        query: &ListQuery,
        page: usize,
        (mut list, total): (Vec<Mr>, Option<usize>),
    ) -> Result<RequestPage, ConnectError> {
        let (state, size) = Self::list_scope(query);
        let mut totals = [None; 4];
        totals[state as usize] = total;
        let more = total.map_or(list.len() == size, |n| page * size < n);
        let scanned = list.len();
        let last = list.last().map(Mr::identity);
        if list.is_empty() && more {
            return Err(tr(
                "Codeup returned an empty page. Refresh the list.",
                "云效返回了空页，请刷新列表。",
            )
            .to_owned()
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
                // Filtering can only move an item earlier in the same sort order.
                // Cover the first two batches and the furthest possible batch,
                // without scanning the entire history or fetching each MR.
                let end = page * size;
                let batch = end.min(100);
                let mut last = end.div_ceil(batch);
                let mut number = 1;
                loop {
                    let path = self.list_path(query, scope, number, batch);
                    let (matches, count) = self.read_list_response(io, &path).await?;
                    if let Some(total) = count {
                        totals[scope as usize] = Some(total);
                        last = last.min(total.div_ceil(batch));
                    }
                    for m in list.iter_mut().filter(|m| m.state().is_none()) {
                        if matches.iter().any(|n| n.identity() == m.identity()) {
                            m.status = Some(scope.key().to_ascii_uppercase());
                        }
                    }
                    if matches.len() < batch
                        || number >= last
                        || list.iter().all(|m| m.state().is_some())
                    {
                        break;
                    }
                    number = if number == 1 { 2 } else { last };
                }
            }
        }
        let mut rows = Vec::new();
        for mut mr in list {
            if !query.matches_basic(&mr, &self.uid) {
                continue;
            }
            if !query.kinds.is_empty() && mr.state() == Some("OPENED") {
                let mut detail = self.read_detail(io, &mr).await?;
                // The detail endpoint can omit labels supplied by the list.
                detail.labels = detail.labels.or(mr.labels);
                mr = detail;
                if matches!(mr.state(), None | Some("OPENED")) {
                    return Err(tr(
                        "Codeup did not return a review type.",
                        "云效没有返回该合并请求的评审类型。",
                    )
                    .to_owned()
                    .into());
                }
            }
            if !query.matches_kind(&mr) {
                continue;
            }
            if !query.labels.is_empty() && mr.labels.is_none() {
                mr.labels = Some(
                    self.read_get(io, &format!("{}/labels", Self::mr(&mr)))
                        .await?,
                );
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
            totals,
        })
    }
    pub(crate) fn selected_branch(
        &self,
        remotes: &[(String, String)],
        selected: &str,
        remote: bool,
    ) -> ResultOf<Branch> {
        let mismatch = || {
            tr(
                "The selected branch does not belong to this Codeup repository.",
                "所选分支与当前云效代码库不匹配。",
            )
            .to_owned()
        };
        let path = self.repository_path()?;
        let name = if remote {
            // Remote names can contain slashes. Resolve the longest configured
            // prefix before checking its URL, including non-Codeup remotes.
            let (url, name) = remotes
                .iter()
                .filter_map(|(prefix, url)| {
                    let name = selected.strip_prefix(prefix)?.strip_prefix('/')?;
                    Some((url, name))
                })
                .min_by_key(|(_, name)| name.len())
                .ok_or_else(mismatch)?;
            if remote_path(url) != Some(path.as_str()) {
                return Err(mismatch());
            }
            name
        } else {
            if !remotes
                .iter()
                .any(|(_, url)| remote_path(url) == Some(path.as_str()))
            {
                return Err(mismatch());
            }
            selected
        };
        if name.is_empty()
            || name == "HEAD"
            || name.split('/').any(|s| matches!(s, "" | "." | ".."))
        {
            return Err(mismatch());
        }
        self.remote_branch(name)
    }

    pub(crate) fn remote_branch(&self, name: &str) -> ResultOf<Branch> {
        let url = format!(
            "{}/repositories/{}/branches/{}",
            self.root(),
            self.repo,
            enc(name)
        );
        lookup::<Branch>(&url, None, self.connection)?
            .filter(|branch| branch.name == name)
            .ok_or_else(|| {
                tr(
                    "Branch not found in Codeup. Push the branch or select another one.",
                    "云效中找不到该分支，请先推送或选择其他分支。",
                )
                .into()
            })
    }

    #[cfg(test)]
    pub fn branches(&self, page: usize, search: &str) -> ResultOf<Vec<Branch>> {
        immediate(self.read_branches(&Read::Inline, page, search))
    }
    pub(crate) async fn read_branches(
        &self,
        io: &Read,
        page: usize,
        search: &str,
    ) -> ResultOf<Vec<Branch>> {
        let repo = self.repo;
        self.read_get(io,&format!(
            "repositories/{repo}/branches?page={page}&perPage={PAGE}&sort=updated_desc&search={}",
            enc(search)
        )).await
    }

    pub fn compare_branches(&self, source: &str, target: &str) -> ResultOf<BranchComparison> {
        immediate(self.read_compare_branches(&Read::Inline, source, target))
    }
    pub(crate) async fn read_compare_branches(
        &self,
        io: &Read,
        source: &str,
        target: &str,
    ) -> ResultOf<BranchComparison> {
        let repo = self.repo;
        #[derive(Deserialize)]
        struct Response {
            commits: Vec<CommitSummary>,
            diffs: Vec<ComparedFile>,
        }

        let mut comparison: Response = self.read_get(io,&format!(
            "repositories/{repo}/compares?from={}&to={}&sourceType=branch&targetType=branch&straight=false",
            enc(target),
            enc(source)
        )).await?;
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
        immediate(self.read_repository_path(&Read::Inline))
    }
    pub(super) async fn read_repository_path(&self, io: &Read) -> ResultOf<String> {
        let repo = self.repo;
        let details: Repo = self.read_get(io, &format!("repositories/{repo}")).await?;
        let path = details
            .web_url
            .as_deref()
            .filter(|_| details.id == repo)
            .and_then(codeup_web_repo)
            .ok_or_else(not_found)?;
        Ok(path.to_owned())
    }

    pub(crate) async fn read_repository_members(&self, io: &Read) -> ResultOf<Vec<Member>> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Entry {
            member_type: String,
            state: Option<String>,
            user_id: Option<String>,
            name: String,
            username: Option<String>,
            access_level: Option<i32>,
            avatar_url: Option<String>,
        }
        let repo = self.repo;
        let entries: Vec<Entry> = self
            .read_get(io, &format!("repositories/{repo}/members"))
            .await?;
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
                    access_level: entry.access_level,
                    avatar_url: entry.avatar_url,
                    email: None,
                })
            })
            .collect())
    }

    pub(crate) async fn read_members(
        &self,
        io: &Read,
        page: usize,
        search: &str,
    ) -> ResultOf<Vec<Member>> {
        let path = format!("/platform/organizations/{}/members:search", enc(&self.org));
        let body = serde_json::json!({
            "query": search, "statuses": ["ENABLED"], "page": page, "perPage": PAGE
        });
        self.read(io, &path, Some(&body.to_string())).await
    }

    pub(crate) async fn read_recent_reviewers(&self, io: &Read) -> ResultOf<Vec<Member>> {
        let repo = self.repo;
        let recent: Vec<Mr> = self.read_get(io,&format!(
            "changeRequests?page=1&perPage={PAGE}&projectIds={repo}&authorIds={}&orderBy=created_at&sort=desc",
            enc(&self.uid)
        )).await?;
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
                    access_level: None,
                    avatar_url: None,
                    email: None,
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

    pub(crate) async fn read_repository_labels(
        &self,
        io: &Read,
        page: usize,
        search: &str,
    ) -> ResultOf<Vec<RepositoryLabel>> {
        let repo = self.repo;
        self.read_get(
            io,
            &format!(
                "repositories/{repo}/labels?page={page}&per_page={PAGE}&search={}",
                enc(search)
            ),
        )
        .await
    }

    pub fn save_label(
        &self,
        id: Option<&str>,
        name: &str,
        description: &str,
        color: &str,
    ) -> ResultOf<RepositoryLabel> {
        let repo = self.repo;
        if name.trim().is_empty() || !LABEL_COLORS.contains(&color) {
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
        let response = self
            .send_write(&path, method, &body)
            .map_err(|e| e.write_error(uncertain))?;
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
        immediate(self.read_work_item(&Read::Inline, id))
    }
    pub(crate) async fn read_work_item(&self, io: &Read, id: &str) -> ResultOf<WorkItem> {
        if !valid_id(id) {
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
        match self.connection.lookup::<WorkItem>(io, &path, None).await? {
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
        let response: AttachResult =
            decode(self.send_write(&path, "POST", &body)?, true)?.ok_or_else(not_found)?;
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

        let mr = self.send_create(&path, &body)?;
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
        let response = self.send_write(path, "POST", body).map_err(|e| match e {
            SendError::BeforeSend(reason) => CreateError::Rejected(reason),
            SendError::Transport(_) => CreateError::Unconfirmed,
        })?;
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
        immediate(self.read_detail(&Read::Inline, m))
    }
    pub(crate) async fn read_detail(&self, io: &Read, m: &Mr) -> ResultOf<Mr> {
        self.forget_review(m);
        self.fetch_detail(io, m).await
    }
    pub(crate) async fn fetch_detail(&self, io: &Read, m: &Mr) -> ResultOf<Mr> {
        let d: Mr = self.read_get(io, &Self::mr(m)).await?;
        if d.target_project_id != m.target_project_id || d.local_id != m.local_id {
            return Err("Mismatched merge request".into());
        }
        Ok(d)
    }
    pub fn patches(&self, m: &Mr) -> ResultOf<Vec<Patch>> {
        immediate(self.read_patches(&Read::Inline, m))
    }
    pub(crate) async fn read_patches(&self, io: &Read, m: &Mr) -> ResultOf<Vec<Patch>> {
        self.read_get(io, &format!("{}/diffs/patches", Self::mr(m)))
            .await
    }
    #[cfg(test)]
    pub fn tree(&self, m: &Mr, p: &Pair) -> ResultOf<Vec<Change>> {
        immediate(self.read_tree(&Read::Inline, m, p))
    }
    pub(crate) async fn read_tree(&self, io: &Read, m: &Mr, p: &Pair) -> ResultOf<Vec<Change>> {
        if p.range().review_bases.is_none() {
            let range = p.range();
            return self
                .read_exact_changes_in(
                    io,
                    Self::comparison_repo(m, range),
                    range.left.sha,
                    range.right.sha,
                )
                .await;
        }
        let tree: ChangeTree = self
            .read_get(
                io,
                &format!(
                    "{}/diffs/changeTree?fromPatchSetId={}&toPatchSetId={}",
                    Self::mr(m),
                    enc(&p.left.patch_set_biz_id),
                    enc(&p.right.patch_set_biz_id)
                ),
            )
            .await?;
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
        self.get(&Self::compare_path(repo, left, right, straight))
    }
    fn compare_path(repo: u64, left: &str, right: &str, straight: bool) -> String {
        format!(
            "repositories/{repo}/compares?from={}&to={}&straight={straight}",
            enc(left),
            enc(right)
        )
    }
    #[cfg(test)]
    pub fn commits(&self, m: &Mr, latest: &Pair) -> ResultOf<Vec<Commit>> {
        immediate(self.read_commits(&Read::Inline, m, latest))
    }
    pub(crate) async fn read_commits(
        &self,
        io: &Read,
        m: &Mr,
        latest: &Pair,
    ) -> ResultOf<Vec<Commit>> {
        #[derive(Deserialize)]
        struct History {
            commits: Vec<Commit>,
        }
        let range = latest.range();
        let history: History = self
            .read_get(
                io,
                &Self::compare_path(
                    Self::comparison_repo(m, range),
                    range.left.sha,
                    range.right.sha,
                    false,
                ),
            )
            .await?;
        if history.commits.iter().any(|c| c.id.is_empty()) {
            return Err("Missing commit ID".into());
        }
        // The history and review-base lookup use the same comparison. Blob IDs
        // are still checked before accepting a candidate's file content.
        if let Some(bases) = range.review_bases {
            bases.get_or_init(|| {
                boundary_parents(
                    history
                        .commits
                        .iter()
                        .rev()
                        .map(|c| (c.id.as_str(), c.parent_ids.as_slice())),
                    range.left.sha,
                    range.right.sha,
                )
            });
        }
        Ok(history.commits)
    }
    #[cfg(test)]
    pub fn exact_changes(&self, m: &Mr, range: Range<'_>) -> ResultOf<Vec<Change>> {
        immediate(self.read_exact_changes(&Read::Inline, m, range))
    }
    pub(crate) async fn read_exact_changes(
        &self,
        io: &Read,
        m: &Mr,
        range: Range<'_>,
    ) -> ResultOf<Vec<Change>> {
        self.read_exact_changes_in(
            io,
            Self::comparison_repo(m, range),
            range.left.sha,
            range.right.sha,
        )
        .await
    }
    pub(crate) async fn read_exact_changes_in(
        &self,
        io: &Read,
        repo: u64,
        left: &str,
        right: &str,
    ) -> ResultOf<Vec<Change>> {
        #[derive(Deserialize)]
        struct Changes {
            diffs: Vec<Change>,
        }
        let data: Changes = self
            .read_get(io, &Self::compare_path(repo, left, right, true))
            .await?;
        for c in &data.diffs {
            c.validate()?;
        }
        Ok(data.diffs)
    }
    pub(crate) fn attached_labels(&self, mr: &Mr) -> ResultOf<Vec<RepositoryLabel>> {
        immediate(self.read_attached_labels(&Read::Inline, mr))
    }
    pub(crate) async fn read_attached_labels(
        &self,
        io: &Read,
        mr: &Mr,
    ) -> ResultOf<Vec<RepositoryLabel>> {
        self.read_get(io, &format!("{}/labels", Self::mr(mr))).await
    }

    fn source_branch_path(&self, m: &Mr) -> ResultOf<String> {
        let name = &m.source_branch;
        if m.source_project_id != self.repo
            || m.target_project_id != self.repo
            || name == &m.target_branch
            || name == "HEAD"
            || name.contains(['\\', '\0'])
            || name.split('/').any(|part| matches!(part, "" | "." | ".."))
        {
            return Err(crate::actions::stale());
        }
        Ok(format!(
            "{}/repositories/{}/branches/{}",
            self.root(),
            self.repo,
            enc(name)
        ))
    }

    pub(crate) fn source_exists(&self, m: &Mr) -> ResultOf<bool> {
        let path = self.source_branch_path(m)?;
        match lookup::<Branch>(&path, None, self.connection)? {
            Some(source) if source.name != m.source_branch => Err(crate::actions::stale()),
            source => Ok(source.is_some()),
        }
    }

    pub(crate) fn check_source_for_deletion(&self, m: &Mr, pair: &Pair) -> ResultOf<()> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Source {
            name: String,
            default_branch: bool,
            protected: bool,
            commit: CommitSummary,
        }
        let path = self.source_branch_path(m)?;
        let source = lookup::<Source>(&path, None, self.connection)?
            .ok_or_else(|| tr("Remote source branch not found", "远程源分支不存在").to_owned())?;
        if source.default_branch || source.protected {
            return Err(tr(
                "Cannot delete a protected or default branch",
                "不能删除保护分支或默认分支",
            )
            .into());
        }
        if source.name != m.source_branch
            || !is_full_sha(&source.commit.id)
            || source.commit.id != pair.right.commit_id
        {
            return Err(tr(
                "Source branch changed. Deletion cancelled.",
                "源分支已变更，已取消删除。",
            )
            .into());
        }
        Ok(())
    }

    pub(crate) fn change_request(&self, m: &Mr, change: &crate::actions::Change) -> ResultOf<()> {
        use crate::actions::Change::*;
        use serde_json::json;
        let base = format!("{}/{}", self.root(), Self::mr(m));
        let (method, url, body) = match change {
            #[cfg(not(feature = "preview"))]
            PublishDrafts { drafts } => (
                "POST",
                format!("{base}/review"),
                json!({"submitDraftCommentIds": self.draft_ids(m,drafts)?}),
            ),
            Review {
                opinion,
                comment,
                drafts,
            } => {
                let mut body = json!({"reviewOpinion": opinion});
                if !drafts.is_empty() {
                    body["submitDraftCommentIds"] = json!(self.draft_ids(m, drafts)?);
                }
                if !comment.trim().is_empty() {
                    body["reviewComment"] = json!(comment.trim())
                }
                ("POST", format!("{base}/review"), body)
            }
            DeleteSource => (
                "DELETE",
                self.source_branch_path(m)?,
                serde_json::Value::Null,
            ),
            Merge {
                strategy,
                message,
                remove_source_branch,
            } => {
                let mut body =
                    json!({"mergeType":strategy,"removeSourceBranch":remove_source_branch});
                if !message.trim().is_empty() {
                    body["mergeMessage"] = json!(message.trim())
                }
                ("POST", format!("{base}/merge"), body)
            }
            Close => ("POST", format!("{base}/close"), json!({})),
            Reopen => ("POST", format!("{base}/reopen"), json!({})),
            #[cfg(not(feature = "preview"))]
            Metadata { title, description } => (
                "PUT",
                base,
                json!({"title":title.trim(),"description":description}),
            ),
            Title { title } => ("PUT", base, json!({"title":title.trim()})),
            Description { description } => ("PUT", base, json!({"description":description})),
            Subscribers { ids } => (
                "POST",
                format!("{base}/person/SUBSCRIBER"),
                json!({"userIds":ids}),
            ),
            Reviewers { ids } => (
                "POST",
                format!("{base}/person/REVIEWER"),
                json!({"userIds":ids}),
            ),
            Labels { ids } => return self.attach_labels(m, ids, true),
            UnlinkWorkItem { id, relation } => (
                "DELETE",
                format!("{}/{}", self.relations_path(id), enc(relation)),
                serde_json::Value::Null,
            ),
            WorkItem { id } => (
                "POST",
                self.relations_path(id),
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
        let response = self
            .send_write(&url, method, &body.to_string())
            .map_err(|e| e.write_error(uncertain))?;
        // Codeup can return HTTP 500 for an empty subscriber list. Verify the
        // actual collection once, without replaying this replacement write.
        if matches!(change, Subscribers { ids } if ids.is_empty())
            && matches!(response.status, 200..=299 | 500..=599)
        {
            let status = response.status;
            let subscribers = self
                .detail(m)
                .map_err(|e| format!("{} (HTTP {status}) {e}", uncertain()))?
                .subscribers
                .ok_or_else(|| format!("{} (HTTP {status})", uncertain()))?;
            if !subscribers.is_empty() {
                return Err(format!(
                    "{} (HTTP {status})",
                    tr(
                        "Codeup still lists subscribers on this MR. Do not retry automatically.",
                        "重新查询后，该合并请求仍有订阅人。请勿自动重试。"
                    )
                ));
            }
            if status >= 500 {
                return Err(format!(
                    "{} (HTTP {status})",
                    tr(
                        "Codeup returned an error but the subscriber list is now empty. Do not retry.",
                        "云效返回错误，但回读确认订阅人已清空，请勿重试。"
                    )
                ));
            }
        }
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
                    DeleteSource => result["branchName"] == m.source_branch,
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

    #[cfg(test)]
    pub fn ci(&self, m: &Mr, p: &Pair) -> ResultOf<Ci> {
        let _task = self.task(tr("Load automated checks", "加载自动化检查"));
        self.get(&Self::ci_path(m, p))
    }

    fn ci_path(m: &Mr, p: &Pair) -> String {
        format!(
            "{}/ciCheckList?patchSetBizId={}",
            Self::mr(m),
            enc(&p.right.patch_set_biz_id)
        )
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
            graph
                .commits
                .iter()
                .rev()
                .map(|c| (c.id.as_str(), c.parent_ids.as_slice())),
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
        if let Some(text) = self.cached_blob(repo, id) {
            return Ok(text);
        }
        let url = format!(
            "{}/repositories/{repo}/files/{}?ref=",
            self.root(),
            enc(path)
        );
        let read = |sha: &str| -> ResultOf<Option<Blob>> {
            lookup(&format!("{url}{}", enc(sha)), None, self.connection)
        };
        let verified = |blob| {
            let text = Self::decode(blob)?;
            self.remember_blob(repo, id, &text);
            Ok(text)
        };
        let initial = read(reference)?;
        let missing = initial.is_none();
        if let Some(b) = initial
            && b.blob_id == id
        {
            return verified(b);
        }
        for sha in bases()? {
            if let Some(b) = read(&sha)?
                && b.blob_id == id
            {
                return verified(b);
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
