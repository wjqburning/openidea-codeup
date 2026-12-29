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
        call(&h, "repo_list", json!({})).unwrap(),
        json!({"repositories":[{"repository":"sample/cart"}]})
    );
    let list = call(&h, "mr_list", json!({"state":"all"})).unwrap();
    assert!(
        list["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["number"] == 41)
    );
    let args = json!({"number":41});
    let detail = call(&h, "mr_get", args.clone()).unwrap();
    assert_eq!(detail["mr"]["number"], 41);
    assert_eq!(detail["repositoryId"], 7);
    let files = call(&h, "mr_file_list", args.clone()).unwrap();
    assert_eq!(files["commit"], "source3");
    assert!(files["items"][0]["path"].is_string());
    let comments = call(&h, "mr_comment_list", args.clone()).unwrap();
    assert_eq!(comments["total"], 2);
    let checks = call(&h, "mr_checks_get", args).unwrap();
    assert_eq!(checks["commit"], files["commit"]);
    assert_eq!(checks["status"], "FAIL");
    assert!(checks["items"][0]["name"].is_string());
    assert!(!checks.to_string().contains("https://"));
    for r in h.requests() {
        assert!(r.method == "GET" || (r.method == "POST" && r.url.ends_with("/comments/list")));
    }
}

#[test]
fn mr_open_dispatches_without_fetching_or_accepting_an_external_target() {
    let h = host();
    let before = h.requests().len();
    for (args, view, suffix) in [
        (json!({"number":41}), "overview", ""),
        (json!({"number":41,"view":"files"}), "files", "/diffs"),
    ] {
        assert_eq!(
            call(&h, "mr_open", args).unwrap(),
            json!({"status":"requested","number":41,"view":view})
        );
        let msg: Value = serde_json::from_str(&h.view_messages().last().unwrap().1).unwrap();
        assert_eq!(
            msg,
            json!({"event":"command","action":"search","key":format!("https://codeup.aliyun.com/sample/cart/change/41{suffix}")})
        );
    }
    assert_eq!(h.revealed_views(), ["codeup"; 2]);
    assert!(h.opened_urls().is_empty());
    h.set_vcs_remotes(&[]);
    assert!(call(&h, "mr_open", json!({"number":41})).is_err());
    assert_eq!(h.view_messages().len(), 2);
    assert_eq!(h.requests().len(), before);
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
        call(&h, "repo_list", json!({})).unwrap(),
        json!({"repositories":[]})
    );
    h.set_vcs_remotes(&[(
        "origin",
        "https://codeup.aliyun.com/org/user:test-only@repo",
    )]);
    let error = call(&h, "repo_list", json!({})).unwrap_err();
    assert!(!error.to_string().contains("test-only"));
    h.set_vcs_remotes(&[("origin", "https://codeup.aliyun.com/org/repo")]);
    let rows = call(&h, "repo_list", json!({})).unwrap();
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
    let repos = call(&h, "repo_list", json!({})).unwrap();
    let rows = repos["repositories"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert!(call(&h, "mr_get", json!({"number":41})).is_err());
    assert!(call(&h, "mr_list", json!({"checkout":"other"})).is_err());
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
    assert!(call(&h, "mr_open", json!({"number":41})).is_err());
    assert!(call(&h, "mr_open", json!({"number":41,"checkout":"other"})).is_err());
    assert!(h.view_messages().is_empty());
    call(
        &h,
        "mr_open",
        json!({"number":41,"checkout":id,"view":"files"}),
    )
    .unwrap();
    let msg: Value = serde_json::from_str(&h.view_messages().last().unwrap().1).unwrap();
    assert_eq!(msg["checkout"], *id);
    assert_eq!(
        msg["key"],
        "https://codeup.aliyun.com/sample/orders/change/41/diffs"
    );
    assert_eq!(h.requests().len(), before);
    let list = call(&h, "mr_list", json!({"checkout":id})).unwrap();
    assert_eq!(list["repositoryId"], 8);
    assert_eq!(list["items"], json!([]));
    assert!(call(&h, "mr_get", json!({"checkout":id,"number":41})).is_err());
}

