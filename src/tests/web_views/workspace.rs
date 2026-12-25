use super::*;
use openidea_plugin::{Event, RepositoryInfo};

fn mapping(root: &str, path: &str, branch: &str) -> RepositoryInfo {
    RepositoryInfo {
        root: format!("/demo/{root}"),
        branch: Some(branch.into()),
        remotes: vec![(
            "origin".into(),
            format!("git@codeup.aliyun.com:sample/{path}.git"),
        )],
        ..Default::default()
    }
}

fn workspace() -> MockHost {
    let host = web_inbox_host();
    host.set_setting("repository", r#""""#);
    host.set_project_root(Some("/demo"));
    host.set_vcs_repositories(vec![
        mapping("server", "orders", "release"),
        mapping("client", "cart", "feature/checkout"),
        RepositoryInfo {
            root: "/demo/vendor".into(),
            remotes: vec![("origin".into(), "git@github.com:sample/vendor.git".into())],
            ..Default::default()
        },
    ]);
    host.on_fetch(|req| {
        let path = req
            .url
            .strip_prefix("https://openapi-rdc.aliyuncs.com/oapi/v1")
            .unwrap();
        assert!(req.body.is_none());
        let data = if path.ends_with("/repositories/sample%2Fcart") {
            json!({"id":7})
        } else if path.ends_with("/repositories/sample%2Forders") {
            json!({"id":8})
        } else {
            let mut data = sample::response(path, None).unwrap();
            if path.contains("projectIds=8") {
                for item in data.as_array_mut().unwrap() {
                    item["sourceProjectId"] = json!(8);
                    item["targetProjectId"] = json!(8);
                }
            }
            data
        };
        Ok(HttpResponse {
            status: 200,
            headers: vec![],
            body: serde_json::to_vec(&data).unwrap(),
        })
    });
    host
}

#[test]
fn mapped_repositories_follow_files_and_keep_independent_queries_and_tabs() {
    let host = workspace();
    host.open_editor("/demo/server", "rust", "", &[]);
    let initial = inbox_command(&host, json!({"action":"load","id":1}));
    let client = &initial["repositories"][0]["id"];
    let server = &initial["repositories"][1]["id"];
    assert_eq!(initial["repositories"].as_array().unwrap().len(), 2);
    assert_eq!(&initial["checkout"], server);
    assert!(
        !host
            .requests()
            .iter()
            .any(|r| r.url.ends_with("sample%2Fcart"))
    );
    let server_list = inbox_command(
        &host,
        json!({"id":2,"action":"scope","key":"all","checkout":server}),
    );
    inbox_command(
        &host,
        json!({"id":3,"action":"select","key":"mr:8:41","checkout":server}),
    );
    inbox_command(
        &host,
        json!({"id":4,"action":"button","key":"new-mr","checkout":server}),
    );
    let params = |id: &str| {
        host.web_tabs()
            .into_iter()
            .filter(|((tab, _), _)| tab == id)
            .map(|(_, t)| serde_json::from_str::<Value>(t.params.as_deref().unwrap()).unwrap())
            .collect::<Vec<_>>()
    };
    assert_eq!(params("create-mr")[0]["currentBranch"], "release");
    let next = inbox_command(
        &host,
        json!({"id":5,"action":"repository","key":client,"checkout":server}),
    );
    assert_eq!(&next["checkout"], client);
    assert_eq!(next["scopes"][0]["selected"], true);
    inbox_command(
        &host,
        json!({"id":6,"action":"scope","key":"all","checkout":client}),
    );
    inbox_command(
        &host,
        json!({"id":7,"action":"select","key":"mr:7:41","checkout":client}),
    );
    inbox_command(
        &host,
        json!({"id":8,"action":"button","key":"new-mr","checkout":client}),
    );
    assert_eq!(params("create-mr").len(), 2);
    assert!(
        params("create-mr")
            .iter()
            .any(|t| t["currentBranch"] == "feature/checkout")
    );
    let tabs = params("mr-detail");
    assert_eq!(tabs.len(), 2);
    assert_ne!(tabs[0]["checkout"], tabs[1]["checkout"]);
    let back = inbox_command(
        &host,
        json!({"id":9,"action":"repository","key":server,"checkout":client}),
    );
    assert_eq!(server_list["review"]["listId"], back["review"]["listId"]);
    assert_eq!(back["review"]["selected"], "mr:8:41");
    assert_eq!(server_list["review"]["resume"], back["review"]["resume"]);
    Codeup.handle_events(
        &[Event::EditorFocused(Some("/demo/client".into()))],
        &host.invocation(),
    );
    let msg: Value = serde_json::from_str(&host.view_messages().last().unwrap().1).unwrap();
    assert_eq!(msg["event"], "editorRepository");
    assert_eq!(&msg["checkout"], client);
    Codeup.handle_events(&[Event::EditorFocused(None)], &host.invocation());
    let msg: Value = serde_json::from_str(&host.view_messages().last().unwrap().1).unwrap();
    assert_eq!(msg["event"], "editorRepository");
    assert_eq!(msg.get("checkout"), Some(&Value::Null));
}

#[test]
fn switch_cancels_the_previous_query_and_rejects_stale_roots() {
    let host = workspace();
    let initial = inbox_command(&host, json!({"action":"load","id":1}));
    let client = &initial["checkout"];
    let server = &initial["repositories"][1]["id"];
    begin_inbox(
        &host,
        json!({"id":2,"action":"scope","key":"all","checkout":client}),
    );
    let next = inbox_command(
        &host,
        json!({"id":3,"action":"repository","key":server,"checkout":client}),
    );
    assert_eq!(&next["checkout"], server);
    assert_eq!(next["scopes"][0]["selected"], true);
    let count = host.requests().len();
    host.set_vcs_repositories(vec![mapping("server", "orders", "release")]);
    for msg in [
        json!({"id":4,"action":"repository","key":client}),
        json!({"id":5,"action":"button","key":"new-mr","checkout":client}),
        json!({"id":6,"action":"reference","key":{"row":"mr:7:41","operation":"web"},"resume":initial["review"]["resume"],"checkout":client}),
    ] {
        begin_inbox(&host, msg);
        let data: Value = serde_json::from_str(&host.view_messages().last().unwrap().1).unwrap();
        assert!(data["error"].is_string(), "{data}");
    }
    assert_eq!(host.requests().len(), count);
    assert!(host.web_tabs().is_empty());
    assert!(host.opened_urls().is_empty());
    host.set_setting("repository", r#""7""#);
    let manual = inbox_command(&host, json!({"id":7,"action":"context","checkout":server}));
    assert_eq!(manual["repositories"], json!([]));
    assert!(manual["checkout"].is_null());
}

#[test]
fn duplicate_checkouts_of_one_remote_keep_distinct_detail_tabs_and_drafts() {
    let host = workspace();
    host.set_vcs_repositories(vec![
        mapping("client", "cart", "release"),
        mapping("server", "cart", "feature/checkout"),
    ]);
    let data = inbox_command(&host, json!({"action":"load","id":1}));
    let client = &data["checkout"];
    let server = &data["repositories"][1]["id"];
    assert_ne!(client, server);
    for checkout in [client, server] {
        if checkout == server {
            inbox_command(
                &host,
                json!({"id":5,"action":"repository","key":server,"checkout":client}),
            );
        }
        inbox_command(
            &host,
            json!({"id":6,"action":"scope","key":"all","checkout":checkout}),
        );
        inbox_command(
            &host,
            json!({"id":7,"action":"select","key":"mr:7:41","checkout":checkout}),
        );
        inbox_command(
            &host,
            json!({"id":8,"action":"button","key":"new-mr","checkout":checkout}),
        );
    }
    let tabs = host.web_tabs();
    assert_eq!(tabs.len(), 4);
    for (name, checkout) in [("client", client), ("server", server)] {
        let detail = tabs
            .values()
            .find(|t| t.title.starts_with(&format!("{name} · !41")))
            .unwrap();
        let params: Value = serde_json::from_str(detail.params.as_deref().unwrap()).unwrap();
        assert_eq!(&params["checkout"], checkout);
        let draft = tabs
            .values()
            .find(|t| t.title.ends_with(&format!(" · {name}")))
            .unwrap();
        let params: Value = serde_json::from_str(draft.params.as_deref().unwrap()).unwrap();
        assert_eq!(params["repository"], format!("{name} · cart"));
    }
}

#[test]
fn current_branch_uses_the_selected_root_and_opens_only_a_unique_match() {
    let host = workspace();
    let data = inbox_command(&host, json!({"id":1,"action":"load"}));
    let client = &data["repositories"][0]["id"];
    let server = &data["repositories"][1]["id"];
    assert_eq!(&data["checkout"], client);
    let lookup = |id, root: &Value| {
        inbox_command(
            &host,
            json!({"id":id,"action":"button","key":"current-branch","checkout":root}),
        )
    };
    let association = || {
        inbox_command(
            &host,
            json!({"id":20,"action":"association","checkout":client}),
        )
    };
    assert_eq!(association(), "mr:7:41");
    let count = host.requests().len();
    assert_eq!(association(), "mr:7:41");
    assert_eq!(host.requests().len(), count);
    assert!(host.web_tabs().is_empty());
    let opened = lookup(2, client);
    assert_eq!(opened["review"]["selected"], "mr:7:41", "{opened}");
    assert_eq!(host.web_tabs().len(), 1);
    inbox_command(
        &host,
        json!({"id":3,"action":"repository","key":server,"checkout":client}),
    );
    assert!(
        inbox_command(
            &host,
            json!({"id":21,"action":"association","checkout":server})
        )
        .is_null()
    );
    let other = lookup(4, server);
    assert_eq!(
        other["review"]["resume"]["query"]["source"], "release",
        "{other}"
    );
    assert_eq!(other["review"]["resume"]["query"]["scope"], "All");
    assert_eq!(host.web_tabs().len(), 1);
    assert!(
        !host
            .requests()
            .iter()
            .any(|r| r.url.contains("search=feature") || r.url.contains("sourceBranch="))
    );
    let cleared = inbox_command(
        &host,
        json!({"id":5,"action":"button","key":"clear-source","checkout":server}),
    );
    assert!(cleared["review"]["resume"]["query"]["source"].is_null());
}

#[test]
fn branch_lookup_excludes_forks_and_keeps_paging_until_the_end() {
    let host = workspace();
    let data = inbox_command(&host, json!({"id":1,"action":"load"}));
    let client = &data["repositories"][0]["id"];
    host.on_fetch(|req| {
        let path = req
            .url
            .strip_prefix("https://openapi-rdc.aliyuncs.com/oapi/v1")
            .unwrap();
        assert!(path.contains("/changeRequests?page="));
        let page: usize = path
            .split_once("page=")
            .unwrap()
            .1
            .split('&')
            .next()
            .unwrap()
            .parse()
            .unwrap();
        let template = sample::response("/repositories/7/changeRequests/41", None).unwrap();
        let items: Vec<Value> = (1..=crate::api::PAGE)
            .map(|k| {
                let mut row = template.clone();
                row["localId"] = json!((page - 1) * crate::api::PAGE + k);
                if k != 1 {
                    row["sourceBranch"] = json!("feature/checkout-other");
                }
                if page < 5 {
                    row["sourceProjectId"] = json!(8);
                }
                row
            })
            .collect();
        Ok(HttpResponse {
            status: 200,
            headers: vec![("X-Total".into(), (6 * crate::api::PAGE).to_string())],
            body: serde_json::to_vec(&items).unwrap(),
        })
    });
    assert!(
        inbox_command(
            &host,
            json!({"id":10,"action":"association","checkout":client})
        )
        .is_null()
    );
    let before = host.requests().len();
    let partial = inbox_command(
        &host,
        json!({"id":2,"action":"button","key":"current-branch","checkout":client}),
    );
    assert_eq!(host.requests().len() - before, 5);
    assert!(host.web_tabs().is_empty());
    assert_eq!(
        partial["review"]["rows"].as_array().unwrap().len(),
        1,
        "{partial}"
    );
    let rest = inbox_command(
        &host,
        json!({"id":3,"action":"button","key":"openidea.loadMore","checkout":client}),
    );
    assert_eq!(rest["review"]["rows"].as_array().unwrap().len(), 2);
    assert!(host.web_tabs().is_empty());
}
