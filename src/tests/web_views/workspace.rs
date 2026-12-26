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
        let data = if path.ends_with("/repositories/sample%2Forders") {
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
fn review_notification_returns_to_its_checkout_and_rejects_removed_mappings() {
    let host = workspace();
    let initial = inbox_command(&host, json!({"action":"load","id":1}));
    let client = &initial["checkout"];
    let server = &initial["repositories"][1]["id"];
    assert_ne!(client, server);
    let mut old = inbox_command(
        &host,
        json!({"action":"check","id":2,"checkout":client,"key":null}),
    )["snapshot"]
        .clone();
    old["counts"] = json!({});
    host.set_setting("autoRefresh", "true");
    host.set_setting("reviewNotifications", "true");
    inbox_command(
        &host,
        json!({"action":"check","id":3,"checkout":client,"key":old}),
    );
    let notes = host.notifications_with_actions();
    let alert = &notes[0].actions[0];
    inbox_command(
        &host,
        json!({"action":"repository","id":4,"key":server,"checkout":client}),
    );
    let click = || {
        Codeup.run_command(
            &alert.command,
            &host.invocation(),
            alert.argument.as_deref(),
        )
    };
    click().unwrap();
    let event: Value = serde_json::from_str(&host.view_messages().last().unwrap().1).unwrap();
    assert_eq!(event["checkout"], *client);
    assert_eq!(event["key"], "pending");
    host.set_vcs_repositories(vec![mapping("server", "orders", "release")]);
    assert!(click().is_err());
}

#[test]
fn mapped_repositories_follow_files_and_keep_independent_queries_and_tabs() {
    let host = workspace();
    host.open_editor("/demo/server", "rust", "", &[]);
    let before = host.requests().len();
    let initial = inbox_command(&host, json!({"action":"load","id":1}));
    let client = &initial["repositories"][0]["id"];
    let server = &initial["repositories"][1]["id"];
    assert_eq!(initial["repositories"].as_array().unwrap().len(), 2);
    assert_eq!(&initial["checkout"], server);
    assert!(
        !host.requests()[before..]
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
    let detected = inbox_command(&host, json!({"id":7,"action":"context","checkout":server}));
    assert_eq!(detected["repositories"].as_array().unwrap().len(), 1);
    assert_eq!(&detected["checkout"], server);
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
fn repository_outage_retires_native_review_indicators() {
    let host = workspace();
    let data = inbox_command(&host, json!({"id":1,"action":"load"}));
    let client = &data["checkout"];
    inbox_command(&host, json!({"id":2,"action":"check","checkout":client}));
    assert!(host.view_badges().contains_key("codeup"));
    assert_eq!(
        inbox_command(
            &host,
            json!({"id":3,"action":"association","checkout":client})
        ),
        "mr:7:41"
    );
    assert!(host.status_items()["reviews"].text.contains("!41"));
    repository_outage(&host, Some(503));
    let lost = inbox_command(&host, json!({"id":4,"action":"context","checkout":client}));
    assert!(lost["review"]["connectionError"].is_string());
    assert_eq!(host.status_items()["reviews"].text, "Codeup");
    assert!(!host.view_badges().contains_key("codeup"));
    assert!(!host.status_menu("reviews").iter().any(|item|matches!(item,openidea_plugin::StatusMenuEntry::Action{command,..} if command=="current-files")));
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

#[test]
fn git_popup_routes_both_branch_lookup_and_pending_to_the_captured_root() {
    let host = workspace();
    let data = inbox_command(&host, json!({"id":1,"action":"load"}));
    let server = &data["repositories"][1]["id"];
    assert_ne!(server, &data["checkout"]);
    let host = host.with_git_action_context(openidea_plugin::GitActionContext {
        repositories: vec!["/demo/server".into()],
        branch: None,
    });
    for (command, action) in [
        ("current-branch", "button"),
        ("pending", "scope"),
        ("new-mr", "button"),
    ] {
        Codeup
            .run_command(command, &host.invocation(), None)
            .unwrap();
        let event: Value = serde_json::from_str(&host.view_messages().last().unwrap().1).unwrap();
        assert_eq!(
            event,
            json!({"event":"command","action":action,"key":command,"checkout":server})
        );
    }
    let host = host.with_git_action_context(openidea_plugin::GitActionContext {
        repositories: vec![
            "/demo/server".into(),
            "/demo/client".into(),
            "/demo/vendor".into(),
        ],
        branch: None,
    });
    let before = host.view_messages().len();
    host.answer_next_prompt(None);
    Codeup
        .run_command("current-branch", &host.invocation(), None)
        .unwrap();
    assert_eq!(host.view_messages().len(), before);
    host.answer_next_prompt(Some(&["invalid-checkout"]));
    assert!(
        Codeup
            .run_command("current-branch", &host.invocation(), None)
            .is_err()
    );
    assert_eq!(host.view_messages().len(), before);
    host.answer_next_prompt(Some(&[server.as_str().unwrap()]));
    Codeup
        .run_command("pending", &host.invocation(), None)
        .unwrap();
    let event: Value = serde_json::from_str(&host.view_messages().last().unwrap().1).unwrap();
    assert_eq!(
        event,
        json!({"event":"command","action":"scope","key":"pending","checkout":server})
    );
    let host = host.with_git_action_context(openidea_plugin::GitActionContext {
        repositories: vec!["/demo/server".into(), "/demo/vendor".into()],
        branch: None,
    });
    Codeup
        .run_command("current-branch", &host.invocation(), None)
        .unwrap();
    let event: Value = serde_json::from_str(&host.view_messages().last().unwrap().1).unwrap();
    assert_eq!(
        event,
        json!({"event":"command","action":"button","key":"current-branch","checkout":server})
    );
}

#[test]
fn review_writes_invalidate_pending_branch_matches_and_badges() {
    let host = workspace();
    let initial = inbox_command(&host, json!({"id":1,"action":"load"}));
    let client = &initial["checkout"];
    let association = json!({"id":2,"action":"association","checkout":client});
    let check = json!({"id":3,"action":"check","key":null,"checkout":client});
    let before = host.requests().len();
    begin_inbox(&host, association.clone());
    begin_inbox(&host, check.clone());
    let late = host.finish_fetches();
    assert_eq!(host.requests().len(), before + 2);
    let api = Api::connect("sample/cart").unwrap();
    api.invalidate_reviews();
    Codeup.handle_events(&late, &host.invocation());
    assert!(!host.status_items()["reviews"].text.contains("!41"));
    assert!(!host.view_badges().contains_key("codeup"));
    let before = host.requests().len();
    assert_eq!(inbox_command(&host, association.clone()), "mr:7:41");
    assert!(host.requests().len() > before);
    assert!(inbox_command(&host, check)["snapshot"].is_object());
    api.invalidate_reviews();
    let before = host.requests().len();
    assert_eq!(inbox_command(&host, association), "mr:7:41");
    assert!(host.requests().len() > before);
}

#[test]
fn queued_reads_share_wakeups_and_finish_in_their_own_window() {
    use crate::reads::{Lane, Owner};
    use crate::view::inbox::PaneId;
    let host = web_inbox_host();
    let api = Api::connect("sample/cart").unwrap();
    let before = host.requests().len();
    let owners = [1, 2].map(|i| Owner::Inbox(PaneId::new(&host.invocation(), [i; 4]).unwrap()));
    for id in 0..24 {
        let api = api.clone();
        owners[(id % 2) as usize].start(Lane::Background(id), id, |io| async move {
            api.read_list(
                &io,
                &crate::model::ListQuery::opened(crate::model::Filter::All),
                1,
            )
            .await?;
            Ok(json!(id))
        });
    }
    let timers = host.timers().len();
    let started = host.requests().len() - before;
    for _ in 0..24 {
        finish_reads(&host);
        let pending = host.timers();
        if pending.is_empty() {
            break;
        }
        for (id, ms) in pending {
            if ms == 250
                && let Some(event) = host.fire_timer(&id)
            {
                Codeup.handle_events(&[event], &host.invocation());
            }
        }
    }
    for owner in owners {
        owner.cancel(&[]);
    }
    assert_eq!(started, 4);
    assert!(
        timers <= 6,
        "four active requests and two window queues used {timers} timers"
    );
    assert_eq!(host.requests().len() - before, 24);
    let mut seen = std::collections::HashSet::new();
    for (_, text) in host.view_messages() {
        let reply: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(reply["id"], reply["data"], "{reply}");
        let id = reply["id"].as_u64().unwrap();
        assert!(seen.insert(id));
        let window = [1 + id % 2; 4];
        assert_eq!(reply["window"], json!(window));
    }
    assert_eq!(seen.len(), 24);
    assert!(host.timers().is_empty());
}

#[test]
fn closing_one_of_three_loading_details_preserves_the_other_waiters() {
    let host = web_inbox_host();
    load_all_requests(&host);
    for row in ["mr:7:41", "mr:7:42"] {
        inbox_command(&host, json!({"id":3,"action":"select","key":row}));
    }
    inbox_command(
        &host,
        json!({"id":4,"action":"button","key":"openidea.choice.off.merged"}),
    );
    inbox_command(&host, json!({"id":5,"action":"select","key":"mr:7:39"}));
    let tabs: Vec<_> = host.web_tabs().into_keys().collect();
    assert_eq!(tabs.len(), 3);
    for (tab, key) in &tabs {
        editor_message(
            &host,
            tab,
            key,
            json!({"id":6,"action":"load","revision":0,"visible":true}),
        );
    }
    let before = host.tab_messages().len();
    host.on_fetch(|req| {
        let path = req
            .url
            .strip_prefix("https://openapi-rdc.aliyuncs.com/oapi/v1")
            .unwrap();
        let data = if path.ends_with("/comments/list") {
            json!([])
        } else {
            sample::response(path, None).unwrap()
        };
        Ok(HttpResponse {
            status: 200,
            headers: vec![],
            body: serde_json::to_vec(&data).unwrap(),
        })
    });
    for (tab, key) in &tabs {
        for (id, action) in ["fileTree", "drafts", "commits", "attachedLabels"]
            .into_iter()
            .enumerate()
        {
            let msg = json!({"id":id+7,"action":action,"revision":1});
            Codeup
                .handle(
                    tab,
                    ViewEvent::from_tab_message(key, msg.to_string()),
                    &host.invocation(),
                )
                .unwrap();
        }
    }
    let peak = host.timers().len();
    let (tab, closed) = &tabs[0];
    Codeup
        .handle(tab, ViewEvent::from_tab_closed(closed), &host.invocation())
        .unwrap();
    for _ in 0..16 {
        finish_reads(&host);
        let Some(timer) = host.timers().into_keys().find(|id| id.starts_with("wait-")) else {
            break;
        };
        Codeup.handle_events(&[host.fire_timer(&timer).unwrap()], &host.invocation());
    }
    let remaining = host.timers();
    for (tab, key) in &tabs[1..] {
        Codeup
            .handle(tab, ViewEvent::from_tab_closed(key), &host.invocation())
            .unwrap();
    }
    assert!(peak <= 5, "{peak}");
    assert!(remaining.is_empty(), "{remaining:?}");
    let messages = host.tab_messages();
    for (_, key, msg) in &messages[before..] {
        assert_ne!(key, closed);
        assert!(
            serde_json::from_str::<Value>(msg)
                .unwrap()
                .get("error")
                .is_none(),
            "{msg}"
        );
    }
    assert_eq!(messages.len() - before, 8);
}