#[test]
fn retired_tool_names_are_rejected_before_dispatch() {
    let mr = json!({"number":41});
    let file = json!({"number":41,"path":"src/cart/price.ts"});
    let draft = json!({"number":41,"fromPatchSetId":"t1","toPatchSetId":"s3","content":"draft"});
    for (old, new, args) in [
        ("list_repositories", "repo_list", &json!({})),
        ("list_mrs", "mr_list", &json!({})),
        (
            "list_mrs_for_current_branch",
            "mr_list_for_current_branch",
            &json!({}),
        ),
        ("get_mr", "mr_get", &mr),
        ("open_mr", "mr_open", &mr),
        ("list_mr_versions", "mr_version_list", &mr),
        ("list_mr_commits", "mr_commit_list", &mr),
        ("list_mr_files", "mr_file_list", &mr),
        ("get_mr_file_diff", "mr_file_diff", &file),
        ("get_mr_checks", "mr_checks_get", &mr),
        ("list_mr_comments", "mr_comment_list", &mr),
        ("list_mr_draft_comments", "mr_draft_list", &mr),
        ("create_mr_draft_comment", "mr_draft_create", &draft),
    ] {
        let parse = |tool: &str| serde_json::from_value::<Query>(json!({(tool):args}));
        assert!(parse(new).is_ok(), "{new}");
        assert!(parse(old).is_err(), "{old}");
    }
}

#[test]
fn rejects_invalid_tools_and_arguments_before_network_access() {
    let h = host();
    let before = h.requests().len();
    for (name, args) in [
        ("merge_mr", json!({"number":41})),
        ("mr_open", json!({})),
        ("mr_open", json!({"number":0})),
        ("mr_open", json!({"number":9007199254740992u64})),
        ("mr_open", json!({"number":41,"view":"merge"})),
        ("mr_open", json!({"number":41,"url":"https://example.org"})),
        ("mr_get", json!({"number":0})),
        (
            "mr_get",
            json!({"number":41,"repository":"https://invalid.example"}),
        ),
        ("repo_list", json!({"checkout":"unknown"})),
        ("mr_list", json!({"scope":"pending","state":"closed"})),
        ("mr_list", json!({"state":"other"})),
        ("mr_list", json!({"search":"a".repeat(201)})),
        ("mr_comment_list", json!({"number":41,"page":0})),
        ("mr_file_list", json!({"number":41,"page":10001})),
    ] {
        assert!(call(&h, name, args).is_err(), "{name}");
    }
    h.set_project_root(None);
    assert!(call(&h, "mr_open", json!({"number":41})).is_err());
    assert!(h.revealed_views().is_empty());
    assert!(call(&h, "repo_list", json!({})).is_err());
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
            "mr_comment_list",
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
        let checks = call(&h, "mr_checks_get", json!({"number":41}));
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
    call(&h, "mr_get", json!({"number":41})).unwrap();
    assert!(api.cached_review(&mr).unwrap().patches.is_some());
}

