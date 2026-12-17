use super::*;
use crate::Codeup;
use openidea_plugin::views::{TabBadge, ViewEvent, Views};
use serde_json::{Value, json};

mod diff_review;

#[test]
fn file_status_uses_the_same_wire_names_in_overview_and_review() {
    for (flag, status) in [
        (None, "modified"),
        (Some("newFile"), "added"),
        (Some("deletedFile"), "deleted"),
        (Some("renamedFile"), "renamed"),
    ] {
        let mut input = json!({
            "newFile": false, "deletedFile": false, "renamedFile": false, "isBinary": false,
        });
        if let Some(key) = flag {
            input[key] = json!(true);
        }
        let change: Change = serde_json::from_value(input).unwrap();
        assert_eq!(json!(change.status()), status);
    }
}

fn web_inbox_host() -> MockHost {
    let (host, _) = wire();
    let host = host.with_capabilities(&[
        "secrets",
        "storage",
        "net:openapi-rdc.aliyuncs.com",
        "project.read",
        "vcs.read",
    ]);
    host.set_setting("repository", r#""7""#);
    host
}

fn inbox_command(host: &MockHost, mut message: Value) -> Value {
    message["window"] = json!([1, 2, 3, 4]);
    Codeup
        .handle(
            "codeup",
            ViewEvent::Message(message.to_string()),
            &host.invocation(),
        )
        .unwrap();
    let reply: Value = serde_json::from_str(&host.view_messages().last().unwrap().1).unwrap();
    assert!(reply.get("error").is_none(), "{reply}");
    reply["data"].clone()
}

#[test]
fn refresh_discards_the_old_inbox_when_the_repository_is_unlinked() {
    let host = web_inbox_host();
    host.set_project_root(Some("/demo"));
    inbox_command(&host, json!({"id":1, "action":"load"}));
    let all = inbox_command(&host, json!({"id":2, "action":"scope", "key":"all"}));
    assert!(
        all["review"]["rows"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["key"] == "mr:7:41")
    );
    host.set_setting("repository", r#""""#);
    host.set_vcs_remotes(&[("origin", "https://github.com/example/repo.git")]);
    let refreshed = inbox_command(&host, json!({"id":3, "action":"button", "key":"refresh"}));
    let rows = refreshed["review"]["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["key"], "no-repository");
    let requests = host.requests().len();
    inbox_command(&host, json!({"id":4, "action":"select", "key":"mr:7:41"}));
    assert!(host.web_tabs().is_empty());
    assert_eq!(host.requests().len(), requests);
}

#[test]
fn detail_reload_updates_only_the_renamed_tab() {
    let host = web_inbox_host();
    inbox_command(&host, json!({"id":1,"action":"load"}));
    inbox_command(&host, json!({"id":2,"action":"scope","key":"all"}));
    for key in ["mr:7:41", "mr:7:42"] {
        inbox_command(&host, json!({"id":3,"action":"select","key":key}));
    }
    let tabs = host.web_tabs();
    let (tab, key) = tabs.keys().find(|(_, key)| key.ends_with(":7:41")).unwrap();
    let load = |id: u32| {
        let text = json!({"action":"load","revision":0,"id":id}).to_string();
        let event = ViewEvent::Other {
            kind: "tab-message".into(),
            data: json!({"key":key,"text":text}).to_string(),
        };
        Codeup.handle(tab, event, &host.invocation()).unwrap();
        let reply: Value = serde_json::from_str(&host.tab_messages().last().unwrap().2).unwrap();
        assert!(reply["data"]["revision"].is_number(), "{reply}");
    };
    load(4);
    let initial = host.web_tab_updates();
    assert_eq!(initial.len(), 1);
    assert_eq!(initial[0].2.badge, Some(TabBadge::Warning));
    assert!(initial[0].2.title.is_none());
    host.on_fetch(|req| {
        let path = req
            .url
            .strip_prefix("https://openapi-rdc.aliyuncs.com/oapi/v1")
            .unwrap();
        let mut obj = sample::response(path, None).unwrap();
        if path.ends_with("/changeRequests/41") {
            obj["title"] = json!(format!("Edited\n{}", "改".repeat(60)));
        }
        Ok(HttpResponse {
            status: 200,
            headers: vec![],
            body: serde_json::to_vec(&obj).unwrap(),
        })
    });
    load(5);
    load(6);
    let updates = &host.web_tab_updates()[initial.len()..];
    assert_eq!(updates.len(), 1);
    assert_eq!((&updates[0].0, &updates[0].1), (tab, key));
    assert_eq!(
        updates[0].2.title,
        Some(format!("!41 · Edited {}", "改".repeat(45)))
    );
}

#[test]
fn unresolved_badges_follow_discussions_and_stay_scoped_to_their_tab() {
    let host = web_inbox_host();
    let inbox = |message| inbox_command(&host, message);
    inbox(json!({"id":1,"action":"load"}));
    inbox(json!({"id":2,"action":"scope","key":"all"}));
    let select = |key| inbox(json!({"id":3,"action":"select","key":key}));
    select("mr:7:41");
    select("mr:7:42");
    let tabs = host.web_tabs();
    let tab = |suffix: &str| tabs.keys().find(|(_, k)| k.ends_with(suffix)).unwrap();
    let first = tab(":41");
    let second = tab(":42");
    let send = |(id, key): &(String, String), request: Value| {
        let event = ViewEvent::from_tab_message(key, request.to_string());
        Codeup.handle(id, event, &host.invocation()).unwrap();
        let reply: Value = serde_json::from_str(&host.tab_messages().last().unwrap().2).unwrap();
        assert!(reply.get("error").is_none(), "{reply}");
        reply["data"].clone()
    };
    let load = |tab| send(tab, json!({"id":4,"action":"load","revision":0}));
    load(first);
    load(second);
    assert_eq!(host.web_tab_badge_texts()[first], "1");
    assert_eq!(host.web_tab_badge_texts()[second], "1");

    let resolved = std::cell::Cell::new(false);
    let count = std::cell::Cell::new(Some(12_345u64));
    with_current_user(&host, move |req| {
        let path = req
            .url
            .strip_prefix("https://openapi-rdc.aliyuncs.com/oapi/v1")
            .unwrap();
        let payload = || serde_json::from_slice::<Value>(req.body.as_ref().unwrap()).unwrap();
        let data = if path.ends_with("/comments/root") {
            assert_eq!(req.method, "PUT");
            resolved.set(payload()["resolved"].as_bool().unwrap());
            json!({"result":true})
        } else if path.ends_with("/comments/list") {
            let body = payload();
            if body["comment_type"] == "GLOBAL_COMMENT" && body["resolved"] == resolved.get() {
                json!([{"author":{"name":"Sam"},"comment_biz_id":"root","content":"Question","resolved":resolved.get()}])
            } else {
                json!([])
            }
        } else {
            let mut data = sample::response(path, None).unwrap();
            if path.ends_with("/changeRequests/41") {
                data["unResolvedCommentCount"] = json!(u64::from(!resolved.get()));
            } else if path.ends_with("/changeRequests/42") {
                data["unResolvedCommentCount"] = json!(count.take());
            }
            data
        };
        Ok(HttpResponse {
            status: 200,
            headers: vec![],
            body: serde_json::to_vec(&data).unwrap(),
        })
    });
    let comments = send(
        first,
        json!({"id":5,"action":"comments","revision":1,"unresolved":false}),
    );
    let review = |command: Value| {
        send(
            first,
            json!({"id":6,"action":"review","revision":comments["revision"],"command":command}),
        )
    };
    for (button, expected) in [("resolve", None), ("reopen", Some("1"))] {
        let tree = review(json!({"kind":"tree"}));
        let row = tree["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["key"].as_str().unwrap().starts_with("thread:"))
            .unwrap();
        let selected = review(json!({"kind":"select","key":row["key"]}));
        assert!(
            !selected["toolbar"]
                .as_array()
                .unwrap()
                .iter()
                .any(|b| b["id"] == "open-line")
        );
        review(json!({"kind":"button","id":button,"key":row["key"]}));
        assert_eq!(
            host.web_tab_badge_texts().get(first).map(String::as_str),
            expected
        );
        assert_eq!(host.web_tab_badge_texts()[second], "1");
    }
    select("mr:7:41");
    assert_eq!(host.web_tabs()[first].badge, Some(TabBadge::Warning));
    host.set_locale("zh-CN");
    load(second);
    assert_eq!(host.web_tab_badge_texts()[second], "99+");
    assert_eq!(
        host.web_tabs()[second].badge_tooltip.as_deref(),
        Some("待解决评论 12345")
    );
    load(second);
    assert_eq!(host.web_tabs()[second].badge, Some(TabBadge::None));
    assert!(!host.web_tab_badge_texts().contains_key(second));
    assert_eq!(host.web_tab_badge_texts()[first], "1");
}

#[test]
fn reopened_request_returns_once_to_the_matching_inbox_without_refresh() {
    let host = web_inbox_host();
    let inbox = |message| inbox_command(&host, message);
    inbox(json!({"id":1,"action":"load"}));
    inbox(json!({"id":2,"action":"scope","key":"all"}));
    inbox(json!({"id":3,"action":"select","key":"mr:7:41"}));
    let tabs = host.web_tabs();
    let (tab, key) = tabs.keys().next().unwrap();
    let reload = |status: &'static str, expected: usize| {
        host.on_fetch(move |req| {
            let path = req
                .url
                .strip_prefix("https://openapi-rdc.aliyuncs.com/oapi/v1")
                .unwrap();
            let mut data = sample::response(path, None).unwrap();
            if path.ends_with("/changeRequests/41") {
                data["status"] = json!(status);
            }
            Ok(HttpResponse {
                status: 200,
                headers: vec![],
                body: serde_json::to_vec(&data).unwrap(),
            })
        });
        let before = host.requests().len();
        let event = ViewEvent::from_tab_message(key, r#"{"action":"load","id":4,"revision":0}"#);
        Codeup.handle(tab, event, &host.invocation()).unwrap();
        let data: Value = serde_json::from_str(&host.view_messages().last().unwrap().1).unwrap();
        assert_eq!(data["event"], "updated");
        let review = &data["review"];
        let rows = review["rows"].as_array().unwrap();
        assert_eq!(
            rows.iter().filter(|row| row["key"] == "mr:7:41").count(),
            expected
        );
        let total = rows
            .iter()
            .filter(|row| row["key"].as_str().unwrap().starts_with("mr:"))
            .count();
        assert!(
            review["toolbar"]
                .as_array()
                .unwrap()
                .iter()
                .any(|b| b["label"] == format!("Open {total}"))
        );
        assert!(
            !host.requests()[before..]
                .iter()
                .any(|r| r.url.contains("/changeRequests?"))
        );
    };
    reload("CLOSED", 0);
    reload("UNDER_REVIEW", 1);
    reload("UNDER_REVIEW", 1);
    reload("CLOSED", 0);
    inbox(json!({"id":5,"action":"scope","key":"mine"}));
    reload("UNDER_REVIEW", 0);
}

#[test]
fn inbox_highlight_follows_visible_reviews_and_ignores_stale_tab_events() {
    let host = web_inbox_host();
    let inbox = |message| inbox_command(&host, message);
    inbox(json!({"id":1,"action":"load"}));
    inbox(json!({"id":2,"action":"scope","key":"all"}));
    for key in ["mr:7:41", "mr:7:42"] {
        let opened = inbox(json!({"id":3,"action":"select","key":key}));
        assert_eq!(opened["review"]["selected"], key);
    }
    let tabs = host.web_tabs();
    let tab = |number: &str| {
        tabs.keys()
            .find(|(_, key)| key.ends_with(number))
            .unwrap()
            .1
            .clone()
    };
    let first = tab(":41");
    let second = tab(":42");
    let event = |e| Codeup.handle("mr-detail", e, &host.invocation()).unwrap();
    let selection = || {
        let (view, msg) = host.view_messages().pop().unwrap();
        assert_eq!(view, "codeup");
        let data: Value = serde_json::from_str(&msg).unwrap();
        assert_eq!(data["event"], "selection");
        data["selected"].clone()
    };
    let before = host.requests().len();
    event(ViewEvent::from_tab_visibility(&first, true));
    assert_eq!(selection(), "mr:7:41");
    event(ViewEvent::from_tab_visibility(&second, true));
    event(ViewEvent::from_tab_visibility(&first, false));
    assert_eq!(selection(), "mr:7:42");
    event(ViewEvent::from_tab_visibility(&first, true));
    event(ViewEvent::from_tab_visibility(&second, true));
    assert_eq!(selection(), "mr:7:42");
    event(ViewEvent::from_tab_closed(&second));
    assert_eq!(selection(), "mr:7:41");
    event(ViewEvent::from_tab_visibility(&second, true));
    assert_eq!(selection(), "mr:7:41");
    assert_eq!(host.requests().len(), before);
    let filtered = inbox(json!({"id":4,"action":"scope","key":"mine"}));
    assert!(
        !filtered["review"]["rows"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["key"] == "mr:7:41")
    );
    let restored = inbox(json!({"id":5,"action":"scope","key":"all"}));
    assert_eq!(restored["review"]["selected"], "mr:7:41");
    event(ViewEvent::from_tab_visibility(&first, false));
    assert_eq!(selection(), Value::Null);
    event(ViewEvent::from_tab_visibility(&first, true));
    assert_eq!(selection(), "mr:7:41");
    event(ViewEvent::from_tab_closed(&first));
    assert_eq!(selection(), Value::Null);
    let refreshed = inbox(json!({"id":6,"action":"button","key":"refresh"}));
    assert!(refreshed["review"]["selected"].is_null());

    // A mounted tab may ask to load before its Rust session exists after a reload.
    let load = || ViewEvent::from_tab_message(&first, r#"{"id":7,"revision":0,"action":"load"}"#);
    event(load());
    let last_reply =
        || serde_json::from_str::<Value>(&host.tab_messages().last().unwrap().2).unwrap();
    assert!(last_reply()["error"].is_string());
    let reopened = inbox(json!({"id":8,"action":"select","key":"mr:7:41"}));
    assert_eq!(reopened["review"]["selected"], "mr:7:41");
    assert_eq!(last_reply()["event"], "reconnected");
    event(load());
    assert_eq!(last_reply()["data"]["revision"], 1);
    let messages = host.tab_messages().len();
    inbox(json!({"id":9,"action":"select","key":"mr:7:41"}));
    assert_eq!(host.tab_messages().len(), messages);
}

#[test]
fn submitted_search_preserves_filters_across_direct_navigation_and_clears() {
    let host = web_inbox_host();
    let inbox = |message| inbox_command(&host, message);
    inbox(json!({"id":1,"action":"load"}));
    inbox(json!({"id":2,"action":"scope","key":"all"}));
    let search = |text| inbox(json!({"id":3,"action":"search","key":text}));
    let result = search(" 金额 ");
    assert_eq!(result["review"]["search"], "金额");
    assert_eq!(result["review"]["rows"][0]["key"], "mr:7:42");
    let requests = host.requests().len();
    search("金额");
    assert_eq!(host.requests().len(), requests);
    let opened = search("!41");
    assert_eq!(opened["review"]["search"], "金额");
    assert_eq!(opened["review"]["selected"], "mr:7:41");
    assert_eq!(host.web_tabs().len(), 1);
    let cleared = search("  ");
    assert!(cleared["review"].get("search").is_none());
    assert_eq!(cleared["review"]["rows"].as_array().unwrap().len(), 2);
}

#[test]
fn web_inbox_to_revision_bound_review() {
    let host = web_inbox_host();
    let inbox = |message| inbox_command(&host, message);
    let data = inbox(json!({"id":1,"action":"load"}));
    assert_eq!(data["scopes"][0]["selected"], true);
    let data = inbox(json!({"id":2,"action":"scope","key":"all"}));
    let key = data["review"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["key"] == "mr:7:41")
        .unwrap()["key"]
        .clone();
    let picker = inbox(json!({"key":"kinds","action":"filter","id":3}));
    assert_eq!(picker["rows"].as_array().unwrap().len(), 2);
    inbox(json!({"id":9,"action":"apply","key":["UNDER_REVIEW"]}));
    inbox(json!({"id":10,"action":"scope","key":"mine"}));
    let restored = inbox(json!({"id":11,"action":"scope","key":"all"}));
    assert!(
        restored["review"]["toolbar"]
            .as_array()
            .unwrap()
            .iter()
            .any(|b| b["label"] == "Type: In review")
    );
    inbox(json!({"id":12,"action":"button","key":"reset"}));
    inbox(json!({"action":"select","key":key,"id":4}));
    let tabs = host.web_tabs();
    let (tab, key) = tabs.keys().next().unwrap();
    assert_eq!(tab, "mr-detail");
    let ask = |message: Value| {
        let event = ViewEvent::Other {
            kind: "tab-message".into(),
            data: json!({"key":key,"text":message.to_string()}).to_string(),
        };
        Codeup.handle(tab, event, &host.invocation()).unwrap();
        serde_json::from_str::<Value>(&host.tab_messages().last().unwrap().2).unwrap()
    };
    let loaded = ask(json!({"action":"load","revision":0,"id":5}));
    assert_eq!(loaded["data"]["revision"], 1, "{loaded}");
    let run = |revision, command: Value| {
        ask(json!({"action":"review","revision":revision,"command":command,"id":6}))
    };
    assert_eq!(
        run(1, json!({"kind":"native"})),
        json!({"id":6,"data":null})
    );
    assert_eq!(
        host.revealed_views().last().map(String::as_str),
        Some("changes")
    );
    let tree = run(1, json!({"kind":"tree"}));
    let file = tree["data"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["path"].is_string())
        .unwrap();
    let key = &file["key"];
    let preview = run(1, json!({"kind":"preview","key":key}));
    assert_eq!(preview["data"]["path"], file["path"], "{preview}");
    assert!(preview["data"]["hunks"].is_array());
    assert!(host.opened_diffs().is_empty());
    let open = json!({"kind":"open","key":key});
    assert!(run(1, open.clone()).get("error").is_none());
    assert!(host.opened_diffs().is_empty());
    let opened = host.opened_review_diffs();
    assert_eq!(opened.len(), 1);
    let (native, _, path, review) = &opened[0];
    assert_eq!(path.as_str(), file["path"].as_str().unwrap());
    assert!(review.can_comment);
    let name = file["path"].as_str().unwrap().rsplit('/').next().unwrap();
    assert_eq!(native.title, Some(format!("!41 · {name}")));
    assert_eq!(json!(native.left), preview["data"]["left"]);
    assert_eq!(json!(native.right), preview["data"]["right"]);
    assert_eq!(json!(native.left_label), preview["data"]["leftLabel"]);
    assert_eq!(json!(native.right_label), preview["data"]["rightLabel"]);
    assert!(run(0, open)["error"].is_string());
    assert!(run(1, json!({"kind":"preview","key":"unknown"}))["error"].is_string());
    assert_eq!(host.opened_review_diffs().len(), 1);
    let invalid = json!({"kind":"line","target":{"rowKey":key,"comparisonKey":key,"line":u32::MAX,"side":"right"}});
    assert!(run(1, invalid)["error"].is_string());
    let discussions = ask(json!({"id":8,"action":"comments","revision":1,"unresolved":false}));
    assert_eq!(discussions["data"]["revision"], 2, "{discussions}");
    assert!(run(1, json!({"kind":"native"}))["error"].is_string());
    let tree = run(2, json!({"kind":"tree"}));
    assert_eq!(tree["data"]["discussion"], true);
    let thread = tree["data"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["key"].as_str().unwrap().starts_with("thread:"))
        .unwrap();
    let selected = run(2, json!({"kind":"select","key":thread["key"]}));
    assert_eq!(selected["data"]["selected"], thread["key"]);
    assert!(!selected["data"]["transcript"].as_str().unwrap().is_empty());
    assert!(run(2, json!({"kind":"button","id":"resolve","key":"wrong"}))["error"].is_string());
    let inline = tree["data"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["path"] == "src/cart/price.ts")
        .unwrap();
    let jump = json!({"kind":"button","id":"open-line","key":inline["key"]});
    let selected = run(2, json!({"kind":"select","key":inline["key"]}));
    assert!(
        selected["data"]["toolbar"]
            .as_array()
            .unwrap()
            .iter()
            .any(|b| b["id"] == "open-line")
    );
    assert!(run(1, jump.clone())["error"].is_string());
    assert!(run(2, json!({"kind":"button","id":"open-line","key":"wrong"}))["error"].is_string());
    assert!(host.opened_diffs().is_empty());
    assert!(run(2, jump).get("error").is_none());
    assert_eq!(
        host.opened_diff_positions(),
        [(0, 1, openidea_plugin::ReviewSide::Right)]
    );
    assert_eq!(
        host.opened_diffs()[0].1.as_deref(),
        Some("src/cart/price.ts")
    );
    assert!(
        run(2, json!({"kind":"open","key":inline["key"]}))
            .get("error")
            .is_none()
    );
    assert_eq!(host.opened_review_diffs().len(), 2);
    host.set_setting("repository", r#""""#);
    let refreshes = host.refreshed_views().len();
    let unlinked = inbox(json!({"id":7,"action":"button","key":"refresh"}));
    assert_eq!(unlinked["review"]["rows"][0]["key"], "no-repository");
    assert!(
        host.refreshed_views()[refreshes..]
            .iter()
            .any(|view| view == "changes")
    );
    assert!(run(2, json!({"kind":"native"}))["error"].is_string());
}
