//! Yunxiao central OAuth for public clients. Only the short-lived access token is kept.
use crate::{ResultOf, tr};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use openidea_plugin::{HttpRequest, host};
use serde::{Deserialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};

const ISSUER: &str = "https://openapi-rdc.aliyuncs.com";
const SCOPE: &str = "base:read codeup:write";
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
struct Access {
    access_token: String,
    token_type: String,
}

fn fetch<T: DeserializeOwned>(mut request: HttpRequest, step: &str) -> ResultOf<T> {
    request.timeout_ms = Some(10000);
    let res = host::fetch(&request)
        .map_err(|_| format!("{step} · {}", tr("Network error", "网络请求失败")))?;
    if !matches!(res.status, 200 | 201) {
        return Err(format!("{step} (HTTP {})", res.status));
    }
    serde_json::from_slice(&res.body)
        .map_err(|_| format!("{step} · {}", tr("Invalid response", "响应格式异常")))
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
        || meta.token_endpoint != format!("{ISSUER}/v1/oauth2/token")
    {
        return Err(tr("Unexpected Yunxiao OAuth endpoint", "云效授权地址校验失败").into());
    }
    let callback = host::begin_loopback("oauth/callback").map_err(|e| e.to_string())?;
    let uri = callback.redirect_uri();
    let body = serde_json::json!({
        "client_name":"OpenIDEA Codeup", "redirect_uris":[uri],
        "token_endpoint_auth_method":"none", "grant_types":["authorization_code"],
        "response_types":["code"], "scope":SCOPE
    })
    .to_string();
    let client: Registration = fetch(
        HttpRequest::post(&meta.registration_endpoint, body.as_bytes())
            .header("Content-Type", "application/json"),
        tr("Client registration failed", "注册云效客户端失败"),
    )?;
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
    let access: Access = fetch(
        HttpRequest::post(&meta.token_endpoint, form.as_bytes())
            .header("Content-Type", "application/x-www-form-urlencoded"),
        tr("Token exchange failed", "换取云效访问令牌失败"),
    )?;
    if !access.token_type.eq_ignore_ascii_case("bearer")
        || access.access_token.is_empty()
        || !access.access_token.bytes().all(|b| b.is_ascii_graphic())
    {
        return Err(tr("Invalid OAuth token response", "云效令牌响应无效").into());
    }
    host::secret_set("oauth_access", &access.access_token).map_err(|_| {
        tr(
            "Cannot save login in the system keychain",
            "无法将登录信息保存到系统钥匙串",
        )
        .into()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use openidea_plugin::{HttpResponse, mock::MockHost};
    use serde_json::json;

    fn mock() -> MockHost {
        let h = MockHost::install().with_capabilities(&["secrets", "net:openapi-rdc.aliyuncs.com"]);
        h.declare_secret("oauth_access");
        h.on_fetch(|req| {
            let body = match req.url.strip_prefix(ISSUER).unwrap() {
                "/.well-known/oauth-authorization-server" => json!({
                    "issuer":ISSUER,"authorization_endpoint":"https://account-devops.aliyun.com/v1/oauth2/authorize",
                    "registration_endpoint":format!("{ISSUER}/v1/oauth2/register"),"token_endpoint":format!("{ISSUER}/v1/oauth2/token")
                }),
                "/v1/oauth2/register" => {
                    let client: serde_json::Value=serde_json::from_slice(req.body.as_ref().unwrap()).unwrap();
                    assert_eq!(client["scope"],SCOPE);
                    assert_eq!(client["redirect_uris"][0],"http://127.0.0.1:49153/oauth/callback");
                    assert_eq!(client["token_endpoint_auth_method"], "none");
                    json!({"client_id":"public-id"})
                }
                "/v1/oauth2/token" => {
                    let params: std::collections::HashMap<_,_>=form_urlencoded::parse(req.body.as_ref().unwrap()).collect();
                    assert_eq!(params["code"],"x+y=");
                    assert_eq!(params["code_verifier"],"dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk");
                    assert_eq!(params["redirect_uri"],"http://127.0.0.1:49153/oauth/callback");
                    json!({"access_token":"test-access","token_type":"Bearer","refresh_token":"never-store"})
                }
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
    fn browser_login_binds_pkce_and_keeps_personal_token_separate() {
        let h = mock();
        h.set_secret("token", "personal-test");
        h.queue_loopback_query(Some("code=x%2By%3D&state=test"));
        authorize("test", "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk").unwrap();
        let url = &h.opened_urls()[0];
        assert!(url.starts_with("https://account-devops.aliyun.com/v1/oauth2/authorize?"));
        assert!(url.contains("code_challenge=E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"));
        assert!(url.contains("code_challenge_method=S256"));
        assert!(url.contains("scope=base%3Aread+codeup%3Awrite"));
        assert!(!url.contains("dBjft"));
        assert!(host::secret_is_set("token"));
        crate::api::Api::connect(false, None, "7").unwrap();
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
            assert!(!host::secret_is_set("oauth_access"));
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