#[test]
fn comparison_history_context_and_ranges_are_scoped_to_changed_files() {
    let h = host();
    let mr = call(&h, "mr_get", json!({"number":41})).unwrap();
    assert_eq!(mr["url"], "https://codeup.aliyun.com/sample/cart/change/41");
    assert_eq!(mr["reviewers"][0]["id"], "me");
    let versions = call(&h, "mr_version_list", json!({"number":41})).unwrap();
    assert_eq!(versions["total"], 4);
    assert_eq!(versions["fromPatchSetId"], "t1");
    assert_eq!(versions["toPatchSetId"], "s3");
    let commits = call(&h, "mr_commit_list", json!({"number":41})).unwrap();
    assert_eq!(commits["items"][0]["id"], mr["commit"]);
    let mut args = json!({"number":41,"fromPatchSetId":"s2","toPatchSetId":"s3"});
    let files = call(&h, "mr_file_list", args.clone()).unwrap();
    assert_eq!(files["total"], 1);
    args["path"] = files["items"][0]["path"].clone();
    let diff = call(&h, "mr_file_diff", args.clone()).unwrap();
    assert_eq!(diff["total"], 5);
    assert_eq!(diff["items"][2]["leftLine"], 3);
    assert_eq!(diff["items"][3]["rightLine"], 3);
    assert_eq!(diff["items"][2]["kind"], "delete");
    assert_eq!(diff["items"][3]["kind"], "add");
    args["side"] = json!("left");
    args["startLine"] = json!(3);
    args["endLine"] = json!(3);
    assert_eq!(call(&h, "mr_file_diff", args.clone()).unwrap()["total"], 1);
    args["path"] = json!("other");
    assert!(call(&h, "mr_file_diff", args).is_err());
    let published = call(
        &h,
        "mr_comment_list",
        json!({"number":41,"groupByThread":true,"path":"src/cart/price.ts"}),
    )
    .unwrap();
    assert_eq!(published["total"], 1);
    assert_eq!(published["items"][0]["location"]["side"], "right");
    assert_eq!(published["items"][0]["replies"], json!([]));
}

#[test]
fn branch_and_filter_queries_never_switch_tabs() {
    let h = host();
    h.set_vcs_repositories(vec![RepositoryInfo {
        root: "/demo".into(),
        branch: Some("fix/price-format".into()),
        remotes: vec![(
            "origin".into(),
            "git@codeup.aliyun.com:sample/cart.git".into(),
        )],
        ..Default::default()
    }]);
    let res = call(&h, "mr_list_for_current_branch", json!({})).unwrap();
    assert_eq!(res["number"], 42);
    assert_eq!(res["complete"], true);
    let filtered=call(&h,"mr_list",json!({"sourceBranch":"fix/price-format","targetBranch":"main","labelIds":["bug"],"reviewerIds":["me"]})).unwrap();
    assert_eq!(filtered["items"].as_array().unwrap().len(), 1);
    assert_eq!(filtered["items"][0]["number"], 42);
    assert!(
        h.requests()
            .iter()
            .any(|r| r.url.contains("reviewerIds=me") && r.url.contains("labelIds=bug"))
    );
    assert!(h.view_messages().is_empty());
}

#[test]
fn invalid_navigation_and_writes_fail_before_network() {
    let h = host();
    let before = h.requests().len();
    for (tool, args) in [
        ("mr_open", json!({"number":41,"line":1})),
        ("mr_open", json!({"number":41,"view":"checks","path":"foo"})),
        ("mr_list", json!({"labelIds":["a,b"]})),
        ("mr_list", json!({"scope":"pending","reviewerIds":["me"]})),
        ("mr_file_diff", json!({"number":41,"path":"../file"})),
        (
            "mr_file_diff",
            json!({"number":41,"path":"foo","startLine":3,"endLine":2}),
        ),
        ("mr_file_list", json!({"number":41,"fromPatchSetId":"t1"})),
        (
            "mr_draft_create",
            json!({"number":41,"content":"text","fromPatchSetId":"t1","toPatchSetId":"s3","draft":false}),
        ),
        (
            "mr_draft_create",
            json!({"number":41,"content":"text","fromPatchSetId":"t1","toPatchSetId":"s3","path":"foo"}),
        ),
        ("mr_draft_create", json!({"number":41,"content":"text"})),
    ] {
        assert!(call(&h, tool, args).is_err(), "{tool}");
    }
    for view in ["commits", "checks", "unresolved"] {
        call(&h, "mr_open", json!({"number":41,"view":view})).unwrap();
        let m: Value = serde_json::from_str(&h.view_messages().last().unwrap().1).unwrap();
        assert_eq!(m["key"]["destination"]["page"], view);
    }
    call(&h, "mr_open", json!({"number":41,"path":"a","line":2})).unwrap();
    let m: Value = serde_json::from_str(&h.view_messages().last().unwrap().1).unwrap();
    assert_eq!(m["key"]["destination"]["target"]["line"], 2);
    assert_eq!(h.requests().len(), before);
}

