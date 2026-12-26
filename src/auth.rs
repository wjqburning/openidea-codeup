//! Yunxiao public-client OAuth. Only public session metadata goes into plugin storage.
use crate::{ResultOf, tr};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use openidea_plugin::{HttpRequest, HttpResponse, host};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use std::time::{SystemTime, UNIX_EPOCH};

const ISSUER: &str = "https://openapi-rdc.aliyuncs.com";
const SCOPE: &str = "base:read codeup:read_write";
const TOKEN_URL: &str = "https://openapi-rdc.aliyuncs.com/v1/oauth2/token";
// macOS keys secrets by plugin ID, while storage is scoped to each IDE profile.
// Keep the Local build's entire OAuth grant separate, including pre-upgrade metadata.
pub(crate) const ACCESS: &str = if cfg!(feature = "local") {
    "local_oauth_access"
} else {
    "oauth_access"
};
const REFRESH: &str = if cfg!(feature = "local") {
    "local_oauth_refresh"
} else {
    "oauth_refresh"
};
const SESSION: &str = if cfg!(feature = "local") {
    "local_oauth_session"
} else {
    "oauth_session"
};

pub(crate) fn placeholder(name: &str) -> String {
    format!("{{{{secret:{name}}}}}")
}

#[derive(Deserialize)]
struct Metadata {
    issuer: String,
    authorization_endpoint: String,
    registration_endpoint: String,
    token_endpoint: String,
}
#[derive(Deserialize)]
struct Registration {
    client_id: String,
}
#[derive(Deserialize)]
struct Tokens {
    access_token: String,
    token_type: String,
    refresh_token: Option<String>,
    expires_in: Option<u64>,
}

#[derive(Serialize, Deserialize, PartialEq)]
pub(crate) struct Session {
    client_id: String,
    refresh_at: Option<u64>,
}

fn exchange(mut request: HttpRequest, step: &str) -> ResultOf<HttpResponse> {
    request.timeout_ms = Some(10000);
    host::fetch(&request).map_err(|_| format!("{step} · {}", tr("Network error", "网络请求失败")))
}

fn decode<T: DeserializeOwned>(res: HttpResponse, step: &str) -> ResultOf<T> {
    if !matches!(res.status, 200 | 201) {
        return Err(format!("{step} (HTTP {})", res.status));
    }
    serde_json::from_slice(&res.body)
        .map_err(|_| format!("{step} · {}", tr("Invalid response", "响应格式异常")))
}

fn fetch<T: DeserializeOwned>(request: HttpRequest, step: &str) -> ResultOf<T> {
    decode(exchange(request, step)?, step)
}

fn now() -> ResultOf<u64> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|t| t.as_secs())
        .map_err(|_| tr("Check the system clock", "请检查系统时间").into())
}

fn sign_in_again() -> String {
    tr("Sign in to Yunxiao again", "请重新登录云效").into()
}

fn storage_error(_: openidea_plugin::Error) -> String {
    tr(
        "Cannot update Yunxiao sign-in. Check storage and sign in again.",
        "无法更新云效登录信息，请检查存储后重新登录。",
    )
    .into()
}

fn clear_refresh() -> ResultOf<()> {
    host::storage::delete(SESSION).map_err(storage_error)?;
    host::secret_delete(REFRESH).map_err(storage_error)
}

impl Tokens {
    fn validate(&self) -> ResultOf<()> {
        let valid = |token: &str| {
            !token.is_empty()
                && token.bytes().all(|b| b.is_ascii_graphic())
                && !token.contains("{{secret:")
        };
        if !self.token_type.eq_ignore_ascii_case("bearer")
            || !valid(&self.access_token)
            || self.expires_in == Some(0)
            || self
                .refresh_token
                .as_deref()
                .is_some_and(|token| !valid(token))
        {
            return Err(tr("Invalid OAuth token response", "云效令牌响应无效").into());
        }
        Ok(())
    }

