use super::*;
use crate::Codeup;
use openidea_plugin::Plugin;
use openidea_plugin::views::{TabBadge, ViewEvent, Views};
use serde_json::{Value, json};

mod clone;
mod diff_review;
mod workspace;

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
    host.set_vcs_remotes(&[("origin", "git@codeup.aliyun.com:sample/cart.git")]);
    host
}

fn begin_inbox(host: &MockHost, mut message: Value) {
    message["window"] = json!([1, 2, 3, 4]);
    Codeup
        .handle(
            "codeup",
            ViewEvent::Message(message.to_string()),
            &host.invocation(),
        )
        .unwrap();
}

fn finish_reads(host: &MockHost) {
    for _ in 0..64 {
        let events = host.finish_fetches();
        if events.is_empty() {
            return;
        }
        Codeup.handle_events(&events, &host.invocation());
    }
    panic!("reads did not finish");
}

pub(crate) fn inbox_command(host: &MockHost, message: Value) -> Value {
    let before = host.view_messages().len();
    let id = message["id"].clone();
    begin_inbox(host, message);
    finish_reads(host);
    let reply = host.view_messages()[before..]
        .iter()
        .map(|(_, s)| serde_json::from_str::<Value>(s).unwrap())
        .find(|reply| reply["id"] == id)
        .unwrap();
    assert_eq!(reply["window"], json!([1, 2, 3, 4]));
    assert!(reply.get("error").is_none(), "{reply}");
    reply["data"].clone()
}

#[test]
fn inbox_references_use_current_rows_without_opening_tabs_or_fetching_details() {
    let host = web_inbox_host();
    host.on_fetch(|req| {
        let path = req
            .url
            .strip_prefix("https://openapi-rdc.aliyuncs.com/oapi/v1")
            .unwrap();
        let mut response = sample::response(path, None).unwrap();
        if path.split('?').next().unwrap().ends_with("/changeRequests") {
            for row in response.as_array_mut().unwrap() {
                row["detailUrl"] =
                    json!("https://codeup.aliyun.com/team/demo/change/41?tab=files#L2");
            }
        }
        Ok(HttpResponse {
            status: 200,
            headers: vec![],
            body: serde_json::to_vec(&response).unwrap(),
        })
    });
    inbox_command(&host, json!({"id":1,"action":"load"}));
    let list = inbox_command(&host, json!({"id":2,"action":"scope","key":"all"}));
    let action = |row: &str, operation: &str| json!({"id":3,"action":"reference","resume":list["review"]["resume"],"key":{"row":row,"operation":operation}});
    let sent = host.requests().len();
    let rejected = |h: &MockHost, msg: Value| {
        begin_inbox(h, msg);
        let reply: Value = serde_json::from_str(&h.view_messages().last().unwrap().1).unwrap();
        assert!(reply["error"].is_string(), "{reply}");
    };
    rejected(&host, action("mr:7:41", "link"));
    assert_eq!(host.clipboard(), None);
    assert_eq!(
        host.notifications_with_actions().last().unwrap().actions[0].command,
        "permissions"
    );
    let host = host.with_capabilities(&[
        "secrets",
        "storage",
        "net:openapi-rdc.aliyuncs.com",
        "project.read",
        "vcs.read",
        "clipboard",
    ]);
    let url = "https://codeup.aliyun.com/team/demo/change/41";
    for (op, value) in [
        ("link", url),
        ("source", "feature/checkout"),
        ("target", "main"),
    ] {
        assert_eq!(inbox_command(&host, action("mr:7:41", op)), Value::Null);
        assert_eq!(host.clipboard().as_deref(), Some(value));
    }
    let mut stale = action("mr:7:41", "web");
    stale["resume"]["tag"] = json!("previous");
    rejected(&host, stale);
    rejected(&host, action("mr:8:41", "web"));
    rejected(&host, action("mr:7:42", "web"));
    assert!(host.opened_urls().is_empty());
    inbox_command(&host, action("mr:7:41", "web"));
    assert_eq!(host.opened_urls(), [url]);
    assert_eq!(host.requests().len(), sent);
    assert!(host.web_tabs().is_empty());
}