#[test]
fn drafts_are_private_owned_and_version_bound() {
    let h = host();
    h.on_fetch(|req|{
 let path=req.url.strip_prefix("https://openapi-rdc.aliyuncs.com/oapi/v1").unwrap();
 let body=req.body.as_deref().map(|b|std::str::from_utf8(b).unwrap());
 let obj=if path.ends_with("/comments"){
 let v:Value=serde_json::from_str(body.unwrap()).unwrap();
 assert_eq!(v["draft"],true);
 assert_eq!(req.method,"POST");
 json!({"comment_biz_id":"own"})
 }else if path.ends_with("/comments/list"){
 let v:Value=serde_json::from_str(body.unwrap()).unwrap();
 assert_eq!(v["state"],"DRAFT");
 json!([{"state":"DRAFT","comment_biz_id":"own","content":"mine","author":{"name":"A","userId":"me"}},
 {"state":"DRAFT","comment_biz_id":"other","content":"hidden","author":{"name":"A","userId":"not-me"}},
 {"state":"OPENED","comment_biz_id":"published","content":"hidden","author":{"name":"A","userId":"me"}}])
 }else{crate::sample::response(path,body).unwrap()};
 Ok(HttpResponse{status:200,headers:vec![],body:serde_json::to_vec(&obj).unwrap()})
 });
    let save = |args| call(&h, "mr_draft_create", args);
    let mut args =
        json!({"number":41,"content":"my comment","fromPatchSetId":"t1","toPatchSetId":"s2"});
    assert!(save(args.clone()).is_err());
    args["number"] = json!(39);
    assert!(save(args.clone()).is_err());
    args["number"] = json!(41);
    args["toPatchSetId"] = json!("s3");
    assert_eq!(save(args.clone()).unwrap()["private"], true);
    args["path"] = json!("src/cart/price.ts");
    args["line"] = json!(99);
    args["side"] = json!("left");
    assert!(save(args.clone()).is_err());
    args["line"] = json!(2);
    save(args).unwrap();
    let posts: Vec<Value> = h
        .requests()
        .iter()
        .filter(|r| r.url.ends_with("/comments"))
        .map(|r| serde_json::from_slice(r.body.as_ref().unwrap()).unwrap())
        .collect();
    assert_eq!(posts.len(), 2);
    assert_eq!(posts[0]["comment_type"], "GLOBAL_COMMENT");
    assert_eq!(posts[1]["line_number"], 2);
    assert_eq!(posts[1]["patchset_biz_id"], "t1");
    let result = call(&h, "mr_draft_list", json!({"number":41})).unwrap();
    assert_eq!(result["total"], 1);
    assert_eq!(result["items"][0]["content"], "mine");
}

fn dispatch(h: &MockHost, name: &str, args: Value, yes: bool) -> Value {
    use openidea_plugin::views::{ViewEvent, Views};
    let queued = call(h, name, args).unwrap();
    assert_eq!(queued["status"], "pending_confirmation");
    let id = &queued["requestId"];
    let message: Value = serde_json::from_str(&h.view_messages().last().unwrap().1).unwrap();
    assert_eq!(
        message,
        json!({"action":"confirmMcp","event":"command","key":id})
    );
    let check = || call(h, "mr_write_status", json!({"requestId":id})).unwrap();
    assert_eq!(check()["status"], "pending_confirmation");
    h.answer_next_prompt(yes.then_some(&[][..]));
    Codeup
        .handle(
            "codeup",
            ViewEvent::Message(
                json!({"id":2,"window":[1,2,3,4],"action":"confirmMcp","key":id}).to_string(),
            ),
            &h.invocation(),
        )
        .unwrap();
    let pane = crate::view::inbox::PaneId::new(&h.invocation(), [1, 2, 3, 4]).unwrap();
    assert!(confirm(&h.invocation(), &pane, id.as_str().unwrap()).is_err());
    check()
}