    fn save(self, client_id: String) -> ResultOf<()> {
        let refresh_at = self
            .expires_in
            .map(|ttl| {
                now()?
                    .checked_add(ttl - (ttl / 2).min(60))
                    .ok_or_else(sign_in_again)
            })
            .transpose()?;
        let session = serde_json::to_string(&Session {
            client_id,
            refresh_at,
        })
        .map_err(|e| e.to_string())?;
        // A rotated refresh token invalidates its predecessor. Persist it first.
        if let Some(token) = self.refresh_token {
            host::secret_set(REFRESH, &token).map_err(storage_error)?;
        }
        host::secret_set(ACCESS, &self.access_token).map_err(storage_error)?;
        host::storage::set(SESSION, &session).map_err(storage_error)
    }
}

impl Session {
    fn refresh(self) -> ResultOf<()> {
        let mut form = form_urlencoded::Serializer::new(String::new())
            .append_pair("grant_type", "refresh_token")
            .append_pair("client_id", &self.client_id)
            .finish();
        // OpenIDEA expands and form-encodes this value on egress (#9676).
        form.push_str("&refresh_token=");
        let placeholder = placeholder(REFRESH);
        form.push_str(&placeholder);
        let step = tr("Yunxiao session refresh failed", "云效自动续期失败");
        let response = exchange(token_request(&form), step)?;
        if matches!(response.status, 400 | 401)
            && let Ok(error) = serde_json::from_slice::<serde_json::Value>(&response.body)
            && matches!(
                error["error"].as_str(),
                Some("invalid_grant" | "invalid_client")
            )
        {
            clear_refresh()?;
            return Err(sign_in_again());
        }
        let mut tokens: Tokens = decode(response, step)?;
        // The host redacts an echoed, unchanged secret in the response.
        if tokens.refresh_token.as_deref() == Some(placeholder.as_str()) {
            tokens.refresh_token = None;
        }
        tokens.validate()?;
        tokens.save(self.client_id)
    }
}

fn token_request(form: &str) -> HttpRequest {
    HttpRequest::post(TOKEN_URL, form.as_bytes())
        .header("Content-Type", "application/x-www-form-urlencoded")
}

// Read the current credentials before each request. Only an explicit 401
// may retry, and never after a proactive renewal on this same request.
fn renewable_session() -> ResultOf<Option<Session>> {
    if !host::secret_is_set(ACCESS) {
        return Err(sign_in_again());
    }
    let Some(metadata) = host::storage::get(SESSION).map_err(storage_error)? else {
        return Ok(None);
    };
    if !host::secret_is_set(REFRESH) {
        return Ok(None);
    }
    serde_json::from_str(&metadata)
        .map(Some)
        .map_err(|_| sign_in_again())
}

pub(crate) fn prepare() -> ResultOf<Option<Session>> {
    let Some(session) = renewable_session()? else {
        return Ok(None);
    };
    if let Some(deadline) = session.refresh_at
        && now()? >= deadline
    {
        session.refresh()?;
        return Ok(None);
    }
    Ok(Some(session))
}

impl Session {
    pub(crate) fn refresh_pending(self) -> ResultOf<()> {
        // A different invocation may already have rotated the refresh token.
        let current = renewable_session()?.ok_or_else(sign_in_again)?;
        if self.client_id != current.client_id {
            return Err(sign_in_again());
        }
        if self == current {
            current.refresh()?;
        }
        Ok(())
    }
}

pub(crate) fn send(
    mut send: impl FnMut() -> Result<HttpResponse, crate::api::SendError>,
) -> Result<HttpResponse, crate::api::SendError> {
    use crate::api::SendError::BeforeSend;
    let session = prepare().map_err(BeforeSend)?;
    let response = send()?;
    if response.status == 401
        && let Some(session) = session
    {
        session.refresh().map_err(BeforeSend)?;
        return send();
    }
    Ok(response)
}

fn random() -> ResultOf<String> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes)
        .map_err(|_| tr("Secure randomness unavailable", "无法生成安全随机数"))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

fn code(query: &str, expected: &str) -> ResultOf<String> {
    let invalid = tr("Invalid sign-in callback", "登录回调校验失败");
    let mut state = None;
    let mut code = None;
    for (k, v) in form_urlencoded::parse(query.as_bytes()) {
        match k.as_ref() {
            "error" => return Err(tr("Authorization declined or failed", "授权取消或失败").into()),
            "state" if state.is_none() => state = Some(v),
            "code" if code.is_none() => code = Some(v),
            "state" | "code" => return Err(invalid.into()),
            "iss" if v != ISSUER => return Err(invalid.into()),
            _ => {}
        }
    }
    if state.as_deref() != Some(expected) {
        return Err(invalid.into());
    }
    code.filter(|v| !v.is_empty())
        .map(|v| v.into_owned())
        .ok_or_else(|| invalid.into())
}

