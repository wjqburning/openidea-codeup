use super::*;
use openidea_plugin::{HttpResponse, RepositoryInfo, mock::MockHost};

fn host() -> MockHost {
    let (host, _) = crate::tests::wire();
    let host = host.with_capabilities(&[
        "project.read",
        "vcs.read",
        "secrets",
        "storage",
        "net:openapi-rdc.aliyuncs.com",
    ]);
    host.set_project_root(Some("/demo"));
    host.set_vcs_remotes(&[("origin", "git@codeup.aliyun.com:sample/cart.git")]);
    host
}

fn call(host: &MockHost, name: &str, args: Value) -> Result<Value, Error> {
    let raw = Codeup.call(name, &args.to_string(), &host.invocation())?;
    assert!(!raw.contains("test-only") && !raw.contains("/demo"));
    Ok(serde_json::from_str(&raw).unwrap())
}

#[test]
fn reads_use_the_project_account_and_never_mutate_reviews() {
    let h = host();
    assert_eq!(
        call(&h, "list_repositories", json!({})).unwrap(),
        json!({"repositories":[{"repository":"sample/cart"}]})
    );
    let list = call(&h, "list_mrs", json!({"state":"all"})).unwrap();
    assert!(
        list["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["number"] == 41)
    );
    let args = json!({"number":41});
    let detail = call(&h, "get_mr", args.clone()).unwrap();
    assert_eq!(detail["mr"]["number"], 41);
    assert_eq!(detail["repositoryId"], 7);
    let files = call(&h, "list_mr_files", args.clone()).unwrap();
    assert_eq!(files["commit"], "source3");
    assert!(files["items"][0]["path"].is_string());
    let comments = call(&h, "list_mr_comments", args.clone()).unwrap();
    assert_eq!(comments["total"], 2);
    let checks = call(&h, "get_mr_checks", args).unwrap();
    assert_eq!(checks["commit"], files["commit"]);
    assert_eq!(checks["status"], "FAIL");
    assert!(checks["items"][0]["name"].is_string());
    assert!(!checks.to_string().contains("https://"));
    for r in h.requests() {
        assert!(r.method == "GET" || (r.method == "POST" && r.url.ends_with("/comments/list")));
    }
}

#[test]
fn repository_listing_does_not_echo_raw_urls() {
    let h = MockHost::install().with_capabilities(&["project.read", "vcs.read"]);
    h.set_project_root(Some("/demo"));
    h.set_vcs_remotes(&[(
        "origin",
        "https://user:test-only@codeup.aliyun.com/org/repo",
    )]);
    assert_eq!(
        call(&h, "list_repositories", json!({})).unwrap(),
        json!({"repositories":[]})
    );
    h.set_vcs_remotes(&[(
        "origin",
        "https://codeup.aliyun.com/org/user:test-only@repo",
    )]);
    let error = call(&h, "list_repositories", json!({})).unwrap_err();
    assert!(!error.to_string().contains("test-only"));
    h.set_vcs_remotes(&[("origin", "https://codeup.aliyun.com/org/repo")]);
    let rows = call(&h, "list_repositories", json!({})).unwrap();
    assert_eq!(rows["repositories"][0]["repository"], "org/repo");
    assert!(h.requests().is_empty());
}

#[test]
fn arguments_cannot_redirect_the_connection_or_select_ambiguous_repositories() {
    let h = host();
    h.set_setting("repository", r#""unrelated/repo""#);
    h.set_vcs_repositories(
        ["cart", "orders"]
            .map(|name| RepositoryInfo {
                root: format!("/demo/{name}"),
                remotes: vec![(
                    "origin".into(),
                    format!("git@codeup.aliyun.com:sample/{name}.git"),
                )],
                ..Default::default()
            })
            .to_vec(),
    );
    let before = h.requests().len();
    let repos = call(&h, "list_repositories", json!({})).unwrap();
    let rows = repos["repositories"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert!(call(&h, "get_mr", json!({"number":41})).is_err());
    assert!(call(&h, "list_mrs", json!({"checkout":"other"})).is_err());
    assert_eq!(h.requests().len(), before);
    h.on_fetch(|req| {
        let body = if req.url.ends_with("/repositories/sample%2Forders") {
            json!({"id":8})
        } else if req.url.contains("projectIds=8") {
            json!([])
        } else {
            crate::sample::response(
                req.url
                    .strip_prefix("https://openapi-rdc.aliyuncs.com/oapi/v1")
                    .unwrap(),
                None,
            )
            .unwrap()
        };
        Ok(HttpResponse {
            status: 200,
            headers: vec![],
            body: serde_json::to_vec(&body).unwrap(),
        })
    });
    let id = &rows
        .iter()
        .find(|r| r["repository"] == "sample/orders")
        .unwrap()["checkout"];
    let list = call(&h, "list_mrs", json!({"checkout":id})).unwrap();
    assert_eq!(list["repositoryId"], 8);
    assert_eq!(list["items"], json!([]));
    assert!(call(&h, "get_mr", json!({"checkout":id,"number":41})).is_err());
}

#[test]
fn rejects_invalid_tools_and_arguments_before_network_access() {
    let h = host();
    let before = h.requests().len();
    for (name, args) in [
        ("merge_mr", json!({"number":41})),
        ("get_mr", json!({"number":0})),
        (
            "get_mr",
            json!({"number":41,"repository":"https://invalid.example"}),
        ),
        ("list_repositories", json!({"checkout":"unknown"})),
        ("list_mrs", json!({"scope":"pending","state":"closed"})),
        ("list_mrs", json!({"state":"other"})),
        ("list_mrs", json!({"search":"a".repeat(201)})),
        ("list_mr_comments", json!({"number":41,"page":0})),
        ("list_mr_files", json!({"number":41,"page":10001})),
    ] {
        assert!(call(&h, name, args).is_err(), "{name}");
    }
    h.set_project_root(None);
    assert!(call(&h, "list_repositories", json!({})).is_err());
    assert_eq!(h.requests().len(), before);
}

#[test]
fn published_replies_keep_parent_ids_across_pages_and_hide_deleted_or_draft_text() {
    let h = host();
    h.on_fetch(|req| {
        let path = req
            .url
            .strip_prefix("https://openapi-rdc.aliyuncs.com/oapi/v1")
            .unwrap();
        let mut data = crate::sample::response(
            path,
            req.body.as_deref().map(|b| std::str::from_utf8(b).unwrap()),
        )
        .unwrap();
        if path.ends_with("/comments/list") && !data.as_array().unwrap().is_empty() {
            let mut children: Vec<_> = (1..=PAGE)
                .map(|i| json!({"author":{"name":"A"},"content":i.to_string()}))
                .collect();
            children.push(json!({"author":{"name":"A"},"content":"private","state":"DRAFT"}));
            children.push(json!({"author":{"name":"A"},"content":"removed","is_deleted":true}));
            data[0]["child_comments_list"] = json!(children);
            data[0]["comment_biz_id"] = json!("thread");
        }
        Ok(HttpResponse {
            status: 200,
            headers: vec![],
            body: serde_json::to_vec(&data).unwrap(),
        })
    });
    for page in 1..=2 {
        let result = call(
            &h,
            "list_mr_comments",
            json!({"number":41,"unresolvedOnly":true,"page":page}),
        )
        .unwrap();
        assert_eq!(result["total"], PAGE + 1);
        if page == 1 {
            assert_eq!(result["nextPage"], 2);
            assert_eq!(result["items"][0]["id"], "thread");
        } else {
            assert_eq!(result["nextPage"], Value::Null);
            assert_eq!(result["items"][0]["parentId"], "thread");
            assert_eq!(result["items"][0]["content"], PAGE.to_string());
        }
    }
}

#[test]
fn missing_ci_is_not_success_and_errors_do_not_become_empty_results() {
    let h = host();
    for (status, payload) in [
        (200, json!({})),
        (
            200,
            json!({"itemCount":0,"status":"PASS","checkList":[],"commitStatuses":[]}),
        ),
        (403, json!({})),
    ] {
        h.on_fetch(move |req| {
            let path = req
                .url
                .strip_prefix("https://openapi-rdc.aliyuncs.com/oapi/v1")
                .unwrap();
            let (status, body) = if path.contains("/ciCheckList?") {
                (status, payload.clone())
            } else {
                (200, crate::sample::response(path, None).unwrap())
            };
            Ok(HttpResponse {
                status,
                headers: vec![],
                body: serde_json::to_vec(&body).unwrap(),
            })
        });
        let checks = call(&h, "get_mr_checks", json!({"number":41}));
        if status == 200 {
            let checks = checks.unwrap();
            assert_eq!(checks["items"], json!([]));
            assert_eq!(checks["status"], Value::Null);
        } else {
            assert!(checks.is_err());
        }
    }
}

#[test]
fn agent_reads_preserve_cached_review_patches() {
    let h = host();
    let api = Api::connect("sample/cart").unwrap();
    let mr = api.request_reference("!41").unwrap().unwrap();
    let patches = api.patches(&mr).unwrap();
    api.remember_review(&mr, Some(&patches));
    call(&h, "get_mr", json!({"number":41})).unwrap();
    assert!(api.cached_review(&mr).unwrap().patches.is_some());
}