#[test]
fn writes_reject_agent_confirmation_stale_targets_and_unscoped_ids() {
    let h = host();
    let before = h.requests().len();
    let key = "a".repeat(64);
    for (tool, args) in [
        (
            "mr_create",
            json!({"sourceBranch":"main","targetBranch":"main","title":"x"}),
        ),
        (
            "mr_merge",
            json!({"number":41,"revision":key,"strategy":"squash","confirmed":true}),
        ),
        (
            "mr_merge",
            json!({"number":41,"revision":key,"strategy":"squash","removeSourceBranch":true}),
        ),
        ("mr_update", json!({"number":41,"revision":key})),
        (
            "mr_review",
            json!({"number":41,"revision":key,"opinion":"PASS","drafts":["hidden"]}),
        ),
        (
            "mr_reviewer_set",
            json!({"number":41,"revision":key,"reviewerIds":["me","me"]}),
        ),
        (
            "mr_label_attach",
            json!({"number":41,"revision":key,"labelIds":[]}),
        ),
        ("mr_draft_delete", json!({"number":41,"key":"plain-id"})),
        (
            "mr_draft_update",
            json!({"number":41,"key":key,"content":" "}),
        ),
        (
            "mr_comment_create",
            json!({"number":41,"content":"public","fromPatchSetId":"t1","toPatchSetId":"s3","path":"../secret"}),
        ),
        ("mr_close", json!({"number":0,"revision":key})),
    ] {
        assert!(call(&h, tool, args).is_err(), "{tool}")
    }
    assert_eq!(h.requests().len(), before);
    assert!(h.view_messages().is_empty());
    let stale = dispatch(
        &h,
        "mr_merge",
        json!({"number":41,"revision":key,"strategy":"squash"}),
        true,
    );
    assert_eq!(stale["status"], "error");
    assert!(h.requests().iter().all(|r| r.method == "GET"));
}

#[test]
fn receipt_poll_rechecks_identity_without_resolving_the_repository_again() {
    let h = host();
    let rev = call(&h, "mr_get", json!({"number":42})).unwrap()["revision"].clone();
    let queued = call(&h, "mr_close", json!({"number":42,"revision":rev})).unwrap();
    let check = || {
        call(
            &h,
            "mr_write_status",
            json!({"requestId":queued["requestId"]}),
        )
    };
    let start = h.requests().len();
    assert_eq!(check().unwrap()["status"], "pending_confirmation");
    assert_eq!(h.requests().len(), start + 1);
    assert!(h.requests()[start].url.ends_with("/platform/user"));
    h.set_vcs_remotes(&[("origin", "git@codeup.aliyun.com:sample/other.git")]);
    assert!(check().is_err());
    assert_eq!(h.requests().len(), start + 1);
    h.set_vcs_remotes(&[("origin", "git@codeup.aliyun.com:sample/cart.git")]);
    h.on_fetch(|req| {
        assert!(req.url.ends_with("/platform/user"));
        Ok(HttpResponse {
            status: 200,
            headers: vec![],
            body: serde_json::to_vec(&json!({"id":"another-user","lastOrganization":"sample"}))
                .unwrap(),
        })
    });
    assert!(check().is_err());
}