#[test]
fn refresh_discards_the_old_inbox_when_the_repository_is_unlinked() {
    let host = web_inbox_host();
    host.set_project_root(Some("/demo"));
    inbox_command(&host, json!({"id":1, "action":"load"}));
    let all = inbox_command(&host, json!({"id":2, "action":"scope", "key":"all"}));
    let row = all["review"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["key"] == "mr:7:41")
        .unwrap();
    assert_eq!(row["source"], "feature/checkout");
    assert_eq!(row["target"], "main");
    assert!(row["author"].is_string() && row["state"].is_string());
    assert!(row["detail"].as_str().unwrap().contains("Comments"));
    host.set_setting("repository", r#""sample/cart""#);
    host.set_vcs_remotes(&[("origin", "https://github.com/example/repo.git")]);
    let refreshed = inbox_command(&host, json!({"id":3, "action":"button", "key":"refresh"}));
    let rows = refreshed["review"]["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["key"], "no-repository");
    let toolbar = refreshed["review"]["toolbar"].as_array().unwrap();
    assert_eq!(toolbar.len(), 1);
    assert_eq!(toolbar[0]["id"], "refresh");
    let requests = host.requests().len();
    inbox_command(&host, json!({"id":4, "action":"select", "key":"mr:7:41"}));
    assert!(host.web_tabs().is_empty());
    assert_eq!(host.requests().len(), requests);
    host.set_vcs_remotes(&[("origin", "https://codeup.aliyun.com/sample/cart.git")]);
    let restored = inbox_command(&host, json!({"id":5,"action":"button","key":"refresh"}));
    assert!(
        restored["review"]["rows"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["key"] == "mr:7:41")
    );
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
        finish_reads(&host);
        let reply: Value = serde_json::from_str(&host.tab_messages().last().unwrap().2).unwrap();
        assert!(reply["data"]["revision"].is_number(), "{reply}");
    };
    load(4);
    let probe = |id: u32| {
        let reply: Value = serde_json::from_str(&host.tab_messages().last().unwrap().2).unwrap();
        let revision = &reply["data"]["revision"];
        let before = host.requests().len();
        let text = json!({"action":"probe","revision":revision,"id":id}).to_string();
        Codeup
            .handle(
                tab,
                ViewEvent::Other {
                    kind: "tab-message".into(),
                    data: json!({"key":key,"text":text}).to_string(),
                },
                &host.invocation(),
            )
            .unwrap();
        finish_reads(&host);
        assert_eq!(host.requests().len(), before + 1);
        let reply: Value = serde_json::from_str(&host.tab_messages().last().unwrap().2).unwrap();
        reply["data"].as_bool().unwrap()
    };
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
    assert!(probe(7));
    assert_eq!(host.web_tab_updates().len(), initial.len());
    load(5);
    assert!(!probe(8));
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
        finish_reads(&host);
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
    let replied = std::cell::Cell::new(false);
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
        } else if path.ends_with("/comments") {
            assert_eq!(req.method, "POST");
            assert_eq!(payload()["parent_comment_biz_id"], "root");
            assert!(!replied.replace(true));
            json!({"result":true})
        } else if path.ends_with("/comments/list") {
            let body = payload();
            if body["comment_type"] == "GLOBAL_COMMENT" && body["resolved"] == resolved.get() {
                let mut root = json!({"author":{"name":"Sam"},"comment_biz_id":"root","content":"Question","resolved":resolved.get(),
                    "related_patchset":{"patchSetBizId":"s2","versionNo":2}});
                if replied.get() {
                    root["child_comments_list"] =
                        json!([{"author":{"name":"Lin"},"content":"Checked"}]);
                }
                json!([root])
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
    assert_eq!(comments["revision"], 2);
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
        if button == "resolve" {
            let reply = review(json!({"kind":"reply","key":row["key"],"content":"Checked"}));
            assert_eq!(reply["selected"], row["key"]);
            assert!(reply["transcript"].as_str().unwrap().contains("Checked"));
        }
        let refreshed = review(json!({"kind":"button","id":button,"key":row["key"]}));
        assert!(refreshed["selected"].is_string(), "{refreshed}");
        assert_ne!(refreshed["selected"], row["key"]);
        let reverse = if button == "resolve" {
            "reopen"
        } else {
            "resolve"
        };
        assert!(
            refreshed["toolbar"]
                .as_array()
                .unwrap()
                .iter()
                .any(|b| b["id"] == reverse)
        );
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
        finish_reads(&host);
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
            review["states"]
                .as_array()
                .unwrap()
                .iter()
                .any(|tab| tab["label"] == "Open" && tab["count"] == total)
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
    let event = |e| {
        Codeup.handle("mr-detail", e, &host.invocation()).unwrap();
        finish_reads(&host);
    };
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
    let assert_revisit = |before: usize| {
        let posted = host.tab_messages();
        assert_eq!(posted.len(), before + 1);
        assert_eq!(posted[before].1, second);
        assert_eq!(posted[before].2, r#"{"event":"revisit"}"#);
    };
    let messages = host.tab_messages().len();
    Codeup.handle_events(&[window_focused()], &host.invocation());
    assert_revisit(messages);
    inbox(json!({"id":30,"action":"revisit"}));
    assert_revisit(messages + 1);
    let views = host.view_messages().len();
    Codeup.handle_events(
        &[
            window_focused(),
            openidea_plugin::Event::Other {
                kind: "settings-changed".into(),
                data: "{}".into(),
            },
        ],
        &host.invocation(),
    );
    assert_revisit(messages + 2);
    let posted = host.view_messages();
    assert_eq!(posted.len(), views + 1);
    assert_eq!(posted[views].1, r#"{"event":"contextChanged"}"#);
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
fn diffs_link_opens_files_and_reuses_the_same_tab_across_destinations() {
    let host = web_inbox_host();
    load_all_requests(&host);
    let url = "https://codeup.aliyun.com/sample/cart/change/41";
    let search = |text| inbox_command(&host, json!({"id":3,"action":"search","key":text}));
    let filtered = search("金额".to_owned());
    let opened = search(format!("{url}/diffs/?version=3#file"));
    assert_eq!(opened["review"]["search"], filtered["review"]["search"]);
    assert_eq!(opened["review"]["selected"], "mr:7:41");
    let (tab, key) = host.web_tabs().into_keys().next().unwrap();
    let load = editor_message(
        &host,
        &tab,
        &key,
        json!({"id":4,"revision":0,"action":"load"}),
    );
    assert_eq!(load["data"]["destination"], "files");
    for (suffix, page) in [("", "overview"), ("/diffs", "files")] {
        search(format!("{url}{suffix}"));
        assert_eq!(host.web_tabs().len(), 1);
        let (target, editor, raw) = host.tab_messages().pop().unwrap();
        assert_eq!((&target, &editor), (&tab, &key));
        assert_eq!(
            serde_json::from_str::<Value>(&raw).unwrap(),
            json!({"event":"navigate","page":page})
        );
    }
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
fn preload_requires_current_list_and_never_opens_a_tab_or_replays_a_write() {
    let host = web_inbox_host();
    inbox_command(&host, json!({"id":1,"action":"load"}));
    let data = inbox_command(&host, json!({"id":2,"action":"scope","key":"all"}));
    let list = data["review"]["listId"].as_u64().unwrap();
    let warm = |list| {
        inbox_command(
            &host,
            json!({"id":3,"action":"preload","key":{"list":list,"row":"mr:7:41"}}),
        )
    };
    let before = host.requests().len();
    warm(list + 1);
    assert_eq!(host.requests().len(), before);
    warm(list);
    warm(list);
    assert_eq!(host.requests().len(), before + 2);
    assert!(host.web_tabs().is_empty());
    inbox_command(&host, json!({"id":4,"action":"select","key":"mr:7:41"}));
    let (tab, key) = host.web_tabs().into_keys().next().unwrap();
    let opened = editor_message(
        &host,
        &tab,
        &key,
        json!({"id":5,"revision":0,"action":"load"}),
    );
    assert!(opened["data"]["overview"]["title"].is_string(), "{opened}");
    assert!(opened.get("timing").is_none());
    assert_eq!(host.requests().len(), before + 2);
    let refreshed = editor_message(
        &host,
        &tab,
        &key,
        json!({"id":6,"revision":1,"action":"load"}),
    );
    assert!(
        refreshed["data"]["overview"]["title"].is_string(),
        "{refreshed}"
    );
    assert!(refreshed.get("timing").is_none());
    assert_eq!(host.requests().len(), before + 4);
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
    let branches = inbox(json!({"key":"target","action":"filter","id":13}));
    assert_eq!(
        branches["rows"][0],
        json!({"name":"main","defaultBranch":true})
    );
    let matches = inbox(json!({"key":{"query":"fix/","page":1},"action":"lookup","id":14}));
    assert_eq!(matches["rows"][0]["name"], "fix/price-format");
    inbox(json!({"id":15,"action":"apply","key":["fix/price-format"]}));
    let selected = inbox(json!({"key":"target","action":"filter","id":16}));
    assert_eq!(selected["selected"][0]["name"], "fix/price-format");
    inbox(json!({"id":17,"action":"apply","key":[]}));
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
        finish_reads(&host);
        serde_json::from_str::<Value>(&host.tab_messages().last().unwrap().2).unwrap()
    };
    let loaded = ask(json!({"action":"load","revision":0,"id":5}));
    assert_eq!(loaded["data"]["revision"], 1, "{loaded}");
    assert!(ask(json!({"action":"fileTree","revision":1,"id":6}))["data"]["count"].is_number());
    let run = |revision, command: Value| {
        ask(json!({"action":"review","revision":revision,"command":command,"id":6}))
    };
    assert!(!host.revealed_views().iter().any(|v| v == "changes"));
    let tree = run(1, json!({"kind":"tree"}));
    let file = tree["data"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["path"].is_string())
        .unwrap();
    let key = &file["key"];
    let located = ask(json!({"id":7,"action":"files","locate":key,"revision":1}));
    assert_eq!(located["data"]["revision"], 1);
    assert_eq!(&run(1, json!({"kind":"tree"}))["data"]["selected"], key);
    let preview = run(1, json!({"kind":"preview","key":key}));
    assert_eq!(preview["data"]["path"], file["path"], "{preview}");
    assert!(preview["data"]["hunks"].is_array());
    let other = tree["data"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["path"].is_string() && &row["key"] != key)
        .unwrap();
    assert!(run(1, json!({"kind":"preview","key":other["key"]}))["data"]["hunks"].is_array());
    let reads = host.requests().len();
    assert_eq!(run(1, json!({"kind":"preview","key":key})), preview);
    assert_eq!(host.requests().len(), reads);
    assert!(host.opened_diffs().is_empty());
    let open = json!({"kind":"open","key":key});
    assert!(run(1, open.clone()).get("error").is_none());
    assert!(host.opened_diffs().is_empty());
    let opened = host.opened_review_diffs();
    assert_eq!(opened.len(), 1);
    let (native, comparison_key, path, review) = &opened[0];
    let prefix = located["data"]["comparisonPrefix"].as_str().unwrap();
    assert!(prefix.ends_with(":1:"));
    assert_eq!(comparison_key.strip_prefix(prefix), key.as_str());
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
    let invalid = json!({"kind":"line","publication":"publish","content":"Hello","target":{"rowKey":key,"comparisonKey":key,"line":u32::MAX,"side":"right"}});
    assert!(run(1, invalid)["error"].is_string());
    let discussions = ask(json!({"id":8,"action":"comments","revision":1,"unresolved":false}));
    assert_eq!(discussions["data"]["revision"], 2, "{discussions}");
    assert!(run(1, json!({"kind":"tree"}))["error"].is_string());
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
    assert!(run(2, json!({"kind":"reply","key":"wrong","content":"note"}))["error"].is_string());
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
        host.opened_review_diff_positions(),
        [(1, 1, openidea_plugin::ReviewSide::Right)]
    );
    assert_eq!(host.opened_review_diffs()[1].2, "src/cart/price.ts");
    assert!(
        run(2, json!({"kind":"open","key":inline["key"]}))
            .get("error")
            .is_none()
    );
    assert_eq!(host.opened_review_diffs().len(), 3);
    assert_eq!(
        host.opened_review_diff_positions().last(),
        Some(&(2, 1, openidea_plugin::ReviewSide::Right))
    );
    host.set_vcs_remotes(&[]);
    let refreshes = host.refreshed_views().len();
    let unlinked = inbox(json!({"id":7,"action":"button","key":"refresh"}));
    assert_eq!(unlinked["review"]["rows"][0]["key"], "no-repository");
    assert!(
        !host.refreshed_views()[refreshes..]
            .iter()
            .any(|view| view == "changes")
    );
}

#[test]
fn host_mount_routes_to_the_exact_tab_and_revision() {
    use crate::view::Target;
    assert_eq!(
        Target::from_tab("tab:mr-detail:3:session:7:41"),
        Some(Target::Detail("session:7:41".into(), 3))
    );
    assert_eq!(
        Target::from_tab("tab:create-mr:1:new"),
        Some(Target::Draft("new".into(), 1))
    );
    for invalid in [
        "changes",
        "tab:unknown:1:key",
        "tab:create-mr:0:key",
        "tab:mr-detail:1:",
        "tab:mr-detail:4294967296:k",
    ] {
        assert_eq!(Target::from_tab(invalid), None);
    }
}

#[test]
fn tools_commands_reach_the_same_inbox_and_reject_unknown_actions() {
    use openidea_plugin::Plugin;
    let host = web_inbox_host();
    inbox_command(&host, json!({"action":"load","id":1}));
    for key in ["pending", "mine", "all", "new-mr"] {
        Codeup.run_command(key, &host.invocation(), None).unwrap();
        let mut message: Value =
            serde_json::from_str(&host.view_messages().last().unwrap().1).unwrap();
        assert_eq!(message["event"], "command");
        assert_eq!(message["key"], key);
        message["id"] = json!(2);
        let data = inbox_command(&host, message);
        if key == "new-mr" {
            assert!(host.web_tabs().keys().any(|(tab, _)| tab == "create-mr"));
        } else {
            assert!(
                data["scopes"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|item| item["id"] == key && item["selected"] == true)
            );
        }
    }
    assert!(
        Codeup
            .run_command("invalid", &host.invocation(), None)
            .is_err()
    );
    assert_eq!(host.revealed_views(), ["codeup"; 4]);
}

#[test]
fn inbox_label_editor_requires_confirmation_and_keeps_the_created_label_selectable() {
    let host = web_inbox_host();
    inbox_command(&host, json!({"action":"load","id":1}));
    let picker = inbox_command(&host, json!({"action":"filter","key":"label","id":2}));
    assert_eq!(picker["colors"], json!(crate::api::LABEL_COLORS));
    let save = json!({"action":"saveLabel","id":3,"key":{
        "name":" Fix ", "description":"Repair", "color":"#006AD4"
    }});
    let before = host.requests().len();
    host.answer_next_prompt(None);
    assert!(inbox_command(&host, save.clone()).is_null());
    assert_eq!(host.requests().len(), before);
    with_current_user(&host, |req| {
        assert!(req.url.ends_with("/repositories/7/labels"));
        let body: Value = serde_json::from_slice(req.body.as_ref().unwrap()).unwrap();
        assert_eq!(
            body,
            json!({"label_name":"Fix","label_color":"#006AD4","label_description":"Repair"})
        );
        Ok(HttpResponse {
            status: 201,
            headers: vec![],
            body: br##"{"id":"fix","name":"Fix","color":"#006AD4","description":"Repair"}"##
                .to_vec(),
        })
    });
    host.answer_next_prompt(Some(&["yes"]));
    let saved = inbox_command(&host, save);
    assert_eq!(saved["id"], "fix");
    assert_eq!(saved["color"], "#006AD4");
    let requests = host.requests();
    assert_eq!(requests.len(), before + 2);
    assert!(requests[before].url.ends_with("/platform/user"));
    assert_eq!(requests[before + 1].method, "POST");
    with_current_user(&host, |_| {
        Ok(HttpResponse {
            status: 200,
            headers: vec![],
            body: b"[]".to_vec(),
        })
    });
    let result = inbox_command(&host, json!({"action":"apply","id":4,"key":["fix"]}));
    assert!(
        result["review"]["toolbar"]
            .as_array()
            .unwrap()
            .iter()
            .any(|b| b["label"] == "Label: Fix")
    );
}

#[test]
fn switching_inbox_scopes_keeps_pages_until_the_list_is_replaced() {
    check_scope_pages(false);
}

#[test]
fn preloaded_page_survives_scope_switch_until_refresh() {
    check_scope_pages(true);
}

fn check_scope_pages(preload: bool) {
    let host = web_inbox_host();
    let inbox = |message| inbox_command(&host, message);
    inbox(json!({"id":1, "action":"load"}));
    install_paged_list(&host);
    let first = inbox(json!({"id":2,"action":"scope","key":"all"}));
    let before = host.requests().len();
    if preload {
        inbox(json!({"id":23,"action":"preload","key":{"list":first["review"]["listId"]}}));
        assert_eq!(host.requests().len(), before + 1);
    }
    let more = inbox(json!({"id":3,"action":"button","key":"openidea.loadMore"}));
    assert_eq!(host.requests().len(), before + 1);
    assert_eq!(
        more["review"]["rows"].as_array().unwrap().last().unwrap()["key"],
        "mr:7:99"
    );
    let before = host.requests().len();
    inbox(json!({"id":4,"action":"scope","key":"mine"}));
    let back = inbox(json!({"id":5,"action":"scope","key":"all"}));
    assert_eq!(host.requests().len(), before);
    assert!(first["review"]["listId"].is_number());
    assert_eq!(back["review"]["listId"], first["review"]["listId"]);
    assert_eq!(back["review"]["rows"], more["review"]["rows"]);
    let refreshed = inbox(json!({"id":6,"action":"button","key":"refresh"}));
    assert_ne!(refreshed["review"]["listId"], first["review"]["listId"]);
    assert_eq!(refreshed["review"]["rows"], first["review"]["rows"]);
}

fn install_paged_list(host: &MockHost) {
    host.on_fetch(|req| {
        let path = req
            .url
            .strip_prefix("https://openapi-rdc.aliyuncs.com/oapi/v1")
            .unwrap();
        let mut data = sample::response(path, None).unwrap();
        let mut headers = vec![];
        if path.contains("/changeRequests?") {
            headers.push(("X-Total".into(), "21".into()));
            if path.contains("?page=2&") {
                data = json!([{
                    "localId":99,"sourceProjectId":7,"targetProjectId":7,"sourceBranch":"topic",
                    "targetBranch":"main","title":"Second page","status":"UNDER_REVIEW",
                    "detailUrl":"https://codeup.aliyun.com/",
                    "author":{"name":"Sam","userId":"sam"}
                }]);
            }
        }
        Ok(HttpResponse {
            status: 200,
            headers,
            body: serde_json::to_vec(&data).unwrap(),
        })
    });
}

#[test]
fn late_pagination_and_filter_reads_cannot_replace_a_write_refresh() {
    let host = web_inbox_host();
    let api = Api::connect("sample/cart").unwrap();
    let pane = crate::view::inbox::PaneId::new(&host.invocation(), [1, 2, 3, 4]).unwrap();
    inbox_command(&host, json!({"id":1,"action":"load"}));
    install_paged_list(&host);
    inbox_command(&host, json!({"id":2,"action":"scope","key":"all"}));
    let write = || {
        api.invalidate_reviews();
        pane.refresh_after_write(&api);
    };
    begin_inbox(
        &host,
        json!({"id":3,"action":"button","key":"openidea.loadMore"}),
    );
    let old = host.finish_fetches();
    assert_eq!(old.len(), 1);
    write();
    Codeup.handle_events(&old, &host.invocation());
    let last = || serde_json::from_str::<Value>(&host.view_messages().last().unwrap().1).unwrap();
    let review = &last()["data"]["review"];
    assert!(review["refreshTicket"].is_number());
    assert!(
        !review["rows"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["key"] == "mr:7:99")
    );
    begin_inbox(
        &host,
        json!({"id":4,"action":"button","key":"openidea.choice.off.merged"}),
    );
    let old = host.finish_fetches();
    assert_eq!(old.len(), 1);
    write();
    let start = host.requests().len();
    Codeup.handle_events(&old, &host.invocation());
    finish_reads(&host);
    assert_eq!(host.requests().len(), start + 1);
    assert_eq!(last()["data"]["review"]["states"][1]["selected"], true);
    inbox_command(
        &host,
        json!({"id":5,"action":"button","key":"openidea.choice.off.opened"}),
    );
    assert_eq!(host.requests().len(), start + 2);
}

#[test]
fn refreshing_a_scope_rechecks_saved_queries_without_losing_their_filters() {
    for manual in [true, false] {
        let host = web_inbox_host();
        let cmd = |message| inbox_command(&host, message);
        cmd(json!({"id":1, "action":"load"}));
        let filtered = cmd(json!({"id":2, "action":"search","key":"fix"}));
        let all = cmd(json!({"id":3, "action":"scope","key":"all"}));
        if manual {
            cmd(json!({"id":4,"action":"button","key":"refresh"}));
        } else {
            let revisit = cmd(json!({"id":4,"action":"revisit"}));
            let ticket = &revisit["review"]["refreshTicket"];
            assert!(ticket.is_number());
            let updated = cmd(json!({"id":5,"action":"revalidate","key":ticket}));
            assert_eq!(updated["review"]["listId"], all["review"]["listId"]);
        }
        let before = host.requests().len();
        let back = cmd(json!({"id":6,"action":"scope","key":"mine"}));
        assert_ne!(back["review"]["listId"], filtered["review"]["listId"]);
        assert_eq!(host.requests().len(), before + 1);
        assert!(host.requests().last().unwrap().url.contains("search=fix"));
    }
}

#[test]
fn status_tabs_share_fresh_totals_and_cache_each_page_until_refresh_or_search() {
    let host = web_inbox_host();
    let inbox = |message| inbox_command(&host, message);
    let button = |key: &str| inbox(json!({"id":2,"action":"button","key":key}))["review"].clone();
    let first = inbox(json!({"id":1,"action":"load"}));
    host.on_fetch(|req| {
        let path = req
            .url
            .strip_prefix("https://openapi-rdc.aliyuncs.com/oapi/v1")
            .unwrap();
        let mut data = sample::response(path, None).unwrap();
        let mut headers = vec![];
        if path.contains("/changeRequests?") {
            let total = if path.contains("state=merged") {
                21
            } else if path.contains("state=closed") {
                0
            } else {
                1
            };
            headers.push(("X-Total".into(), total.to_string()));
            if path.contains("?page=2&") {
                data = sample::response("/changeRequests?state=merged", None).unwrap();
                data[0]["localId"] = json!(99);
            }
        }
        Ok(HttpResponse {
            status: 200,
            headers,
            body: serde_json::to_vec(&data).unwrap(),
        })
    });
    let counts = inbox(json!({"action":"counts","id":3,"key":first["review"]["countTicket"]}));
    assert_eq!(counts["states"][1]["count"], 21);
    let before = host.requests().len();
    let merged = button("openidea.choice.off.merged");
    assert!(merged["countTicket"].is_null());
    assert_eq!(merged["states"][3]["count"], counts["states"][3]["count"]);
    let more = button("openidea.loadMore");
    assert_eq!(
        more["rows"].as_array().unwrap().last().unwrap()["key"],
        "mr:7:99"
    );
    assert_eq!(host.requests().len(), before + 2);
    let opened = button("openidea.choice.off.opened");
    assert_eq!(opened["listId"], first["review"]["listId"]);
    let back = button("openidea.choice.off.merged");
    assert_eq!(back["listId"], merged["listId"]);
    assert_eq!(back["rows"], more["rows"]);
    assert!(back["refreshTicket"].is_null() && back["countTicket"].is_null());
    assert!(inbox(json!({"action":"revalidate","id":4,"key":merged["listId"]})).is_null());
    assert_eq!(host.requests().len(), before + 2);
    let refreshed = button("refresh");
    assert_ne!(refreshed["listId"], merged["listId"]);
    assert!(refreshed["countTicket"].is_number());
    assert_ne!(
        button("openidea.choice.off.opened")["listId"],
        opened["listId"]
    );
    inbox(json!({"action":"search","id":5,"key":"fix"}));
    let filtered = button("openidea.choice.off.merged");
    assert_ne!(filtered["listId"], refreshed["listId"]);
    assert!(host.requests().last().unwrap().url.contains("search=fix"));
}

#[test]
fn switching_before_badges_finish_only_queries_the_missing_status() {
    let host = web_inbox_host();
    let opened = inbox_command(&host, json!({"id":1,"action":"load"}));
    let merged = inbox_command(
        &host,
        json!({"id":2,"action":"button","key":"openidea.choice.off.merged"}),
    );
    let before = host.requests().len();
    assert!(
        inbox_command(
            &host,
            json!({"id":3,"action":"counts","key":opened["review"]["countTicket"]})
        )
        .is_null()
    );
    let badges = inbox_command(
        &host,
        json!({"id":4,"action":"counts","key":merged["review"]["countTicket"]}),
    );
    assert_eq!(host.requests().len(), before + 1);
    assert!(host.requests().last().unwrap().url.contains("state=closed"));
    assert_eq!(badges["states"][2]["count"], 0);
}

#[test]
fn list_and_picker_ignore_replaced_requests_even_after_host_completion() {
    let host = web_inbox_host();
    load_all_requests(&host);
    let latest = || serde_json::from_str::<Value>(&host.view_messages().last().unwrap().1).unwrap();
    begin_inbox(
        &host,
        json!({"id":3,"action":"button","key":"openidea.choice.off.merged"}),
    );
    let late = host.finish_fetches();
    assert_eq!(late.len(), 1);
    let original = inbox_command(
        &host,
        json!({"id":4,"action":"button","key":"openidea.choice.off.opened"}),
    );
    assert_eq!(original["review"]["states"][0]["selected"], true);
    Codeup.handle_events(&late, &host.invocation());
    assert_eq!(latest()["id"], 4);
    begin_inbox(&host, json!({"id":5,"action":"filter","key":"target"}));
    let late = host.finish_fetches();
    assert_eq!(late.len(), 1);
    let members = inbox_command(&host, json!({"id":6,"action":"filter","key":"reviewer"}));
    assert!(members["rows"].is_array());
    Codeup.handle_events(&late, &host.invocation());
    assert_eq!(latest()["id"], 6);
    begin_inbox(
        &host,
        json!({"id":7,"action":"lookup","key":{"query":"alice","page":1}}),
    );
    let old = host.finish_fetches();
    assert_eq!(old.len(), 1);
    begin_inbox(
        &host,
        json!({"id":8,"action":"lookup","key":{"query":"alex","page":1}}),
    );
    Codeup.handle_events(&old, &host.invocation());
    assert_eq!(latest()["id"], 7);
    assert!(latest()["error"].is_string());
    finish_reads(&host);
    assert_eq!(latest()["id"], 8);
    assert!(latest()["data"]["rows"].is_array());
}

#[test]
fn deadline_expires_the_whole_restore_and_ignores_late_results() {
    let host = web_inbox_host();
    let before = host.view_messages().len();
    begin_inbox(&host, json!({"id":1,"action":"load"}));
    assert!(
        host.requests()
            .last()
            .unwrap()
            .url
            .ends_with("/platform/user")
    );
    let (deadline, ms) = host.timers().into_iter().next().unwrap();
    assert!(deadline.ends_with(":deadline") && (59_000..=60_000).contains(&ms));
    let first = host.finish_fetches();
    assert_eq!(first.len(), 1);
    Codeup.handle_events(&first, &host.invocation());
    assert_eq!(host.view_messages().len(), before);
    assert!(host.timers().contains_key(&deadline));
    let late = host.finish_fetches();
    assert_eq!(late.len(), 1);
    Codeup.handle_events(
        &[openidea_plugin::Event::Timer(deadline)],
        &host.invocation(),
    );
    assert!(host.timers().is_empty());
    let reply: Value = serde_json::from_str(&host.view_messages().last().unwrap().1).unwrap();
    assert_eq!(reply["id"], 1);
    assert!(reply["error"].is_string());
    Codeup.handle_events(&late, &host.invocation());
    assert_eq!(host.view_messages().len(), before + 1);
    assert!(inbox_command(&host, json!({"id":2,"action":"load"}))["review"]["rows"].is_array());
}

#[test]
fn default_branch_and_search_can_complete_in_reverse_order() {
    let host = web_inbox_host();
    load_all_requests(&host);
    inbox_command(&host, json!({"id":4,"action":"button","key":"new-mr"}));
    let (tab, key) = host.web_tabs().into_keys().next().unwrap();
    let start = |id, query: &str| {
        Codeup
            .handle(
                &tab,
                ViewEvent::from_tab_message(
                    &key,
                    json!({"id":id,"action":"branches","page":1,"query":query}).to_string(),
                ),
                &host.invocation(),
            )
            .unwrap();
        host.finish_fetches()
    };
    let before = host.tab_messages().len();
    let first = start(5, "");
    let search = start(6, "fix");
    assert_eq!((first.len(), search.len()), (1, 1));
    assert_eq!(host.tab_messages().len(), before);
    for (events, id, name) in [(search, 6, "fix/price-format"), (first, 5, "main")] {
        Codeup.handle_events(&events, &host.invocation());
        let reply: Value = serde_json::from_str(&host.tab_messages().last().unwrap().2).unwrap();
        assert_eq!(reply["id"], id);
        assert!(
            reply["data"]["rows"]
                .as_array()
                .unwrap()
                .iter()
                .any(|row| row["name"] == name)
        );
    }
    assert!(host.timers().is_empty());
}

#[test]
fn detail_history_and_labels_are_independent_and_late_commit_cannot_replace_refresh() {
    let host = web_inbox_host();
    load_all_requests(&host);
    inbox_command(&host, json!({"id":3,"action":"select","key":"mr:7:41"}));
    let (tab, key) = host.web_tabs().into_keys().next().unwrap();
    editor_message(
        &host,
        &tab,
        &key,
        json!({"id":4,"action":"load","revision":0}),
    );
    let start = |message: Value| {
        Codeup
            .handle(
                &tab,
                ViewEvent::from_tab_message(&key, message.to_string()),
                &host.invocation(),
            )
            .unwrap();
        host.finish_fetches()
    };
    let latest = || serde_json::from_str::<Value>(&host.tab_messages().last().unwrap().2).unwrap();
    let labels = start(json!({"id":5,"action":"attachedLabels","revision":1}));
    let history = start(json!({"id":6,"action":"commits","revision":1}));
    assert_eq!((labels.len(), history.len()), (1, 1));
    Codeup.handle_events(&history, &host.invocation());
    let sha = latest()["data"][0]["id"].clone();
    assert!(sha.is_string());
    Codeup.handle_events(&labels, &host.invocation());
    assert!(latest()["data"].is_array());
    let late = start(json!({"id":7,"action":"commit","revision":1,"sha":sha}));
    assert_eq!(late.len(), 1);
    let refreshed = editor_message(
        &host,
        &tab,
        &key,
        json!({"id":8,"action":"load","revision":1}),
    );
    assert_eq!(refreshed["data"]["revision"], 2);
    let count = host.tab_messages().len();
    Codeup.handle_events(&late, &host.invocation());
    assert_eq!(host.tab_messages().len(), count);
    assert!(host.timers().is_empty());
}

#[test]
fn a_queued_read_expires_without_issuing_a_request_or_leaking_a_retry() {
    let host = web_inbox_host();
    load_all_requests(&host);
    inbox_command(&host, json!({"id":3,"action":"select","key":"mr:7:41"}));
    let (tab, key) = host.web_tabs().into_keys().next().unwrap();
    editor_message(
        &host,
        &tab,
        &key,
        json!({"id":4,"action":"load","revision":0}),
    );
    let send = |id, action: &str| {
        Codeup
            .handle(
                &tab,
                ViewEvent::from_tab_message(
                    &key,
                    json!({"id":id,"action":action,"revision":1}).to_string(),
                ),
                &host.invocation(),
            )
            .unwrap()
    };
    send(5, "activity");
    let before = host.requests().len();
    send(6, "fileTree");
    let timer = host
        .timers()
        .into_keys()
        .find(|id| !id.ends_with(":deadline"))
        .unwrap();
    crate::reads::expire_queued_read(6);
    Codeup.handle_events(&[host.fire_timer(&timer).unwrap()], &host.invocation());
    assert!(!host.timers().contains_key(&timer));
    let reply: Value = serde_json::from_str(&host.tab_messages().last().unwrap().2).unwrap();
    assert_eq!(reply["id"], 6);
    assert!(reply["error"].is_string());
    finish_reads(&host);
    Codeup.handle_events(&[openidea_plugin::Event::Timer(timer)], &host.invocation());
    assert_eq!(host.requests().len(), before);
    assert!(host.timers().is_empty());
    assert!(host.tasks().iter().all(|task| task.ended));
}

#[test]
fn only_four_reads_run_at_a_time_and_waiting_work_resumes() {
    let host = web_inbox_host();
    load_all_requests(&host);
    inbox_command(&host, json!({"id":3,"action":"select","key":"mr:7:41"}));
    let (tab, key) = host.web_tabs().into_keys().next().unwrap();
    editor_message(
        &host,
        &tab,
        &key,
        json!({"id":4,"action":"load","revision":0}),
    );
    let send = |id, action: &str| {
        Codeup
            .handle(
                &tab,
                ViewEvent::from_tab_message(
                    &key,
                    json!({"id":id,"action":action,"revision":1}).to_string(),
                ),
                &host.invocation(),
            )
            .unwrap();
    };
    let before = host.requests().len();
    send(5, "activity");
    send(6, "fileTree");
    assert_eq!(host.requests().len(), before + 4);
    let timers = host.timers();
    assert_eq!(timers.len(), 2);
    assert_eq!(
        timers.keys().filter(|id| id.ends_with(":deadline")).count(),
        1
    );
    let (timer, delay) = timers
        .into_iter()
        .find(|(id, _)| !id.ends_with(":deadline"))
        .unwrap();
    assert!(delay >= 250);
    finish_reads(&host);
    Codeup.handle_events(&[openidea_plugin::Event::Timer(timer)], &host.invocation());
    assert_eq!(host.requests().len(), before + 5);
    finish_reads(&host);
    let reply: Value = serde_json::from_str(&host.tab_messages().last().unwrap().2).unwrap();
    assert_eq!(reply["id"], 6);
    assert!(reply["data"]["count"].is_number(), "{reply}");
    assert!(host.timers().is_empty());
}

#[test]
fn late_count_delivery_cannot_overwrite_a_new_scope_or_continue_after_cancel() {
    let host = web_inbox_host();
    let first = inbox_command(&host, json!({"action":"load","id":1}));
    let start = |id, list: &Value| {
        begin_inbox(
            &host,
            json!({"action":"counts","id":id,"key":list["review"]["countTicket"]}),
        )
    };
    let deliver =
        |events: &[openidea_plugin::Event]| Codeup.handle_events(events, &host.invocation());
    let before = host.view_messages().len();
    start(2, &first);
    assert_eq!(host.view_messages().len(), before);
    let late = host.finish_fetches();
    assert_eq!(late.len(), 1);
    let next = inbox_command(&host, json!({"action":"scope","key":"all","id":3}));
    let messages = host.view_messages();
    let stale: Value = serde_json::from_str(&messages[before].1).unwrap();
    assert_eq!(stale, json!({"id":2,"window":[1,2,3,4],"data":null}));
    start(4, &next);
    let sent = host.requests().len();
    deliver(&late);
    assert_eq!(host.view_messages().len(), messages.len());
    host.cancel_tasks();
    deliver(&host.finish_fetches());
    let reply: Value = serde_json::from_str(&host.view_messages().last().unwrap().1).unwrap();
    assert_eq!(reply["id"], 4);
    assert!(
        reply["data"]["status"]
            .as_str()
            .unwrap()
            .contains("Count cancelled"),
        "{reply}"
    );
    assert_eq!(host.requests().len(), sent);
    assert!(host.finish_fetches().is_empty());
}

#[test]
fn checks_only_reply_to_the_current_tab_revision() {
    let host = web_inbox_host();
    inbox_command(&host, json!({"id":1,"action":"load"}));
    inbox_command(&host, json!({"id":2,"action":"scope","key":"all"}));
    inbox_command(&host, json!({"id":3,"action":"select","key":"mr:7:41"}));
    let tabs = host.web_tabs();
    let (tab, key) = tabs.keys().find(|(_, k)| k.ends_with(":41")).unwrap();
    let send = |id, action: &str, revision| {
        let event = ViewEvent::from_tab_message(
            key,
            json!({"id":id,"action":action,"revision":revision}).to_string(),
        );
        Codeup.handle(tab, event, &host.invocation()).unwrap();
        if action == "load" {
            finish_reads(&host);
        }
    };
    let last = || serde_json::from_str::<Value>(&host.tab_messages().last().unwrap().2).unwrap();
    send(4, "load", 0);
    let before = host.tab_messages().len();
    send(5, "checks", 1);
    assert_eq!(host.tab_messages().len(), before);
    let late = host.finish_fetches();
    assert_eq!(late.len(), 1);
    send(6, "load", 1);
    assert_eq!(last()["data"]["revision"], 2);
    let cancelled: Value = serde_json::from_str(&host.tab_messages()[before].2).unwrap();
    assert_eq!(cancelled["id"], 5);
    assert!(cancelled["error"].is_string());
    host.on_fetch(|req| {
        assert!(req.url.contains("/ciCheckList?patchSetBizId="));
        Ok(HttpResponse {
            status: 200,
            headers: vec![],
            body: br#"{"itemCount":0,"status":"PASS","checkList":[],"commitStatuses":[]}"#.to_vec(),
        })
    });
    send(7, "checks", 2);
    Codeup.handle_events(&late, &host.invocation());
    assert_eq!(last()["id"], 6);
    Codeup.handle_events(&host.finish_fetches(), &host.invocation());
    let reply = last();
    assert_eq!(reply["id"], 7);
    assert!(
        reply["data"]["summary"]
            .as_str()
            .unwrap()
            .contains("No runs for this version")
    );
    assert_eq!(host.tab_messages().last().unwrap().1, *key);
}

#[test]
fn badge_requests_cannot_cross_scope_or_window() {
    let host = web_inbox_host();
    let first = inbox_command(&host, json!({"action":"load","id":1}));
    let ticket = first["review"]["countTicket"].as_u64().unwrap();
    let next = inbox_command(&host, json!({"action":"scope","key":"all","id":2}));
    let next_ticket = next["review"]["countTicket"].as_u64().unwrap();
    let before = host.requests().len();
    assert!(inbox_command(&host, json!({"action":"counts","id":3,"key":ticket})).is_null());
    let other = json!({"action":"counts","id":4,"key":next_ticket,"window":[4,3,2,1]});
    Codeup
        .handle(
            "codeup",
            ViewEvent::Message(other.to_string()),
            &host.invocation(),
        )
        .unwrap();
    assert_eq!(host.requests().len(), before);
    host.on_fetch(|req| {
        assert!(req.url.contains("perPage=1"));
        assert!(!req.url.contains("authorIds="));
        let total = if req.url.contains("state=merged") {
            "3"
        } else {
            assert!(req.url.contains("state=closed"));
            "4"
        };
        Ok(HttpResponse {
            status: 200,
            headers: vec![("X-Total".into(), total.into())],
            body: b"[]".to_vec(),
        })
    });
    let result = inbox_command(&host, json!({"action":"counts","id":5,"key":next_ticket}));
    let states = &result["states"];
    assert_eq!(states[0]["label"], "Open");
    assert_eq!(states[0]["count"], 2);
    assert_eq!(states[0]["selected"], true);
    assert_eq!(states[3]["label"], "All");
    assert_eq!(states[3]["count"], 9);
    assert_eq!(next["review"]["states"][0], states[0]);
    assert!(result.get("review").is_none());
    assert_eq!(host.requests().len(), before + 2);
}

fn editor_message(host: &MockHost, tab: &str, key: &str, request: Value) -> Value {
    let event = ViewEvent::from_tab_message(key, request.to_string());
    Codeup.handle(tab, event, &host.invocation()).unwrap();
    finish_reads(host);
    serde_json::from_str(&host.tab_messages().last().unwrap().2).unwrap()
}

fn load_all_requests(host: &MockHost) {
    inbox_command(host, json!({"id":1,"action":"load"}));
    inbox_command(host, json!({"id":2,"action":"scope","key":"all"}));
}

// Drop the Wasm-owned maps while keeping the host's mounted view and tab key.
fn release_sessions(host: &MockHost, key: &str) {
    Codeup
        .handle(
            "mr-detail",
            ViewEvent::from_tab_closed(key),
            &host.invocation(),
        )
        .unwrap();
    inbox_command(host, json!({"id":90,"action":"release"}));
}

#[test]
fn reclaimed_inbox_resumes_the_visible_query_and_first_click() {
    let host = web_inbox_host();
    load_all_requests(&host);
    let list = inbox_command(&host, json!({"id":3,"action":"search","key":"金额"}));
    let resume = &list["review"]["resume"];
    assert!(resume.is_object());
    inbox_command(&host, json!({"id":4,"action":"select","key":"mr:7:42"}));
    let (_, key) = host.web_tabs().into_keys().next().unwrap();
    release_sessions(&host, &key);
    let start = host.requests().len();
    assert!(inbox_command(&host, json!({"id":5,"action":"counts","key":3})).is_null());
    assert_eq!(host.requests().len(), start);
    let result = inbox_command(
        &host,
        json!({"id":6,"action":"select","key":"mr:7:42","resume":resume}),
    );
    assert_eq!(result["review"]["selected"], "mr:7:42");
    assert_eq!(result["review"]["search"], "金额");
    assert_eq!(result["review"]["rows"].as_array().unwrap().len(), 1);
    assert_eq!(result["scopes"][2]["selected"], true);
    assert_eq!(host.web_tabs().len(), 1);
    assert_eq!(host.web_tabs().keys().next().unwrap().1, key);
    let requests = host.requests();
    assert_eq!(
        requests[start..]
            .iter()
            .filter(|r| r.url.contains("/changeRequests?"))
            .count(),
        1
    );

    // The same repository in a different project must not inherit the old query or click.
    host.set_project_root(Some("/other"));
    let other = inbox_command(
        &host,
        json!({"id":7,"action":"select","key":"mr:7:42","resume":resume}),
    );
    assert!(other["review"]["selected"].is_null());
    assert!(other["review"]["search"].is_null());
    assert_eq!(host.web_tabs().len(), 1);
}

#[test]
fn replacement_review_frame_takes_the_first_navigation_once() {
    let host = web_inbox_host();
    load_all_requests(&host);
    inbox_command(&host, json!({"id":3,"action":"select","key":"mr:7:41"}));
    let (tab, key) = host.web_tabs().into_keys().next().unwrap();
    release_sessions(&host, &key);
    let before = host.requests().len();
    let send = |event| editor_message(&host, &tab, &key, event);
    let files = json!({"id":7,"action":"files","revision":6,"locate":"old-row","window":[1,2,3,4]});
    let mount = json!({"id":1,"action":"load","revision":0,"window":[1,2,3,4],"visible":true});
    assert_eq!(send(files.clone())["restore"], true);
    assert!(
        send(json!({"id":8,"action":"load","revision":6,"window":[1,2,3,4]}))["data"]["remount"]
            .is_null()
    );
    assert_eq!(
        send(mount.clone())["data"]["remount"],
        json!({"page":"files"})
    );
    assert!(send(mount.clone())["data"]["remount"].is_null());
    release_sessions(&host, &key);
    assert_eq!(send(files)["restore"], true);
    release_sessions(&host, &key);
    assert!(send(mount.clone())["data"]["remount"].is_null());
    release_sessions(&host, &key);
    let interrupted = send(json!({
        "id":9,"action":"comment","revision":3,"window":[1,2,3,4],
        "publication":"publish","patch":"s2","content":"review again"
    }));
    assert_eq!(interrupted["restore"], true);
    assert_eq!(
        send(mount)["data"]["remount"],
        json!({"interrupted":true,"draft":"review again","patch":"s2"})
    );
    assert!(host.requests()[before..].iter().all(|r| r.method == "GET"));
}

#[test]
fn reclaimed_tab_reconnects_before_the_inbox_without_replaying_a_write() {
    let host = web_inbox_host();
    load_all_requests(&host);
    let opened = inbox_command(&host, json!({"id":3,"action":"select","key":"mr:7:41"}));
    let (tab, key) = host.web_tabs().into_keys().next().unwrap();
    let load = json!({"id":4,"action":"load","revision":7,"window":[1,2,3,4],"visible":true});
    release_sessions(&host, &key);
    let before = host.requests().len();
    let stale = editor_message(
        &host,
        &tab,
        &key,
        json!({
            "id":5,"action":"comment","revision":7,"window":[1,2,3,4],"content":"do not publish","patch":"s2","publication":"publish"
        }),
    );
    assert_eq!(stale["restore"], true);
    assert_eq!(host.requests().len(), before);
    let restored = editor_message(&host, &tab, &key, load.clone());
    assert_eq!(restored["data"]["revision"], 8, "{restored}");
    assert_eq!(restored["data"]["overview"]["number"], "41");
    assert_eq!(
        host.requests()[before..]
            .iter()
            .filter(|r| r.url.ends_with("/changeRequests/41"))
            .count(),
        1
    );
    let wake: Value = serde_json::from_str(&host.view_messages().last().unwrap().1).unwrap();
    assert_eq!(wake, json!({"event":"restore","window":[1,2,3,4]}));
    let inbox = inbox_command(
        &host,
        json!({"id":6,"action":"load","resume":opened["review"]["resume"]}),
    );
    assert_eq!(inbox["review"]["selected"], "mr:7:41");
    let old = editor_message(
        &host,
        &tab,
        &key,
        json!({"id":7,"action":"files","revision":7}),
    );
    assert!(old["error"].is_string());
    let current = editor_message(
        &host,
        &tab,
        &key,
        json!({"id":8,"action":"files","revision":8}),
    );
    assert!(current["data"]["comparisonPrefix"].is_string());
    assert!(host.requests()[before..].iter().all(|r| r.method == "GET"));

    release_sessions(&host, &key);
    let before = host.requests().len();
    let mut wrong_window = load.clone();
    wrong_window["window"] = json!([1, 2, 3, 5]);
    assert!(editor_message(&host, &tab, &key, wrong_window)["error"].is_string());
    host.on_fetch(|req| {
        let data = match req.url.rsplit_once("/oapi/v1").unwrap().1 {
            "/platform/user" => json!({"id":"me","lastOrganization":"sample"}),
            "/codeup/organizations/sample/repositories/sample%2Forders" => json!({"id":8}),
            "/codeup/organizations/0123456789abcdef01234567/repositories/0123456789abcdef01234567%2Fcart" => json!({"id":7}),
            path => panic!("Unexpected request {path}"),
        };
        Ok(HttpResponse { status: 200, headers: vec![], body: data.to_string().into_bytes() })
    });
    host.set_vcs_remotes(&[("origin", "git@codeup.aliyun.com:sample/orders.git")]);
    assert!(editor_message(&host, &tab, &key, load.clone())["error"].is_string());
    host.set_vcs_remotes(&[(
        "origin",
        "git@codeup.aliyun.com:0123456789abcdef01234567/cart.git",
    )]);
    assert!(editor_message(&host, &tab, &key, load)["error"].is_string());
    assert!(
        host.requests()[before..]
            .iter()
            .any(|r| r.url.ends_with("/repositories/sample%2Forders"))
    );
    assert!(host.requests()[before..].iter().any(|r| r.url.ends_with(
        "/organizations/0123456789abcdef01234567/repositories/0123456789abcdef01234567%2Fcart"
    )));
    assert!(
        !host.requests()[before..]
            .iter()
            .any(|r| r.url.contains("/changeRequests/"))
    );
}

#[test]
fn timeline_only_copies_the_current_merge_result_without_loading_commits() {
    let host = web_inbox_host();
    load_all_requests(&host);
    inbox_command(&host, json!({"id":3,"action":"select","key":"mr:7:41"}));
    let (tab, key) = host.web_tabs().into_keys().next().unwrap();
    let host = host.with_capabilities(&["secrets", "net:openapi-rdc.aliyuncs.com", "clipboard"]);
    let sha = "d".repeat(40);
    let load = |status: &'static str, revision: String| {
        host.on_fetch(move |req| {
            let path = req
                .url
                .strip_prefix("https://openapi-rdc.aliyuncs.com/oapi/v1")
                .unwrap();
            let mut body = sample::response(path, None).unwrap();
            if path.ends_with("/changeRequests/41") {
                body["status"] = json!(status);
                body["mergedRevision"] = json!(revision);
                body["updateTime"] = json!("2026-10-07T15:00:00Z");
            }
            Ok(HttpResponse {
                status: 200,
                headers: vec![],
                body: serde_json::to_vec(&body).unwrap(),
            })
        });
        let reply = editor_message(
            &host,
            &tab,
            &key,
            json!({"id":4,"action":"load","revision":0}),
        );
        assert!(reply["data"]["revision"].is_number(), "{reply}");
        reply["data"].clone()
    };
    let copy = |page: &Value, sha: &str| {
        editor_message(
            &host,
            &tab,
            &key,
            json!({"id":5,"action":"copySha","revision":page["revision"],"sha":sha}),
        )
    };
    let merged = load("MERGED", sha.clone());
    assert_eq!(merged["overview"]["updatedAt"], "2026-10-07T15:00:00Z");
    assert_eq!(merged["overview"]["mergedRevision"], sha);
    let before = host.requests().len();
    assert!(copy(&merged, &"b".repeat(40))["error"].is_string());
    assert_eq!(host.clipboard(), None);
    assert!(copy(&merged, &sha).get("error").is_none());
    assert_eq!(host.clipboard(), Some(sha.clone()));
    assert_eq!(host.requests().len(), before);
    let closed = load("CLOSED", sha.clone());
    assert!(closed["overview"]["mergedRevision"].is_null());
    assert!(copy(&merged, &sha)["error"].is_string());
    assert!(copy(&closed, &sha)["error"].is_string());
    assert!(load("MERGED", "not a SHA".into())["overview"]["mergedRevision"].is_null());
}

#[test]
fn reopening_uses_the_complete_review_but_refresh_forces_both_reads() {
    let host = web_inbox_host();
    load_all_requests(&host);
    let open = || inbox_command(&host, json!({"id":3,"action":"select","key":"mr:7:41"}));
    open();
    let (tab, key) = host.web_tabs().into_keys().next().unwrap();
    let load = || {
        let reply = editor_message(
            &host,
            &tab,
            &key,
            json!({"id":4,"action":"load","revision":0}),
        );
        assert!(reply.get("error").is_none(), "{reply}");
        reply["data"]["overview"].clone()
    };
    let close = || {
        Codeup
            .handle(&tab, ViewEvent::from_tab_closed(&key), &host.invocation())
            .unwrap()
    };
    let start = host.requests().len();
    let first = load();
    assert!(first["versions"].as_array().unwrap().len() >= 2);
    assert_eq!(host.requests().len(), start + 2);
    close();
    open();
    assert_eq!(load(), first);
    assert_eq!(host.requests().len(), start + 2);
    assert_eq!(load(), first);
    assert_eq!(host.requests().len(), start + 4);
    close();
    inbox_command(&host, json!({"id":5,"action":"button","key":"refresh"}));
    let before = host.requests().len();
    open();
    assert_eq!(load(), first);
    assert_eq!(host.requests().len(), before + 2);
}

#[test]
fn direct_link_and_detail_do_not_cache_a_pre_write_response() {
    let host = web_inbox_host();
    let api = Api::connect("sample/cart").unwrap();
    load_all_requests(&host);
    let mr = api.request_reference("!41").unwrap().unwrap();
    begin_inbox(&host, json!({"id":3,"action":"search","key":"!41"}));
    let old = host.finish_fetches();
    assert_eq!(old.len(), 1);
    api.invalidate_reviews();
    Codeup.handle_events(&old, &host.invocation());
    assert!(host.web_tabs().is_empty());
    assert!(api.cached_review(&mr).is_none());
    finish_reads(&host);
    let (tab, key) = host.web_tabs().into_keys().next().unwrap();
    Codeup
        .handle(
            &tab,
            ViewEvent::from_tab_message(
                &key,
                json!({"id":4,"action":"load","revision":0}).to_string(),
            ),
            &host.invocation(),
        )
        .unwrap();
    let patches = host.finish_fetches();
    assert_eq!(patches.len(), 1);
    api.invalidate_reviews();
    let start = host.requests().len();
    Codeup.handle_events(&patches, &host.invocation());
    assert!(api.cached_review(&mr).is_none());
    finish_reads(&host);
    assert_eq!(host.requests().len(), start + 2);
    assert!(api.cached_review(&mr).unwrap().patches.is_some());
}

#[test]
fn direct_number_reuses_detail_and_a_failed_patch_read_is_not_cached() {
    let host = web_inbox_host();
    load_all_requests(&host);
    let start = host.requests().len();
    inbox_command(&host, json!({"id":3,"action":"search","key":"!41"}));
    let (tab, key) = host.web_tabs().into_keys().next().unwrap();
    let load = || {
        editor_message(
            &host,
            &tab,
            &key,
            json!({"id":4,"action":"load","revision":0}),
        )
    };
    let fail = std::cell::Cell::new(true);
    host.on_fetch(move |req| {
        let path = req
            .url
            .strip_prefix("https://openapi-rdc.aliyuncs.com/oapi/v1")
            .unwrap();
        let data = if path.ends_with("/diffs/patches") && fail.replace(false) {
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
    assert!(load()["error"].is_string());
    let reads = host.requests();
    assert_eq!(reads.len(), start + 2);
    assert!(reads[start].url.ends_with("/changeRequests/41"));
    assert!(reads[start + 1].url.ends_with("/41/diffs/patches"));
    assert!(load()["data"]["overview"]["versions"].is_array());
    assert_eq!(host.requests().len(), start + 4);
}

#[test]
fn oversized_change_tree_does_not_block_overview_or_commits() {
    let host = web_inbox_host();
    load_all_requests(&host);
    inbox_command(&host, json!({"id":3,"action":"select","key":"mr:7:41"}));
    let (tab, key) = host.web_tabs().into_keys().next().unwrap();
    let ask = |action, revision| {
        editor_message(
            &host,
            &tab,
            &key,
            json!({"id":4,"action":action,"revision":revision}),
        )
    };
    let fail = std::cell::Cell::new(true);
    with_current_user(&host, move |req| {
        let path = req
            .url
            .strip_prefix("https://openapi-rdc.aliyuncs.com/oapi/v1")
            .unwrap();
        if path.contains("/diffs/changeTree?") && fail.replace(false) {
            return Ok(HttpResponse {
                status: 413,
                headers: vec![],
                body: vec![],
            });
        }
        Ok(HttpResponse {
            status: 200,
            headers: vec![],
            body: serde_json::to_vec(&sample::response(path, None).unwrap()).unwrap(),
        })
    });
    let data = ask("load", 0);
    assert!(data["data"]["overview"]["title"].is_string(), "{data}");
    assert!(data["data"]["overview"]["tree"].is_null());
    assert!(
        ask("fileTree", 1)["error"]
            .as_str()
            .unwrap()
            .contains("HTTP 413")
    );
    let before = host.requests().len();
    let history = ask("commits", 1);
    assert!(history["data"].is_array(), "{history}");
    let after_history = host.requests().len();
    assert!(after_history > before);
    let retry = ask("fileTree", 1);
    assert!(host.requests().len() > after_history);
    assert!(retry["data"].get("aiLimit").is_none());
    assert!(retry["data"]["count"].as_u64().unwrap() > 0);
    let reads = host.requests().len();
    for (action, fetched) in [("fileTree", retry), ("commits", history)] {
        let cached = ask(action, 1);
        assert_eq!(cached, fetched);
    }
    assert_eq!(host.requests().len(), reads);
}

#[test]
fn embedded_reviews_are_isolated_and_reject_closed_or_stale_revisions() {
    let host = web_inbox_host();
    load_all_requests(&host);
    let select = |id| {
        inbox_command(
            &host,
            json!({"action":"select","id":4,"key":format!("mr:7:{id}")}),
        )
    };
    select(41);
    select(42);
    let tabs = host.web_tabs();
    let tab = |suffix: &str| {
        &tabs
            .keys()
            .find(|(_, key)| key.ends_with(suffix))
            .unwrap()
            .1
    };
    let first = tab(":41");
    let second = tab(":42");
    let ask = |key: &str, action, revision| {
        editor_message(
            &host,
            "mr-detail",
            key,
            json!({"id":1,"action":action,"revision":revision}),
        )
    };
    assert_eq!(ask(first, "load", 0)["data"]["revision"], 1);
    assert!(ask(first, "fileTree", 1)["data"]["count"].is_number());
    assert!(ask(first, "files", 1).get("error").is_none());
    assert_eq!(ask(second, "load", 0)["data"]["revision"], 1);
    assert!(ask(second, "fileTree", 1)["data"]["count"].is_number());
    Codeup
        .handle(
            "mr-detail",
            ViewEvent::from_tab_closed(first),
            &host.invocation(),
        )
        .unwrap();
    assert!(ask(first, "files", 1)["error"].is_string());
    assert!(ask(second, "files", 1).get("error").is_none());
    assert_eq!(ask(second, "load", 1)["data"]["revision"], 2);
    assert!(ask(second, "fileTree", 1)["error"].is_string());
    assert!(ask(second, "fileTree", 2)["data"]["count"].is_number());
    assert!(host.revealed_views().iter().all(|view| view != "changes"));
}

#[test]
fn creation_review_tracks_confirmed_branch_choices_and_current_revision() {
    let host = web_inbox_host();
    load_all_requests(&host);
    inbox_command(&host, json!({"id":4,"action":"button","key":"new-mr"}));
    let (_, key) = host.web_tabs().into_keys().next().unwrap();
    let ask = |value| editor_message(&host, "create-mr", &key, value);
    let source = "fix/price-format";
    let results = ask(json!({"id":5,"action":"branches","page":1,"query":""}));
    let select = |name: &str| {
        let branch = results["data"]["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["name"] == name)
            .unwrap();
        ask(json!({"id":6,"action":"selectBranch","name":name,"sha":branch["commit"]["id"]}))
    };
    for name in ["main", source] {
        let picked = select(name);
        assert!(picked.get("error").is_none(), "{picked}");
    }
    let duplicate = ask(json!({"id":14,"action":"checkDuplicate","source":source,"target":"main"}));
    assert_eq!(duplicate["data"]["existing"]["number"], 42, "{duplicate}");
    let existing =
        json!({"id":15,"action":"openExisting","number":42,"source":source,"target":"main"});
    assert!(ask(existing.clone()).get("error").is_none());
    assert_eq!(host.web_tabs().len(), 2);
    assert!(select(source).get("error").is_none());
    assert!(ask(existing).get("error").is_some());
    let pending=ViewEvent::from_tab_message(&key,json!({"id":20,"action":"compare","source":source,"target":"main","list":"files","offset":0}).to_string());
    Codeup
        .handle("create-mr", pending, &host.invocation())
        .unwrap();
    let late = host.finish_fetches();
    assert_eq!(late.len(), 1);
    assert!(select("main").get("error").is_none());
    Codeup.handle_events(&late, &host.invocation());
    assert!(crate::creation::with_draft(&key, 1, |_| ()).is_none());
    let compare = ask(
        json!({"id":7,"action":"compare","source":source,"target":"main","list":"files","offset":0}),
    );
    assert_eq!(compare["data"]["revision"], 1, "{compare}");
    let ready = |revision| crate::creation::with_draft(&key, revision, |_| ()).is_some();
    assert!(ready(1));
    assert!(!ready(2));
    let search = ask(json!({"id":10,"action":"branches","page":1,"query":"main"}));
    assert!(search.get("error").is_none(), "{search}");
    for name in ["main", "unknown"] {
        let invalid = ask(json!({"id":10,"action":"selectBranch","name":name,"sha":"not-a-tip"}));
        assert!(invalid.get("error").is_some());
    }
    assert!(ready(1));
    let preview = json!({"id":21,"action":"previewCommit","source":source,"target":"main","sha":sample::SAMPLE_HEAD});
    Codeup
        .handle(
            "create-mr",
            ViewEvent::from_tab_message(&key, preview.to_string()),
            &host.invocation(),
        )
        .unwrap();
    let late = host.finish_fetches();
    assert_eq!(late.len(), 1);
    assert!(select("main").get("error").is_none());
    let count = host.tab_messages().len();
    Codeup.handle_events(&late, &host.invocation());
    assert_eq!(host.tab_messages().len(), count);
    assert!(host.timers().is_empty());
    assert!(!ready(1));
    let again = ask(
        json!({"id":12,"action":"compare","source":source,"target":"main","list":"files","offset":0}),
    );
    assert_eq!(again["data"]["revision"], 2);
    assert!(ready(2));
    Codeup
        .handle(
            "create-mr",
            ViewEvent::from_tab_closed(&key),
            &host.invocation(),
        )
        .unwrap();
    assert!(!ready(2));
}

#[test]
fn discussion_progress_survives_calls_and_stops_on_cancel_refresh_and_close() {
    use openidea_plugin::Plugin;
    let host = web_inbox_host();
    load_all_requests(&host);
    inbox_command(&host, json!({"id":3,"action":"select","key":"mr:7:41"}));
    let (tab, key) = host.web_tabs().into_keys().next().unwrap();
    let send = |id, action: &str, revision| {
        let event = ViewEvent::from_tab_message(
            &key,
            json!({"id":id,"action":action,"revision":revision}).to_string(),
        );
        Codeup.handle(&tab, event, &host.invocation()).unwrap();
    };
    let last = || serde_json::from_str::<Value>(&host.tab_messages().last().unwrap().2).unwrap();
    send(4, "load", 0);
    let first = host.finish_fetches();
    assert_eq!(first.len(), 2);
    Codeup.handle_events(&first, &host.invocation());
    assert_eq!(last()["data"]["revision"], 1);
    let before = host.requests().len();
    send(5, "activity", 1);
    assert_eq!(last()["id"], 4);
    assert_eq!(
        host.requests()[before..]
            .iter()
            .map(|req| &req.body)
            .collect::<std::collections::HashSet<_>>()
            .len(),
        4
    );
    assert!(!host.tasks().last().unwrap().ended);
    host.cancel_tasks();
    finish_reads(&host);
    assert!(last()["error"].is_string());
    assert!(host.tasks().last().unwrap().ended);
    send(6, "activity", 1);
    let late = host.finish_fetches();
    send(7, "activity", 1);
    Codeup.handle_events(&late, &host.invocation());
    assert_eq!(last()["id"], 6);
    assert!(last()["error"].is_string());
    finish_reads(&host);
    assert_eq!(last()["data"].as_array().unwrap().len(), 2);
    let progress = host.tasks().pop().unwrap();
    assert!(progress.ended);
    assert_eq!(
        progress.reports,
        [
            (1, Some(4), None),
            (2, Some(4), None),
            (3, Some(4), None),
            (4, Some(4), None)
        ]
    );
    send(8, "activity", 1);
    let cancelled = host.tasks().pop().unwrap().detached_id.unwrap();
    Codeup.handle_events(
        &[openidea_plugin::Event::Other {
            kind: "task-cancelled".into(),
            data: json!(cancelled).to_string(),
        }],
        &host.invocation(),
    );
    assert!(host.tasks().last().unwrap().ended);
    assert!(host.finish_fetches().is_empty());
    send(9, "activity", 1);
    send(10, "files", 1);
    finish_reads(&host);
    assert_eq!(last()["data"]["revision"], 1);
    assert!(host.tasks().last().unwrap().ended);
    send(11, "activity", 1);
    send(12, "load", 1);
    finish_reads(&host);
    assert_eq!(last()["data"]["revision"], 2);
    assert!(host.tasks().last().unwrap().ended);
    send(13, "activity", 2);
    Codeup
        .handle(&tab, ViewEvent::from_tab_closed(&key), &host.invocation())
        .unwrap();
    assert!(host.tasks().iter().all(|task| task.ended));
    assert!(host.finish_fetches().is_empty());
}

fn branch_host(roots: &[&str], name: &str, remote: bool) -> MockHost {
    use openidea_plugin::{GitActionBranch, GitActionContext, RepositoryInfo};
    let host = web_inbox_host().with_git_action_context(GitActionContext {
        repositories: roots.iter().map(|s| s.to_string()).collect(),
        branch: Some(GitActionBranch {
            name: name.into(),
            full_ref: format!("refs/{}/{name}", if remote { "remotes" } else { "heads" }),
            remote,
        }),
    });
    host.set_project_root(Some("/demo"));
    host.set_vcs_repositories(vec![RepositoryInfo {
        root: "/demo".into(),
        ..Default::default()
    }]);
    host.set_vcs_remotes(&[("team/upstream", "git@codeup.aliyun.com:sample/cart.git")]);
    host
}

#[test]
fn git_branch_preselects_an_exact_source_and_preserves_the_plain_draft() {
    use openidea_plugin::Plugin;
    for (name, remote) in [
        ("fix/price-format", false),
        ("team/upstream/fix/price-format", true),
    ] {
        let host = branch_host(&["/demo"], name, remote);
        Codeup
            .run_command("new-mr", &host.invocation(), None)
            .unwrap();
        let mut cmd: Value = serde_json::from_str(&host.view_messages().last().unwrap().1).unwrap();
        assert_eq!(cmd["action"], "fromBranch");
        inbox_command(&host, json!({"id":1,"action":"load"}));
        inbox_command(&host, json!({"id":2,"action":"button","key":"new-mr"}));
        cmd["id"] = json!(3);
        inbox_command(&host, cmd.clone());
        inbox_command(&host, cmd);
        let tabs = host.web_tabs();
        assert_eq!(tabs.len(), 2);
        let ((_, key), _) = tabs
            .iter()
            .find(|(_, tab)| {
                let params: Value = serde_json::from_str(tab.params.as_ref().unwrap()).unwrap();
                params["source"]["name"] == "fix/price-format"
            })
            .unwrap();
        assert!(
            host.requests()
                .iter()
                .any(|req| req.url.ends_with("/branches/fix%2Fprice-format"))
        );
        editor_message(
            &host,
            "create-mr",
            key,
            json!({"id":4,"action":"branches","page":1,"query":"main"}),
        );
        let result = editor_message(
            &host,
            "create-mr",
            key,
            json!({"id":5,"action":"compare","source":"fix/price-format","target":"main","list":"files","offset":0}),
        );
        assert_eq!(result["data"]["revision"], 1, "{result}");
    }
}

#[test]
fn git_branch_rejects_ambiguous_or_unrelated_repositories() {
    use openidea_plugin::Plugin;
    for roots in [vec!["/demo", "/other"], vec!["/other"]] {
        let host = branch_host(&roots, "feature/checkout", false);
        assert!(
            Codeup
                .run_command("new-mr", &host.invocation(), None)
                .is_err()
        );
        assert!(host.view_messages().is_empty());
    }
    let (host, api) = wire();
    let remotes = [
        (
            "team".into(),
            "git@codeup.aliyun.com:sample/cart.git".into(),
        ),
        (
            "team/fork".into(),
            "git@codeup.aliyun.com:sample/other.git".into(),
        ),
    ];
    assert!(
        api.selected_branch(&remotes, "team/fork/main", true)
            .is_err()
    );
    assert!(api.selected_branch(&remotes, "other/main", true).is_err());
    assert!(api.selected_branch(&remotes[1..], "main", false).is_err());
    assert!(
        !host
            .requests()
            .iter()
            .any(|req| req.url.contains("/branches/"))
    );
}

#[test]
fn git_branch_requires_a_published_exact_match() {
    for status in [404, 200] {
        let (host, api) = wire();
        host.on_fetch(move |req| {
            let (status, body) = if req.url.ends_with("/repositories/7") {
                (
                    200,
                    json!({"id":7,"webUrl":"https://codeup.aliyun.com/sample/cart"}),
                )
            } else {
                assert!(req.url.ends_with("/branches/feature%2Fnew"));
                (status, json!({"name":"feature/newer"}))
            };
            Ok(HttpResponse {
                status,
                headers: vec![],
                body: serde_json::to_vec(&body).unwrap(),
            })
        });
        let remotes = [(
            "origin".into(),
            "git@codeup.aliyun.com:sample/cart.git".into(),
        )];
        assert!(api.selected_branch(&remotes, "feature/new", false).is_err());
    }
}

#[test]
fn local_form_survives_tab_close_and_only_restores_offered_choices() {
    let host = web_inbox_host();
    load_all_requests(&host);
    let open = || {
        inbox_command(&host, json!({"id":4,"action":"button","key":"new-mr"}));
        host.web_tabs().into_keys().next().unwrap()
    };
    let (tab, key) = open();
    let ask = |value| editor_message(&host, &tab, &key, value);
    assert!(ask(json!({"id":5,"action":"localForm"}))["data"].is_null());
    let mut form = json!({"source":"fix/price-format","target":"main","title":"Work","description":"**body**",
        "reviewers":[{"id":"not-offered","name":"A"}],"labels":[],"items":[]});
    assert!(
        ask(json!({"id":6,"action":"saveForm","form":form}))
            .get("error")
            .is_some()
    );
    form["reviewers"] = json!([]);
    assert!(
        ask(json!({"id":7,"action":"saveForm","form":form}))
            .get("error")
            .is_none()
    );
    Codeup
        .handle(&tab, ViewEvent::from_tab_closed(&key), &host.invocation())
        .unwrap();
    assert_eq!(
        ask(json!({"id":71,"action":"localForm"})),
        json!({"id":71,"data":{"expired":true}})
    );
    assert!(ask(json!({"id":72,"action":"saveForm","form":null}))["error"].is_string());
    let (tab, key) = open();
    let ask = |value| editor_message(&host, &tab, &key, value);
    assert_eq!(ask(json!({"id":8,"action":"localForm"}))["data"], form);
    assert!(
        ask(json!({"id":9,"action":"saveForm","form":null}))
            .get("error")
            .is_none()
    );
    assert!(ask(json!({"id":10,"action":"localForm"}))["data"].is_null());
}

#[test]
fn reading_is_local_and_rejects_stale_file_keys() {
    let host = web_inbox_host();
    load_all_requests(&host);
    inbox_command(&host, json!({"id":3,"action":"select","key":"mr:7:41"}));
    let (tab, key) = host.web_tabs().into_keys().next().unwrap();
    let ask = |value| editor_message(&host, &tab, &key, value);
    let initial = ask(json!({"id":4,"action":"load","revision":0}));
    let tree = ask(json!({"id":5,"action":"fileTree","revision":1}));
    let file = tree["data"]["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row.get("file").is_some())
        .unwrap()["key"]
        .clone();
    let save = |update| ask(json!({"id":6,"action":"saveReading","revision":1,"update":update}));
    let before = host.requests().len();
    assert!(
        save(json!({"kind":"mark","key":"other","read":true}))
            .get("error")
            .is_some()
    );
    assert!(
        save(json!({"kind":"mark","key":file,"read":true}))
            .get("error")
            .is_none()
    );
    assert!(save(json!({"kind":"checkpoint"})).get("error").is_none());
    let layout =
        json!({"width":305,"tree":true,"info":false,"filter":"unread","activity":"compact"});
    assert!(
        save(json!({"kind":"layout","layout":layout}))
            .get("error")
            .is_none()
    );
    assert_eq!(host.requests().len(), before);
    let next = ask(json!({"id":7,"action":"load","revision":1}));
    assert_eq!(
        next["data"]["overview"]["reading"]["baseline"],
        initial["data"]["overview"]["right"]
    );
    assert_eq!(next["data"]["overview"]["reading"]["layout"], layout);
    let tree = ask(json!({"id":8,"action":"fileTree","revision":2}));
    assert_eq!(tree["data"]["read"], json!([file]));
    assert!(
        save(json!({"kind":"mark","key":file,"read":false}))
            .get("error")
            .is_some()
    );
}

#[test]
fn native_search_and_split_are_project_scoped_and_do_not_fetch_on_typing() {
    use openidea_plugin::{
        search::{SearchProvider, SearchTarget},
        views::TabPlacement,
    };
    let host = web_inbox_host();
    host.on_fetch(|req| {
        let path = req
            .url
            .strip_prefix("https://openapi-rdc.aliyuncs.com/oapi/v1")
            .unwrap();
        let mut data = sample::response(path, None).unwrap();
        if let Some(rows) = data.as_array_mut() {
            for row in rows {
                row["detailUrl"] = json!(format!(
                    "https://codeup.aliyun.com/sample/cart/change/{}",
                    row["localId"]
                ));
            }
        }
        Ok(HttpResponse {
            status: 200,
            headers: vec![],
            body: data.to_string().into_bytes(),
        })
    });
    let ctx = host.invocation();
    inbox_command(&host, json!({"id":1,"action":"load"}));
    inbox_command(&host, json!({"id":2,"action":"scope","key":"all"}));
    let before = host.requests().len();
    let results = Codeup.search("requests", "金额", 5, &ctx).unwrap();
    assert_eq!(results.items[0].id, "!42");
    let url = "https://codeup.aliyun.com/sample/cart/change/41/diffs";
    let files = Codeup
        .search("requests", &format!("{url}?v=2#path"), 1, &ctx)
        .unwrap();
    let SearchTarget::Command { id, arg } = &files.items[0].target else {
        panic!()
    };
    Codeup.run_command(id, &ctx, arg.as_deref()).unwrap();
    let msg: Value = serde_json::from_str(&host.view_messages().last().unwrap().1).unwrap();
    assert_eq!(msg["key"], url);
    let direct = Codeup.search("requests", "#41", 1, &ctx).unwrap();
    let SearchTarget::Command { id, arg } = &direct.items[0].target else {
        panic!()
    };
    Codeup.run_command(id, &ctx, arg.as_deref()).unwrap();
    let msg: Value = serde_json::from_str(&host.view_messages().last().unwrap().1).unwrap();
    assert_eq!(
        msg,
        json!({"event":"command","action":"search","key":"!41"})
    );
    assert_eq!(host.requests().len(), before);
    inbox_command(&host, json!({"id":3,"action":"beside","key":"mr:7:41"}));
    let tabs = host.web_tabs();
    let tab = tabs.values().next().unwrap();
    assert_eq!(tab.placement, TabPlacement::BesideRight);
    host.set_vcs_remotes(&[("origin", "git@codeup.aliyun.com:other/team.git")]);
    assert!(Codeup.run_command(id, &ctx, arg.as_deref()).is_err());
    assert!(
        Codeup
            .search("requests", "金额", 5, &ctx)
            .unwrap()
            .items
            .is_empty()
    );
}

#[test]
fn codeup_routes_only_the_active_repository_and_git_links_use_full_revisions() {
    use openidea_plugin::{GitActionCommit, RepositoryInfo};
    let sha = "a".repeat(40);
    let host = web_inbox_host().with_git_action_commits(vec![GitActionCommit {
        repository: "/demo".into(),
        hash: sha.clone(),
        subject: "test".into(),
    }]);
    host.set_project_root(Some("/demo"));
    host.set_vcs_remotes(&[("origin", "git@codeup.aliyun.com:team/demo.git")]);
    host.set_vcs_repositories(vec![RepositoryInfo {
        root: "/demo".into(),
        commit: Some(sha.clone()),
        remotes: vec![(
            "origin".into(),
            "git@codeup.aliyun.com:team/demo.git".into(),
        )],
        ..Default::default()
    }]);
    let before = host.requests().len();
    host.add_file("src/a #.rs", "test");
    host.select_paths(&["/demo/src/a #.rs"]);
    let ctx = host.invocation();
    for link in [
        "https://codeup.aliyun.com/other/demo/change/41",
        "https://codeup.aliyun.com/team/demo/change/0",
        "https://codeup.aliyun.com/team/demo/change/41/files",
        "https://codeup.aliyun.com/team/demo/change/041/diffs",
        "https://codeup.aliyun.com/team/demo/change/41/diffs/diffs",
        "https://codeup.aliyun.com/team/demo/change/41/diffs/other",
        "https://codeup.aliyun.com/other/demo/change/41/diffs",
        "https://codeup.aliyun.com.evil/team/demo/change/41",
    ] {
        assert_eq!(
            Codeup
                .run_command("open-link", &ctx, Some(link))
                .unwrap()
                .as_deref(),
            Some("unhandled")
        );
    }
    assert!(host.view_messages().is_empty());
    assert_eq!(
        Codeup
            .run_command(
                "open-link",
                &ctx,
                Some("https://codeup.aliyun.com/team/demo/change/41?tab=files#id")
            )
            .unwrap(),
        None
    );
    let msg: Value = serde_json::from_str(&host.view_messages().last().unwrap().1).unwrap();
    assert_eq!(msg["key"], "https://codeup.aliyun.com/team/demo/change/41");
    assert_eq!(
        Codeup
            .run_command(
                "open-link",
                &ctx,
                Some("https://codeup.aliyun.com/team/demo/change/41/diffs/?version=3#file")
            )
            .unwrap(),
        None
    );
    let diff: Value = serde_json::from_str(&host.view_messages().last().unwrap().1).unwrap();
    assert_eq!(
        diff["key"],
        "https://codeup.aliyun.com/team/demo/change/41/diffs"
    );
    assert_eq!(diff["checkout"], msg["checkout"]);
    Codeup.run_command("web-commit", &ctx, None).unwrap();
    Codeup.run_command("web-file", &ctx, None).unwrap();
    assert_eq!(
        host.opened_urls(),
        [
            format!("https://codeup.aliyun.com/team/demo/commit/{sha}"),
            format!("https://codeup.aliyun.com/team/demo/blob/{sha}/src/a%20%23.rs")
        ]
    );
    assert!(Codeup.run_command("copy-commit", &ctx, None).is_err());
    assert_eq!(
        host.notifications_with_actions().last().unwrap().actions[0].command,
        "permissions"
    );
    Codeup.run_command("permissions", &ctx, None).unwrap();
    assert_eq!(host.opened_permissions(), 1);
    assert_eq!(host.requests().len(), before);
}

#[test]
fn review_timer_targets_its_window_and_revalidates_before_counting() {
    let host = web_inbox_host();
    host.set_setting("autoRefresh", "true");
    let cmd = |msg| inbox_command(&host, msg);
    let list = cmd(json!({"id":1,"action":"load"}));
    cmd(json!({"id":2,"action":"arm"}));
    let timers = host.timers();
    let (id, ms) = timers
        .iter()
        .find(|(k, _)| k.starts_with("reviews:"))
        .unwrap();
    assert_eq!(*ms, 300_000);
    let due = host.fire_timer(id).unwrap();
    Codeup.handle_events(&[due], &host.invocation());
    let event: Value = serde_json::from_str(&host.view_messages().last().unwrap().1).unwrap();
    assert_eq!(event, json!({"event":"reviewDue","window":[1,2,3,4]}));
    let tick = cmd(json!({"id":3,"action":"tick"}));
    let ticket = tick["review"]["refreshTicket"].as_u64().unwrap();
    let before = host.requests().len();
    let result = cmd(json!({"id":4,"action":"revalidate","key":ticket}));
    assert!(host.requests().len() > before);
    assert_eq!(result["review"]["listId"], list["review"]["listId"]);
    cmd(json!({"id":5,"action":"arm"}));
    host.set_setting("autoRefresh", "false");
    cmd(json!({"id":6,"action":"arm"}));
    assert!(!host.timers().contains_key(id));
    cmd(json!({"id":7,"action":"release"}));
}

#[test]
fn restored_tab_rebinds_to_new_mount_and_keeps_its_original_key() {
    let host = web_inbox_host();
    load_all_requests(&host);
    inbox_command(&host, json!({"id":3,"action":"select","key":"mr:7:41"}));
    let (tab, key) = host.web_tabs().into_keys().next().unwrap();
    release_sessions(&host, &key);
    let cmd = |mut msg: Value| {
        let id = msg["id"].clone();
        msg["window"] = json!([5, 6, 7, 8]);
        let start = host.view_messages().len();
        Codeup
            .handle(
                "codeup",
                ViewEvent::Message(msg.to_string()),
                &host.invocation(),
            )
            .unwrap();
        finish_reads(&host);
        let reply = host.view_messages()[start..]
            .iter()
            .map(|(_, s)| serde_json::from_str::<Value>(s).unwrap())
            .find(|v| v["id"] == id)
            .unwrap();
        assert!(reply.get("error").is_none(), "{reply}");
        reply["data"].clone()
    };
    cmd(json!({"id":4,"action":"load"}));
    cmd(json!({"id":5,"action":"scope","key":"all"}));
    let load = json!({"id":6,"action":"load","revision":0,"window":[1,2,3,4],"visible":true});
    assert_eq!(
        editor_message(&host, &tab, &key, load)["data"]["overview"]["number"],
        "41"
    );
    cmd(json!({"id":7,"action":"attach","key":[1,2,3,5]}));
    assert_ne!(
        cmd(json!({"id":8,"action":"scope","key":"all"}))["review"]["selected"],
        "mr:7:41"
    );
    assert!(!crate::view::inline::tab_bound(&key, &host.invocation()));
    cmd(json!({"id":9,"action":"attach","key":[1,2,3,4]}));
    assert!(crate::view::inline::tab_bound(&key, &host.invocation()));
    assert_eq!(
        cmd(json!({"id":10,"action":"scope","key":"all"}))["review"]["selected"],
        "mr:7:41"
    );
    cmd(json!({"id":11,"action":"select","key":"mr:7:41"}));
    assert_eq!(host.web_tabs().len(), 1);
    let before = host.view_messages().len();
    editor_message(
        &host,
        &tab,
        &key,
        json!({"id":12,"action":"load","revision":1,"window":[1,2,3,4],"visible":true}),
    );
    assert!(
        host.view_messages()[before..]
            .iter()
            .any(|(_, s)| serde_json::from_str::<Value>(s).unwrap()["event"] == "updated")
    );
}

fn repository_outage(host: &MockHost, status: Option<u16>) {
    host.on_fetch(move |req| {
        if req.url.ends_with("/platform/user") {
            return Ok(HttpResponse {
                status: 200,
                headers: vec![],
                body: serde_json::to_vec(&json!({"id":"me","lastOrganization":"sample"})).unwrap(),
            });
        }
        Ok(HttpResponse {
            status: status.ok_or_else(|| openidea_plugin::Error::Failed("Timed out".into()))?,
            headers: vec![],
            body: vec![],
        })
    });
}

#[test]
fn unverified_replacement_token_cannot_reuse_a_list() {
    let host = web_inbox_host();
    inbox_command(&host, json!({"id":1,"action":"load"}));
    let old = inbox_command(&host, json!({"id":2,"action":"scope","key":"all"}));
    assert!(old["review"]["listId"].is_number());
    host.set_secret("token", "second-test-account");
    host.on_fetch(|req| {
        assert!(req.url.ends_with("/platform/user"));
        Ok(HttpResponse {
            status: 503,
            headers: vec![],
            body: vec![],
        })
    });
    let failed = inbox_command(&host, json!({"id":3,"action":"context"}));
    assert_eq!(failed["review"]["rows"][0]["key"], "error");
    assert!(failed["review"]["resume"].is_null());
    assert!(failed["review"]["listId"].is_null());
}

#[test]
fn background_refresh_checks_the_account_before_reusing_a_query() {
    for (action, status, user, org) in [
        ("revisit", 200, "another", "sample"),
        ("tick", 503, "me", "sample"),
        ("tick", 200, "me", "other-org"),
    ] {
        let host = web_inbox_host();
        host.set_setting("autoRefresh", "true");
        inbox_command(&host, json!({"id":1,"action":"load"}));
        let all = inbox_command(&host, json!({"id":2,"action":"scope","key":"all"}));
        let next = inbox_command(&host, json!({"id":3,"action":action}));
        let ticket = &next["review"]["refreshTicket"];
        assert!(ticket.is_number());
        host.set_secret("token", "second-test-account");
        host.on_fetch(move |req| {
            assert!(
                req.url.ends_with("/platform/user"),
                "Unexpected query after account change"
            );
            Ok(HttpResponse {
                status,
                headers: vec![],
                body: serde_json::to_vec(&json!({"id":user,"lastOrganization":org})).unwrap(),
            })
        });
        let before = host.requests().len();
        let rejected = inbox_command(&host, json!({"id":4,"action":"revalidate","key":ticket}));
        assert_ne!(
            rejected["review"]["listId"], all["review"]["listId"],
            "{action} {status} {user} {org}"
        );
        assert_eq!(rejected["review"]["rows"][0]["key"], "error");
        assert!(rejected["review"]["resume"].is_null());
        assert_eq!(host.requests().len(), before + 1);
    }
}

fn list_response(host: &MockHost, status: u16) {
    host.on_fetch(move |req| {
        let path = req
            .url
            .strip_prefix("https://openapi-rdc.aliyuncs.com/oapi/v1")
            .unwrap();
        if path.contains("changeRequests") && status != 200 {
            return Ok(HttpResponse {
                status,
                headers: vec![],
                body: vec![],
            });
        }
        Ok(HttpResponse {
            status: 200,
            headers: vec![],
            body: serde_json::to_vec(&sample::response(path, None).unwrap()).unwrap(),
        })
    });
}

#[test]
fn an_older_reconnect_cannot_unlock_a_newer_one() {
    let host = web_inbox_host();
    let list = inbox_command(&host, json!({"id":1,"action":"load"}));
    list_response(&host, 503);
    let offline = inbox_command(&host, json!({"id":2,"action":"button","key":"refresh"}));
    assert_eq!(offline["review"]["listId"], list["review"]["listId"]);
    assert!(offline["review"]["connectionError"].is_string());
    list_response(&host, 200);
    let first = inbox_command(&host, json!({"id":3,"action":"context"}));
    let ticket = &first["review"]["refreshTicket"];
    assert!(ticket.is_number());
    begin_inbox(&host, json!({"id":4,"action":"revalidate","key":ticket}));
    let second = inbox_command(&host, json!({"id":5,"action":"context"}));
    let next = &second["review"]["refreshTicket"];
    assert_ne!(ticket, next);
    assert!(second["review"]["connectionError"].is_string());
    assert!(inbox_command(&host, json!({"id":6,"action":"revalidate","key":ticket})).is_null());
    begin_inbox(&host, json!({"id":7,"action":"button","key":"new-mr"}));
    assert!(host.web_tabs().is_empty());
    let restored = inbox_command(&host, json!({"id":8,"action":"revalidate","key":next}));
    assert_eq!(restored["review"]["listId"], list["review"]["listId"]);
    assert!(restored["review"]["connectionError"].is_null());
    inbox_command(&host, json!({"id":9,"action":"button","key":"new-mr"}));
    assert_eq!(host.web_tabs().len(), 1);
}

fn denied_list_on_reconnect(background: bool) {
    let host = web_inbox_host();
    inbox_command(&host, json!({"id":1,"action":"load"}));
    let all = inbox_command(&host, json!({"id":2,"action":"scope","key":"all"}));
    repository_outage(&host, Some(503));
    let offline = inbox_command(&host, json!({"id":3,"action":"context"}));
    assert_eq!(offline["review"]["rows"], all["review"]["rows"]);
    list_response(&host, 403);
    let denied = if background {
        let data = inbox_command(&host, json!({"id":4,"action":"revisit"}));
        let ticket = &data["review"]["refreshTicket"];
        assert!(ticket.is_number());
        assert!(data["review"]["connectionError"].is_string());
        begin_inbox(&host, json!({"id":5,"action":"button","key":"new-mr"}));
        assert!(host.web_tabs().is_empty());
        inbox_command(&host, json!({"id":6,"action":"revalidate","key":ticket}))
    } else {
        inbox_command(&host, json!({"id":4,"action":"button","key":"refresh"}))
    };
    assert_eq!(denied["review"]["rows"][0]["key"], "error");
    assert!(
        denied["review"]["rows"][0]["label"]
            .as_str()
            .unwrap()
            .contains("403")
    );
    assert!(denied["review"]["resume"].is_null());
    begin_inbox(&host, json!({"id":7,"action":"button","key":"new-mr"}));
    assert!(host.web_tabs().is_empty());
}

#[test]
fn manual_reconnect_requires_list_access() {
    denied_list_on_reconnect(false);
}

#[test]
fn background_reconnect_requires_list_access() {
    denied_list_on_reconnect(true);
}

#[test]
fn temporary_connection_failure_keeps_only_the_same_inbox_read_only() {
    let host = web_inbox_host();
    inbox_command(&host, json!({"id":1,"action":"load"}));
    let all = inbox_command(&host, json!({"id":2,"action":"scope","key":"all"}));
    repository_outage(&host, Some(503));
    let lost = inbox_command(&host, json!({"id":3,"action":"context"}));
    assert_eq!(lost["review"]["rows"], all["review"]["rows"]);
    assert_eq!(lost["review"]["listId"], all["review"]["listId"]);
    assert!(
        lost["review"]["connectionError"]
            .as_str()
            .unwrap()
            .contains("503")
    );
    begin_inbox(&host, json!({"id":4,"action":"button","key":"new-mr"}));
    assert!(host.web_tabs().is_empty());
    list_response(&host, 200);
    let back = inbox_command(&host, json!({"id":5,"action":"context"}));
    assert!(back["review"]["connectionError"].is_string());
    assert_eq!(back["review"]["listId"], all["review"]["listId"]);
    assert_eq!(back["review"]["rows"], all["review"]["rows"]);
    let ticket = &back["review"]["refreshTicket"];
    assert!(ticket.is_number());
    let fresh = inbox_command(&host, json!({"id":51,"action":"revalidate","key":ticket}));
    assert_eq!(fresh["review"]["rows"], all["review"]["rows"]);
    assert!(fresh["review"]["connectionError"].is_null());
    repository_outage(&host, None);
    let timeout = inbox_command(&host, json!({"id":52,"action":"button","key":"refresh"}));
    assert_eq!(timeout["review"]["rows"], all["review"]["rows"]);
    assert!(timeout["review"]["connectionError"].is_string());
    repository_outage(&host, Some(403));
    let denied = inbox_command(&host, json!({"id":6,"action":"context"}));
    assert_eq!(denied["review"]["rows"][0]["key"], "error");
    assert!(denied["review"]["resume"].is_null());
}

#[test]
fn a_repository_outage_after_an_account_change_cannot_reuse_the_inbox() {
    let host = web_inbox_host();
    let list = inbox_command(&host, json!({"id":1,"action":"load"}));
    let outage = |user| {
        host.on_fetch(move |req| {
            let identity = req.url.ends_with("/platform/user");
            Ok(HttpResponse {
                status: if identity { 200 } else { 503 },
                headers: vec![],
                body: serde_json::to_vec(&json!({"id":user,"lastOrganization":"sample"})).unwrap(),
            })
        })
    };
    outage("me");
    let temporarily_offline = inbox_command(&host, json!({"id":2,"action":"context"}));
    assert_eq!(
        temporarily_offline["review"]["listId"],
        list["review"]["listId"]
    );
    assert!(temporarily_offline["review"]["connectionError"].is_string());
    outage("another");
    let switched = inbox_command(&host, json!({"id":3,"action":"context"}));
    assert!(switched["review"]["listId"].is_null());
    assert_eq!(switched["review"]["rows"][0]["key"], "error");
}

#[test]
fn failed_resolution_after_a_remote_change_clears_the_old_inbox() {
    let host = web_inbox_host();
    inbox_command(&host, json!({"id":1,"action":"load"}));
    host.set_vcs_remotes(&[("origin", "git@codeup.aliyun.com:sample/other.git")]);
    host.on_fetch(|_| {
        Ok(HttpResponse {
            status: 503,
            headers: vec![],
            body: vec![],
        })
    });
    let changed = inbox_command(&host, json!({"id":2,"action":"context"}));
    assert_eq!(changed["review"]["rows"][0]["key"], "error");
    assert!(changed["review"]["resume"].is_null());
}

#[test]
fn native_review_monitor_deduplicates_notifications_and_ignores_other_sessions() {
    let host = web_inbox_host();
    let data = inbox_command(&host, json!({"id":1,"action":"load"}));
    assert_eq!(data["automatic"], false);
    let check = |key: Value| {
        inbox_command(&host, json!({"id":10,"action":"check","key":key}))["snapshot"].clone()
    };
    let baseline = check(Value::Null);
    let count = baseline["counts"].as_object().unwrap().len();
    assert!(count > 0);
    assert_eq!(host.view_badges()["codeup"], count.to_string());
    assert!(
        host.status_items()["reviews"]
            .text
            .ends_with(&count.to_string())
    );
    assert!(host.status_menu("reviews").iter().any(|entry| matches!(
        entry, openidea_plugin::StatusMenuEntry::Action { command, .. } if command == "permissions"
    )));
    let mut old = baseline.clone();
    old["counts"] = json!({});
    check(old.clone());
    assert!(host.notifications().is_empty());
    host.set_setting("autoRefresh", "true");
    host.set_setting("reviewNotifications", "true");
    let fresh = check(old.clone());
    assert_eq!(host.notifications_with_actions().len(), 1);
    check(fresh.clone());
    old["session"] = json!("other");
    check(old);
    assert_eq!(host.notifications_with_actions().len(), 1);
    assert_eq!(
        host.notifications_with_actions()[0].actions[0].command,
        "pending"
    );
    let mut edited = fresh;
    let (_, first) = edited["counts"]
        .as_object_mut()
        .unwrap()
        .iter_mut()
        .next()
        .unwrap();
    first["summary"] = json!("previous-title");
    let latest = check(edited);
    assert_eq!(host.notifications_with_actions().len(), 2);
    check(latest);
    assert_eq!(host.notifications_with_actions().len(), 2);
}

fn window_focused() -> openidea_plugin::Event {
    openidea_plugin::Event::Other {
        kind: "window-focused".into(),
        data: "{}".into(),
    }
}

#[test]
fn focus_burst_signals_the_webview_without_reading_or_arming_a_timer() {
    let host = MockHost::install().with_capabilities(&["project.read", "events"]);
    host.set_project_root(Some("/demo"));
    Codeup.handle_events(&[window_focused(), window_focused()], &host.invocation());
    let messages = host.view_messages();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].1, r#"{"event":"windowFocused"}"#);
    assert!(host.requests().is_empty());
    assert!(host.timers().is_empty());
    host.set_project_root(None);
    Codeup.handle_events(&[window_focused()], &host.invocation());
    assert_eq!(host.view_messages().len(), 1);
}

#[test]
fn repository_events_coalesce_and_close_only_the_matching_project() {
    use crate::view::inbox::PaneId;
    use openidea_plugin::{Event, RepositoryInfo};
    let host = web_inbox_host();
    host.set_project_root(Some("/demo"));
    host.set_vcs_repositories(vec![RepositoryInfo {
        root: "/demo".into(),
        ..Default::default()
    }]);
    let ctx = host.invocation();
    let pane = PaneId::new(&ctx, [1, 2, 3, 4]).unwrap();
    let original = inbox_command(&host, json!({"id":1,"action":"load"}));
    let refreshed = inbox_command(&host, json!({"id":2,"action":"context"}));
    assert_eq!(original["review"]["listId"], refreshed["review"]["listId"]);
    assert_eq!(original["review"]["resume"], refreshed["review"]["resume"]);
    let before = host.view_messages().len();
    Codeup.handle_events(&[Event::VcsChanged("/other".into())], &ctx);
    assert_eq!(host.view_messages().len(), before);
    Codeup.handle_events(
        &[
            Event::VcsChanged("/demo".into()),
            window_focused(),
            Event::Other {
                kind: "settings-changed".into(),
                data: "{}".into(),
            },
        ],
        &ctx,
    );
    let messages = host.view_messages();
    assert_eq!(messages.len(), before + 1);
    assert_eq!(
        serde_json::from_str::<Value>(&messages[before].1).unwrap()["event"],
        "contextChanged"
    );
    Codeup.handle_events(&[Event::ProjectClosed("/demo".into())], &ctx);
    assert!(pane.state().is_some());
    host.set_project_root(None);
    Codeup.handle_events(&[Event::ProjectClosed("/demo".into())], &host.invocation());
    assert!(pane.state().is_none());
}

#[test]
fn ide_events_require_consent_and_plain_branch_menu_checks_the_root() {
    use openidea_plugin::{EventKind, GitActionContext};
    let host = branch_host(&["/demo"], "main", false);
    Codeup.activate(&host.context("wjqburning.codeup")).unwrap();
    assert!(host.subscriptions().is_empty());
    let host = host.with_capabilities(&["events", "vcs.read", "project.read"]);
    Codeup.activate(&host.context("wjqburning.codeup")).unwrap();
    assert_eq!(
        host.subscriptions(),
        [
            EventKind::SettingsChanged,
            EventKind::VcsChanged,
            EventKind::ProjectClosed,
            EventKind::EditorFocused,
            EventKind::WindowFocused
        ]
        .into()
    );
    let host = host.with_git_action_context(GitActionContext {
        repositories: vec!["/other".into()],
        branch: None,
    });
    assert!(
        Codeup
            .run_command("new-mr", &host.invocation(), None)
            .is_err()
    );
    assert!(host.view_messages().is_empty());
    let host = host.with_git_action_context(GitActionContext {
        repositories: vec!["/demo".into()],
        branch: None,
    });
    Codeup
        .run_command("new-mr", &host.invocation(), None)
        .unwrap();
    let message: Value = serde_json::from_str(&host.view_messages()[0].1).unwrap();
    assert_eq!(
        message,
        json!({"event":"command","action":"button","key":"new-mr"})
    );
}

#[test]
fn saved_search_replays_filters_and_scope_after_release_without_storing_links() {
    let host = web_inbox_host();
    let send = |m| inbox_command(&host, m);
    send(json!({"id":1,"action":"load"}));
    send(json!({"id":2,"action":"scope","key":"all"}));
    send(json!({"id":3,"action":"search","key":"cart"}));
    let list = send(json!({"id":4,"action":"options","key":{"order":"createdAsc"}}));
    let expected = &list["review"]["resume"]["query"];
    let tag = &list["review"]["history"][0]["tag"];
    assert!(tag.is_string(), "{list}");
    send(json!({"id":5,"action":"search","key":"!41"}));
    send(json!({"id":6,"action":"scope","key":"mine"}));
    send(json!({"id":7,"action":"release"}));
    let list = send(json!({"id":8,"action":"load"}));
    let resume = &list["review"]["resume"];
    assert_eq!(list["review"]["history"].as_array().unwrap().len(), 2);
    let recalled = send(json!({"id":9,"action":"recall","key":tag,"resume":resume}));
    assert_eq!(&recalled["review"]["resume"]["query"], expected);
    assert_eq!(recalled["scopes"][2]["selected"], true);
    assert_eq!(recalled["review"]["history"].as_array().unwrap().len(), 2);
    for n in 0..12 {
        send(json!({"id":10+n,"action":"search","key":format!("search{n}")}));
    }
    let recent = send(json!({"id":27,"action":"context"}));
    let history = recent["review"]["history"].as_array().unwrap();
    assert_eq!(history.len(), 10);
    assert!(history[0]["label"].as_str().unwrap().contains("search11"));
    let cleared = send(
        json!({"id":28,"action":"button","key":"clear-history","resume":recent["review"]["resume"]}),
    );
    assert!(cleared["review"]["history"].is_null());
    assert_eq!(cleared["review"]["resume"], recent["review"]["resume"]);
}

#[test]
fn read_state_survives_reload_and_changes_on_new_list_revision() {
    let host = web_inbox_host();
    let send = |m| inbox_command(&host, m);
    send(json!({"id":1,"action":"load"}));
    let list = send(json!({"id":2,"action":"scope","key":"all"}));
    let unread = |l: &Value| {
        l["review"]["unread"]
            .as_array()
            .is_some_and(|rows| rows.contains(&json!("mr:7:41")))
    };
    assert!(unread(&list));
    let mark = |read| {
        send(
            json!({"id":3,"action":"mark","resume":list["review"]["resume"],"key":{"row":"mr:7:41","read":read}}),
        )
    };
    let sent = host.requests().len();
    assert!(!unread(&mark(true)));
    assert!(unread(&mark(false)));
    assert_eq!(host.requests().len(), sent);
    send(json!({"id":4,"action":"select","key":"mr:7:41"}));
    let ((tab, key), _) = host.web_tabs().into_iter().next().unwrap();
    Codeup
        .handle(
            &tab,
            ViewEvent::from_tab_message(
                &key,
                json!({"action":"load","id":1,"revision":0,"visible":true}).to_string(),
            ),
            &host.invocation(),
        )
        .unwrap();
    finish_reads(&host);
    assert!(!unread(&send(json!({"id":5,"action":"context"}))));
    assert!(unread(&mark(false)));
    assert!(!unread(&send(
        json!({"id":51,"action":"select","key":"mr:7:41"})
    )));
    assert!(unread(&mark(false)));
    for visible in [false, true] {
        Codeup
            .handle(
                &tab,
                ViewEvent::from_tab_visibility(&key, visible),
                &host.invocation(),
            )
            .unwrap();
    }
    assert!(!unread(&send(json!({"id":52,"action":"context"}))));
    send(json!({"id":6,"action":"release"}));
    assert!(!unread(&send(json!({"id":7,"action":"load"}))));
    let now = std::rc::Rc::new(std::cell::Cell::new(0));
    let day = now.clone();
    host.on_fetch(move |req| {
        let path = req
            .url
            .strip_prefix("https://openapi-rdc.aliyuncs.com/oapi/v1")
            .unwrap();
        let mut data = sample::response(path, None).unwrap();
        if let Some(rows) = data.as_array_mut() {
            for row in rows {
                row["updatedAt"] = json!(format!("2026-10-0{}T08:00:00Z", day.get() + 1));
            }
        }
        Ok(HttpResponse {
            status: 200,
            headers: vec![],
            body: serde_json::to_vec(&data).unwrap(),
        })
    });
    let refresh = || send(json!({"id":8,"action":"button","key":"refresh"}));
    refresh();
    assert!(!unread(&mark(true)));
    assert!(!unread(&refresh()));
    now.set(1);
    assert!(unread(&refresh()));
}