pub fn login() -> ResultOf<()> {
    authorize(&random()?, &random()?)
}

fn authorize(state: &str, verifier: &str) -> ResultOf<()> {
    let meta: Metadata = fetch(
        HttpRequest::get(&format!("{ISSUER}/.well-known/oauth-authorization-server")),
        tr("OAuth discovery failed", "获取云效授权配置失败"),
    )?;
    if meta.issuer != ISSUER
        || meta.authorization_endpoint != "https://account-devops.aliyun.com/v1/oauth2/authorize"
        || meta.registration_endpoint != format!("{ISSUER}/v1/oauth2/register")
        || meta.token_endpoint != TOKEN_URL
    {
        return Err(tr("Unexpected Yunxiao OAuth endpoint", "云效授权地址校验失败").into());
    }
    let callback = host::begin_loopback("oauth/callback").map_err(|e| e.to_string())?;
    let uri = callback.redirect_uri();
    let body = serde_json::json!({
        "client_name":"OpenIDEA Codeup", "redirect_uris":[uri],
        "token_endpoint_auth_method":"none", "grant_types":["authorization_code","refresh_token"],
        "response_types":["code"], "scope":SCOPE
    })
    .to_string();
    let client: Registration = fetch(
        HttpRequest::post(&meta.registration_endpoint, body.as_bytes())
            .header("Content-Type", "application/json"),
        tr("Client registration failed", "注册云效客户端失败"),
    )?;
    if client.client_id.is_empty() {
        return Err(tr("Invalid OAuth client", "云效客户端无效").into());
    }
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier));
    let query = form_urlencoded::Serializer::new(String::new())
        .extend_pairs([
            ("response_type", "code"),
            ("client_id", &client.client_id),
            ("redirect_uri", &uri),
            ("state", state),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
            ("scope", SCOPE),
        ])
        .finish();
    host::open_url(&format!("{}?{query}", meta.authorization_endpoint))
        .map_err(|_| tr("Cannot open browser", "无法打开浏览器"))?;
    let reply = callback
        .wait(180_000)
        .map_err(|_| tr("Sign-in interrupted", "登录中断"))?
        .ok_or_else(|| tr("Sign-in timed out", "登录超时，请重新登录"))?;
    let code = code(&reply, state)?;
    let form = form_urlencoded::Serializer::new(String::new())
        .extend_pairs([
            ("grant_type", "authorization_code"),
            ("code", &code),
            ("client_id", &client.client_id),
            ("redirect_uri", &uri),
            ("code_verifier", verifier),
        ])
        .finish();
    let tokens: Tokens = fetch(
        token_request(&form),
        tr("Token exchange failed", "换取云效访问令牌失败"),
    )?;
    tokens.validate()?;
    // Never pair a new browser login with a previous account's refresh grant.
    clear_refresh()?;
    tokens.save(client.client_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use openidea_plugin::{HttpResponse, mock::MockHost};
    use serde_json::json;

    fn mock() -> MockHost {
        let h = MockHost::install().with_capabilities(&[
            "storage",
            "secrets",
            "net:openapi-rdc.aliyuncs.com",
        ]);
        h.declare_secret(ACCESS);
        h.declare_secret(REFRESH);
        h.on_fetch(|req| {
            let body = match req.url.strip_prefix(ISSUER).unwrap() {
                "/.well-known/oauth-authorization-server" => json!({
                    "issuer":ISSUER,"authorization_endpoint":"https://account-devops.aliyun.com/v1/oauth2/authorize",
                    "registration_endpoint":format!("{ISSUER}/v1/oauth2/register"),"token_endpoint":format!("{ISSUER}/v1/oauth2/token")
                }),
                "/v1/oauth2/register" => {
                    let client: serde_json::Value=serde_json::from_slice(req.body.as_ref().unwrap()).unwrap();
                    assert_eq!(client["scope"], "base:read codeup:read_write");
                    assert_eq!(client["redirect_uris"][0],"http://127.0.0.1:49153/oauth/callback");
                    assert_eq!(client["token_endpoint_auth_method"], "none");
                    assert_eq!(client["grant_types"], json!(["authorization_code", "refresh_token"]));
                    json!({"client_id":"public-id"})
                }
                "/v1/oauth2/token" => {
                    let params: std::collections::HashMap<_,_>=form_urlencoded::parse(req.body.as_ref().unwrap()).collect();
                    assert_eq!(params["code"],"x+y=");
                    assert_eq!(params["code_verifier"],"dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk");
                    assert_eq!(params["redirect_uri"],"http://127.0.0.1:49153/oauth/callback");
                    json!({"access_token":"test-access","token_type":"Bearer","refresh_token":"test-refresh","expires_in":86400})
                }
                "/oapi/v1/codeup/organizations/org/repositories/sample%2Fcart" => json!({"id":7}),
                "/oapi/v1/platform/user" => {
                    assert!(req.headers.contains(&("Authorization".into(),"Bearer test-access".into())));
                    assert!(!req.headers.iter().any(|(h,_)|h=="x-yunxiao-token"));
                    json!({"id":"me","lastOrganization":"org"})
                },
                _=>panic!("unexpected endpoint")
            };
            Ok(HttpResponse {status:200,headers:vec![],body:body.to_string().into_bytes()})
        });
        h
    }
    #[test]
    #[cfg(feature = "local")]
    fn local_sign_in_and_revocation_leave_the_release_grant_untouched() {
        let h = mock();
        h.set_secret("oauth_access", "release-access");
        h.set_secret("oauth_refresh", "release-refresh");
        let old = r#"{"client_id":"release","refresh_at":0}"#;
        host::storage::set("oauth_session", old).unwrap();
        assert!(connect().is_err());
        assert!(h.requests().is_empty());
        h.queue_loopback_query(Some("code=x%2By%3D&state=test"));
        authorize("test", "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk").unwrap();
        connect().unwrap();
        h.on_fetch(|req| {
            if req.url == TOKEN_URL {
                assert_eq!(
                    req.body.as_deref().unwrap(),
                    b"grant_type=refresh_token&client_id=public-id&refresh_token=test-refresh"
                );
                return Ok(response(400, json!({"error":"invalid_grant"})));
            }
            Ok(response(401, json!({})))
        });
        assert_eq!(connect().unwrap_err(), sign_in_again());
        assert!(!host::secret_is_set("local_oauth_refresh"));
        assert_eq!(
            host::storage::get("oauth_session").unwrap().as_deref(),
            Some(old)
        );
        h.on_fetch(|req| {
            assert_eq!(req.headers[0].1, "release-access");
            assert_eq!(req.headers[1].1, "release-refresh");
            Ok(response(200, json!({})))
        });
        host::fetch(
            &HttpRequest::get(ISSUER)
                .header("X-Test-Access", "{{secret:oauth_access}}")
                .header("X-Test-Refresh", "{{secret:oauth_refresh}}"),
        )
        .unwrap();
    }

    #[test]
    fn browser_login_binds_pkce_and_keeps_personal_token_separate() {
        let h = mock();
        h.set_secret("token", "personal-test");
        h.queue_loopback_query(Some("code=x%2By%3D&state=test"));
        authorize("test", "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk").unwrap();
        let url = &h.opened_urls()[0];
        assert!(url.starts_with("https://account-devops.aliyun.com/v1/oauth2/authorize?"));
        assert!(url.contains("code_challenge=E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"));
        assert!(url.contains("code_challenge_method=S256"));
        assert!(url.contains("scope=base%3Aread+codeup%3Aread_write"));
        assert!(!url.contains("dBjft"));
        assert!(host::secret_is_set("token"));
        assert!(host::secret_is_set(REFRESH));
        let data = host::storage::get(SESSION).unwrap().unwrap();
        assert!(!data.contains("test-access") && !data.contains("test-refresh"));
        let session: Session = serde_json::from_str(&data).unwrap();
        assert_eq!(session.client_id, "public-id");
        assert!(session.refresh_at.unwrap() > now().unwrap());
        crate::api::Api::connect("sample/cart").unwrap();
    }

    fn response(status: u16, value: serde_json::Value) -> HttpResponse {
        HttpResponse {
            status,
            headers: vec![],
            body: value.to_string().into_bytes(),
        }
    }

    fn signed_in(deadline: Option<u64>) -> MockHost {
        let h = mock();
        h.set_secret(ACCESS, "old-access");
        h.set_secret(REFRESH, "old-refresh");
        let data = json!({"client_id":"test+id&1", "refresh_at":deadline});
        host::storage::set(SESSION, &data.to_string()).unwrap();
        h
    }

    fn connect() -> ResultOf<()> {
        crate::api::Api::connect("sample/cart").map(|_| ())
    }

    #[test]
    fn renews_before_expiry_and_rotates_without_repeating_the_exchange() {
        let h = signed_in(Some(1));
        h.set_secret(REFRESH, "old+a/b=c&d");
        h.on_fetch(|req| {
            if req.url == TOKEN_URL {
                assert_eq!(req.method, "POST");
                assert_eq!(req.headers, [("Content-Type".into(), "application/x-www-form-urlencoded".into())]);
                assert_eq!(req.body.as_deref().unwrap(),
                    b"grant_type=refresh_token&client_id=test%2Bid%261&refresh_token=old%2Ba%2Fb%3Dc%26d");
                return Ok(response(200,json!({"token_type":"Bearer","access_token":"new-access","refresh_token":"new-refresh","expires_in":86400})));
            }
            assert!(req.headers.contains(&("Authorization".into(),"Bearer new-access".into())));
            if req.url.ends_with("/repositories/sample%2Fcart") { return Ok(response(200, json!({"id":7}))); }
            Ok(response(200,json!({"id":"me","lastOrganization":"org"})))
        });
        connect().unwrap();
        connect().unwrap();
        assert_eq!(h.requests().len(), 5);
        assert_eq!(
            h.requests().iter().filter(|r| r.url == TOKEN_URL).count(),
            1
        );
        assert!(
            !host::storage::get(SESSION)
                .unwrap()
                .unwrap()
                .contains("new-refresh")
        );
        // Check the mock store via a mock header, without adding a production secret reader.
        h.on_fetch(|req| {
            assert_eq!(req.headers[0].1, "new-refresh");
            Ok(response(200, json!({})))
        });
        host::fetch(&HttpRequest::get(ISSUER).header("X-Test", &placeholder(REFRESH))).unwrap();
    }

    #[test]
    fn late_unauthorized_reads_share_a_single_renewal_and_retry_once() {
        use crate::model::{ListQuery, ListState};
        let h = signed_in(None);
        h.on_fetch(|req| {
            if req.url.ends_with("/repositories/sample%2Fcart") {
                Ok(response(200, json!({"id":7})))
            } else {
                Ok(response(200, json!({"id":"me","lastOrganization":"org"})))
            }
        });
        let api = crate::api::Api::connect("sample/cart").unwrap();
        h.on_fetch(|req| {
            if req.url == TOKEN_URL {
                return Ok(response(200,json!({"token_type":"Bearer","access_token":"new-access","refresh_token":"new-refresh","expires_in":86400})));
            }
            Ok(response(401,json!({})))
        });
        use crate::reads::{Read, poll};
        let first = Read::deferred("first".into());
        let second = Read::deferred("second".into());
        let q = ListQuery::default();
        let mut a = std::pin::pin!(api.read_state_total(&first, &q, ListState::Closed));
        let mut b = std::pin::pin!(api.read_state_total(&second, &q, ListState::Closed));
        assert!(poll(a.as_mut()).is_pending() && poll(b.as_mut()).is_pending());
        assert_eq!(h.finish_fetches().len(), 2);
        assert!(poll(a.as_mut()).is_pending() && poll(b.as_mut()).is_pending());
        assert_eq!(h.finish_fetches().len(), 2);
        for result in [poll(a), poll(b)] {
            assert!(matches!(result,std::task::Poll::Ready(Err(e)) if e.contains("401")));
        }
        let sent = h.requests();
        assert_eq!(sent.iter().filter(|req| req.url == TOKEN_URL).count(), 1);
        assert!(sent.iter().rev().take(2).all(|req| {
            req.headers
                .contains(&("Authorization".into(), "Bearer new-access".into()))
        }));
        assert!(h.finish_fetches().is_empty());
    }

    #[test]
    fn retries_401_only_once_and_preserves_an_unrotated_refresh_token() {
        for returned in [None, Some("old-refresh")] {
            let h = signed_in(None);
            h.on_fetch(move |req| {
                if req.url == TOKEN_URL {
                    assert!(req.body.as_deref().unwrap().ends_with(b"&refresh_token=old-refresh"));
                    return Ok(response(200,json!({"access_token":"new-access","token_type":"bearer","refresh_token":returned})));
                }
                Ok(response(401,json!({})))
            });
            assert!(connect().unwrap_err().contains("401"));
            let requests = h.requests();
            assert_eq!(requests.len(), 3);
            assert_eq!(requests[1].url, TOKEN_URL);
            assert!(
                requests[2]
                    .headers
                    .contains(&("Authorization".into(), "Bearer new-access".into()))
            );
            assert!(host::secret_is_set(REFRESH));
        }
    }

    #[test]
    fn revoked_refresh_requires_login_and_does_not_switch_to_a_personal_token() {
        let h = signed_in(Some(0));
        h.set_secret("token", "personal");
        h.on_fetch(|req| {
            assert_eq!(req.url, TOKEN_URL);
            Ok(response(
                400,
                json!({"error":"invalid_grant","error_description":"private"}),
            ))
        });
        assert_eq!(connect().unwrap_err(), sign_in_again());
        assert!(host::storage::get(SESSION).unwrap().is_none());
        assert!(!host::secret_is_set(REFRESH));
        assert!(host::secret_is_set("token"));
        assert_eq!(h.requests().len(), 1);
        h.on_fetch(|req| {
            assert!(
                req.headers
                    .contains(&("Authorization".into(), "Bearer old-access".into()))
            );
            Ok(response(401, json!({})))
        });
        assert!(connect().unwrap_err().contains("401"));
    }

    #[test]
    fn transient_failure_does_not_erase_the_session_or_expose_responses() {
        let h = signed_in(Some(0));
        h.on_fetch(|_| Ok(response(503, json!({"message":"private"}))));
        let error = connect().unwrap_err();
        assert!(error.contains("503") && !error.contains("private"));
        assert!(host::secret_is_set(REFRESH));
        assert!(host::storage::get(SESSION).unwrap().is_some());
        assert_eq!(h.requests().len(), 1);
    }

    #[test]
    fn no_renewal_on_permission_denial_or_when_browser_login_is_cleared() {
        let h = signed_in(None);
        h.on_fetch(|_| Ok(response(403, json!({}))));
        assert!(connect().unwrap_err().contains("403"));
        host::secret_delete(ACCESS).unwrap();
        assert!(connect().is_err());
        assert_eq!(h.requests().len(), 1);
    }
    #[test]
    fn invalid_callbacks_never_exchange_or_save_codes() {
        for reply in [
            None,
            Some("state=wrong&code=private"),
            Some("state=test&code=private&state=test"),
            Some("state=test&code=a&code=b"),
            Some("state=test&error=denied&error_description=private"),
            Some("iss=https://other.invalid&state=test&code=x"),
        ] {
            let h = mock();
            h.queue_loopback_query(reply);
            assert!(
                !authorize("test", "verifier")
                    .unwrap_err()
                    .contains("private")
            );
            assert_eq!(h.requests().len(), 2);
            assert!(!host::secret_is_set(ACCESS));
        }
    }
    #[test]
    fn untrusted_discovery_never_opens_browser() {
        let h = mock();
        h.on_fetch(|_|Ok(HttpResponse {status:200,headers:vec![],body:json!({
            "issuer":ISSUER, "authorization_endpoint":"https://untrusted.invalid","registration_endpoint":format!("{ISSUER}/v1/oauth2/register"),"token_endpoint":format!("{ISSUER}/v1/oauth2/token")
        }).to_string().into_bytes()}));
        assert!(login().is_err());
        assert!(h.opened_urls().is_empty());
        assert_eq!(h.requests().len(), 1);
    }
}