#[test]
fn confirmed_writes_bind_project_cancel_once_and_reject_parallel_requests() {
    let h = host();
    let rev = &call(&h, "mr_get", json!({"number":42})).unwrap()["revision"];
    let args = json!({"number":42,"revision":rev,"strategy":"no-fast-forward"});
    assert_eq!(
        dispatch(&h, "mr_merge", args.clone(), false)["status"],
        "cancelled"
    );
    let queued = call(&h, "mr_merge", args.clone()).unwrap();
    assert!(call(&h, "mr_merge", args).is_err());
    h.set_project_root(Some("/second"));
    let id = &queued["requestId"];
    assert!(call(&h, "mr_write_status", json!({"requestId":id})).is_err());
    let pane = crate::view::inbox::PaneId::new(&h.invocation(), [1, 2, 3, 4]).unwrap();
    assert!(confirm(&h.invocation(), &pane, id.as_str().unwrap()).is_err());
    assert!(h.requests().iter().all(|r| r.method == "GET"));
}

fn writing_host() -> MockHost {
    let h = host();
    h.on_fetch(|req|{
        let path=req.url.strip_prefix("https://openapi-rdc.aliyuncs.com/oapi/v1").unwrap();
        let body=req.body.as_deref().map(|b|std::str::from_utf8(b).unwrap());
        let obj=if path.ends_with("/comments/list") && body.unwrap().contains("DRAFT"){
            json!([{"state":"DRAFT","comment_biz_id":"own","content":"mine","author":{"name":"A","userId":"me"}}])
        }else if req.method=="GET" || path.ends_with("/comments/list") || path.ends_with("/changeRequests"){
            crate::sample::response(path,body).unwrap()
        }else if path.ends_with("/merge"){
            json!({"localId":42,"targetProjectId":7,"status":"MERGED"})
        }else{json!({"result":true})};
        Ok(HttpResponse{status:200,headers:vec![],body:serde_json::to_vec(&obj).unwrap()})
    });
    h
}

#[test]
fn mcp_write_refreshes_fresh_inbox_and_supersedes_pre_write_reads() {
    use crate::tests::web_views::inbox_command;

    let h = writing_host();
    let list = inbox_command(&h, json!({"id":1,"action":"load"}));
    let rev = &call(&h, "mr_get", json!({"number":42})).unwrap()["revision"];
    let update = |title, yes| {
        dispatch(
            &h,
            "mr_update",
            json!({"number":42,"revision":rev,"title":title}),
            yes,
        )
    };
    let ticket = |id| {
        let data = inbox_command(&h, json!({"id":id,"action":"context"}));
        assert_eq!(data["review"]["listId"], list["review"]["listId"]);
        data["review"]["refreshTicket"].clone()
    };
    assert_eq!(update("cancel", false)["status"], "cancelled");
    assert!(ticket(3).is_null());
    assert_eq!(update("first", true)["status"], "applied");
    let first = ticket(4);
    assert!(first.is_number());
    assert_eq!(update("second", true)["status"], "applied");
    let second = ticket(5);
    assert!(second.is_number());
    assert_ne!(first, second);
    assert!(inbox_command(&h, json!({"id":6,"action":"revalidate","key":first})).is_null());
    let fresh = inbox_command(&h, json!({"id":7,"action":"revalidate","key":second}));
    assert_eq!(fresh["review"]["listId"], list["review"]["listId"]);
    assert!(ticket(8).is_null());
}

