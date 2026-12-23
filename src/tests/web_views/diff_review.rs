use super::*;
use openidea_plugin::{DiffReview, Event, Plugin, ReviewSide};
use std::{cell::Cell, rc::Rc};

#[test]
fn native_review_round_trip_checks_the_file_revision_and_thread_before_writing() {
    let host = web_inbox_host();
    inbox_command(&host, json!({"id":1,"action":"load"}));
    inbox_command(&host, json!({"id":2,"action":"scope","key":"all"}));
    inbox_command(&host, json!({"id":3,"action":"select","key":"mr:7:41"}));
    let tabs = host.web_tabs();
    let (tab, key) = tabs.keys().next().unwrap();
    let send = |request: Value| {
        let event = ViewEvent::from_tab_message(key, request.to_string());
        Codeup.handle(tab, event, &host.invocation()).unwrap();
        finish_reads(&host);
        let reply: Value = serde_json::from_str(&host.tab_messages().last().unwrap().2).unwrap();
        assert!(reply.get("error").is_none(), "{reply}");
        reply["data"].clone()
    };
    let load = || {
        let data = send(json!({"id":4,"action":"load","revision":0}));
        send(json!({"id":5,"action":"fileTree","revision":data["revision"]}));
    };
    load();
    let review = |command| send(json!({"id":5,"action":"review","revision":1,"command":command}));
    let tree = review(json!({"kind":"tree"}));
    let file = tree["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["path"] == "src/cart/price.ts")
        .unwrap();
    review(json!({"kind":"open","key":file["key"]}));
    let opened = host.opened_review_diffs();
    let (_, session, path, initial) = &opened[0];
    let root = &initial.threads[0];
    assert_eq!((root.side, root.start, root.end), (ReviewSide::Right, 1, 1));
    assert!(root.can_reply && root.can_resolve && initial.can_comment);
    let writes = Rc::new(Cell::new(0));
    let moved = Rc::new(Cell::new(false));
    let fail_read = Rc::new(Cell::new(false));
    let (sent, changed, offline) = (writes.clone(), moved.clone(), fail_read.clone());
    let resolved = Cell::new(false);
    with_current_user(&host, move |req| {
        let url = req
            .url
            .strip_prefix("https://openapi-rdc.aliyuncs.com/oapi/v1")
            .unwrap();
        assert!(url.contains("/repositories/7/changeRequests/41"), "{url}");
        let body = || serde_json::from_slice::<Value>(req.body.as_ref().unwrap()).unwrap();
        let data = if url.ends_with("/comments/list") {
            assert_eq!(body()["comment_type"], "INLINE_COMMENT");
            if offline.get() {
                return Ok(HttpResponse {
                    status: 403,
                    headers: vec![],
                    body: vec![],
                });
            }
            if body()["resolved"] == resolved.get() {
                let mut rows = sample::response(
                    url,
                    Some(r#"{"comment_type":"INLINE_COMMENT","state":"OPENED","resolved":false}"#),
                )
                .unwrap();
                rows[0]["resolved"] = json!(resolved.get());
                if sent.get() >= 2 {
                    rows[0]["child_comments_list"] =
                        json!([{"author":{"name":"Alex"},"content":"Yes","comment_time":"12:01"}]);
                }
                rows
            } else {
                json!([])
            }
        } else if url.ends_with("/comments") {
            assert_eq!(req.method, "POST");
            let data = body();
            assert_eq!(data["comment_type"], "INLINE_COMMENT");
            assert_eq!(data["file_path"], "src/cart/price.ts");
            assert_eq!(data["from_patchset_biz_id"], "t1");
            assert_eq!(data["to_patchset_biz_id"], "s3");
            assert_eq!(data["draft"], false);
            if sent.get() == 1 {
                assert_eq!(data["parent_comment_biz_id"], "price-question");
                assert_eq!(data["patchset_biz_id"], "s3");
                assert_eq!(data["line_number"], 2);
                assert_eq!(data["content"], "Yes");
            } else {
                assert!(data.get("parent_comment_biz_id").is_none());
                assert_eq!(data["patchset_biz_id"], "t1");
                assert_eq!(data["line_number"], 1);
                assert_eq!(data["content"], "Check");
            }
            sent.set(sent.get() + 1);
            json!({"comment_biz_id":"new"})
        } else if url.ends_with("/comments/price-question") {
            assert_eq!(req.method, "PUT");
            assert_eq!(body()["resolved"], !resolved.get());
            assert_eq!(body()["content"], "金额为零时也保留两位小数吗？");
            resolved.set(!resolved.get());
            sent.set(sent.get() + 1);
            json!({"result":true})
        } else {
            assert_eq!(req.method, "GET");
            let mut data = sample::response(url, None).unwrap();
            if url.ends_with("/diffs/patches") && changed.get() {
                data.as_array_mut().unwrap().pop();
            } else if url.ends_with("/41") {
                data["unResolvedCommentCount"] = json!(u64::from(!resolved.get()));
            }
            data
        };
        Ok(HttpResponse {
            status: 200,
            headers: vec![],
            body: serde_json::to_vec(&data).unwrap(),
        })
    });
    let action = |file: &str, command: Value| -> Result<DiffReview, String> {
        let before = host.diff_review_replies().len();
        let event = Event::Other {
            kind: "diff-review-action".into(),
            data: json!({"requestId":"r","key":session,"path":file,"action":command}).to_string(),
        };
        Codeup.handle_events(&[event], &host.invocation());
        let replies = host.diff_review_replies();
        assert_eq!(replies.len(), before + 1);
        assert_eq!(replies[before].0, "r");
        replies[before].1.clone()
    };
    let comment = |end| json!({"kind":"comment","side":"left","start":0,"end":end,"body":"Check"});
    assert!(action("other.ts", comment(0)).is_err());
    assert!(action(path, comment(1)).is_err());
    assert!(action(path, json!({"kind":"reply","thread":"wrong","body":"Yes"})).is_err());
    moved.set(true);
    assert!(action(path, comment(0)).is_err());
    moved.set(false);
    assert_eq!(writes.get(), 0);
    action(path, comment(0)).unwrap();
    let reply = action(path, json!({"kind":"reply","thread":root.id,"body":"Yes"})).unwrap();
    assert_eq!(reply.threads[0].comments[1].body, "Yes");
    let resolve =
        |id: &str, resolved| json!({"kind":"setResolved","thread":id,"resolved":resolved});
    let done = action(path, resolve(&root.id, true)).unwrap();
    assert!(done.threads[0].resolved);
    assert!(host.web_tab_badge_texts().is_empty());
    assert!(action(path, resolve(&root.id, false)).is_err());
    let reopened = action(path, resolve(&done.threads[0].id, false)).unwrap();
    assert!(!reopened.threads[0].resolved);
    assert_eq!(host.web_tab_badge_texts().values().next().unwrap(), "1");
    fail_read.set(true);
    assert!(!action(path, comment(0)).unwrap().can_comment);
    assert!(
        host.notifications()
            .iter()
            .any(|n| n.body.contains("Discussion saved"))
    );
    review(json!({"kind":"open","key":file["key"]}));
    assert_eq!(host.opened_diffs().len(), 1);
    assert!(
        host.notifications()
            .iter()
            .any(|n| n.body.contains("read-only Diff"))
    );
    fail_read.set(false);
    load();
    assert!(action(path, comment(0)).is_err());
    assert_eq!(writes.get(), 5);
}