#[test]
fn confirmed_review_and_metadata_actions_send_only_selected_fields() {
    let h = writing_host();
    let rev = &call(&h, "mr_get", json!({"number":42})).unwrap()["revision"];
    assert_eq!(call(&h, "repo_member_list", json!({})).unwrap()["total"], 3);
    assert_eq!(
        call(&h, "repo_label_list", json!({})).unwrap()["items"][0]["id"],
        "bug"
    );
    for (name, args, body) in [
        (
            "mr_update",
            json!({"title":"t","description":"d"}),
            json!({"title":"t","description":"d"}),
        ),
        (
            "mr_reviewer_set",
            json!({"reviewerIds":["sam"]}),
            json!({"userIds":["sam"]}),
        ),
        (
            "mr_label_attach",
            json!({"labelIds":["improvement"]}),
            json!({"label_id_list":["improvement"]}),
        ),
        (
            "mr_review",
            json!({"opinion":"NOT_PASS","comment":"change"}),
            json!({"reviewOpinion":"NOT_PASS","reviewComment":"change"}),
        ),
        (
            "mr_review",
            json!({"opinion":"PASS"}),
            json!({"reviewOpinion":"PASS"}),
        ),
        ("mr_close", json!({}), json!({})),
        (
            "mr_merge",
            json!({"strategy":"squash"}),
            json!({"mergeType":"squash","removeSourceBranch":false}),
        ),
    ] {
        let mut input = args;
        input["revision"] = rev.clone();
        input["number"] = json!(42);
        let result = dispatch(&h, name, input, true);
        assert_eq!(result["status"], "applied", "{name}: {result}");
        let reqs = h.requests();
        let last = reqs.iter().rev().find(|r| r.method != "GET").unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(last.body.as_ref().unwrap()).unwrap(),
            body
        );
    }
    let invalid = dispatch(&h, "mr_reopen", json!({"number":42,"revision":rev}), true);
    assert_eq!(invalid["status"], "error");
}

#[test]
fn confirmed_discussions_use_owned_keys_and_original_reply_coordinates() {
    let h = writing_host();
    let key = &call(&h, "mr_draft_list", json!({"number":41})).unwrap()["items"][0]["key"];
    let root = &call(&h, "mr_comment_list", json!({"number":41})).unwrap()["items"][0]["key"];
    assert_eq!(
        dispatch(&h, "mr_draft_delete", json!({"number":41,"key":root}), true)["status"],
        "error"
    );
    for (name, args) in [
        (
            "mr_draft_update",
            json!({"number":41,"key":key,"content":"edited"}),
        ),
        ("mr_draft_delete", json!({"number":41,"key":key})),
        (
            "mr_comment_create",
            json!({"number":41,"fromPatchSetId":"t1","toPatchSetId":"s3","content":"public"}),
        ),
        (
            "mr_comment_reply",
            json!({"number":41,"key":root,"content":"reply"}),
        ),
        ("mr_thread_resolve", json!({"number":41,"key":root})),
    ] {
        let result = dispatch(&h, name, args, true);
        assert_eq!(result["status"], "applied", "{name}: {result}");
    }
    let reqs = h.requests();
    let posts: Vec<Value> = reqs
        .iter()
        .filter(|r| r.url.ends_with("/comments"))
        .map(|r| serde_json::from_slice(r.body.as_ref().unwrap()).unwrap())
        .collect();
    assert_eq!(posts.len(), 2);
    assert!(posts.iter().all(|v| v["draft"] == false));
    assert_eq!(posts[1]["parent_comment_biz_id"], "price-question");
    assert_eq!(posts[1]["line_number"], 2);
    assert_eq!(
        dispatch(
            &h,
            "mr_thread_reopen",
            json!({"number":41,"key":root}),
            true
        )["status"],
        "error"
    );
}

#[test]
fn creation_uses_only_verified_branches_and_prevents_duplicate_open_requests() {
    let h = host();
    for (source, want) in [
        ("fix/price-format", "error"),
        ("release", "applied"),
        ("release", "error"),
    ] {
        let result = dispatch(
            &h,
            "mr_create",
            json!({"sourceBranch":source,"targetBranch":"main","title":"Test creation"}),
            true,
        );
        assert_eq!(result["status"], want, "{result}");
    }
    assert_eq!(
        h.requests()
            .iter()
            .filter(|r| r.method == "POST" && r.url.ends_with("/changeRequests"))
            .count(),
        1
    );
}

mod workflow;
