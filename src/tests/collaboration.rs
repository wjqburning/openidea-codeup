use super::*;
use crate::actions::{Change, Opinion};
use crate::api::{CommentAnchor, CommentEdit};
use serde_json::{Value, json};

fn response(body: Value) -> HttpResponse {
    HttpResponse {
        status: 200,
        headers: vec![],
        body: serde_json::to_vec(&body).unwrap(),
    }
}

#[test]
fn search_references_stay_in_the_current_repository() {
    let (host, api) = wire();
    assert!(api.request_reference("fix #42").unwrap().is_none());
    assert!(api.request_reference("id:../other").is_err());
    assert!(api.request_reference("!0").is_err());
    assert_eq!(api.request_reference("!42").unwrap().unwrap().local_id, 42);
    host.on_fetch(|req| {
        assert_eq!(req.method, "GET");
        let body = if req.url.ends_with("/repositories/7") {
            json!({"id":7,"webUrl":"https://codeup.aliyun.com/sample/payments"})
        } else {
            let mut value = sample::response("/changeRequests/42", None).unwrap();
            if req.url.ends_with("/changeRequests/other") {
                value["targetProjectId"] = json!(8)
            } else {
                assert!(
                    req.url.ends_with("/changeRequests/42")
                        || req.url.ends_with("/sample/changeRequests/abc")
                )
            }
            value
        };
        Ok(response(body))
    });
    for query in [
        "#42",
        "id:abc",
        "https://codeup.aliyun.com/sample/payments/change/42?tab=files#diff",
        "https://codeup.aliyun.com/sample/payments/change/42/diffs",
    ] {
        assert_eq!(api.request_reference(query).unwrap().unwrap().local_id, 42);
    }
    assert!(
        api.request_reference("https://codeup.aliyun.com/sample/other/change/42")
            .is_err()
    );
    assert!(
        api.request_reference("https://codeup.aliyun.com/sample/other/change/42/diffs")
            .is_err()
    );
    assert!(api.request_reference("id:other").is_err());
}

#[test]
fn review_only_publishes_selected_unchanged_personal_drafts() {
    let (host, api) = wire();
    let mr = api.list(&ListQuery::default(), 1).unwrap().rows.remove(0);
    with_current_user(&host, |req| {
        let body: Value = serde_json::from_slice(req.body.as_ref().unwrap()).unwrap();
        assert_eq!(req.method, "POST");
        if req.url.ends_with("/comments/list") {
            assert_eq!(body["state"], "DRAFT");
            let mine = json!({"name":"Alex","userId":"me"});
            let rows = if body["comment_type"] == "INLINE_COMMENT" {
                json!([{"state":"DRAFT","comment_biz_id":"a","author":mine,"content":"Line","filePath":"x.rs","line_number":5}])
            } else {
                json!([{"state":"DRAFT","comment_biz_id":"b","author":mine,"content":"Review"},
                    {"state":"DRAFT","comment_biz_id":"c","author":{"name":"Sam","userId":"sam"},"content":"Foreign"},
                    {"state":"OPENED","comment_biz_id":"d","author":mine,"content":"Public"}])
            };
            return Ok(response(rows));
        }
        if req.url.ends_with("/comments") {
            assert_eq!(body["draft"], true);
            assert_eq!(body["file_path"], "x.rs");
            return Ok(response(json!({"comment_biz_id":"a"})));
        }
        assert!(req.url.ends_with("/review"));
        assert_eq!(
            body,
            json!({"reviewOpinion":"PASS","reviewComment":"OK","submitDraftCommentIds":["a"]})
        );
        Ok(response(json!(true)))
    });
    api.post_comment(
        &mr,
        CommentAnchor {
            patch: "s2",
            file: Some(("x.rs", 5, "t1", "s2")),
            parent: None,
        },
        "Line",
        Publication::Draft,
    )
    .unwrap();
    let mut drafts = api.drafts(&mr).unwrap();
    assert_eq!(drafts.len(), 2);
    let key = drafts[0].key().unwrap();
    assert!(api.draft_ids(&mr, &[key.clone(), key.clone()]).is_err());
    drafts[0].content = "changed".into();
    assert!(api.draft_ids(&mr, &[drafts[0].key().unwrap()]).is_err());
    api.change_request(
        &mr,
        &Change::Review {
            opinion: Opinion::Pass,
            comment: "OK".into(),
            drafts: vec![key],
        },
    )
    .unwrap();
    assert_eq!(
        host.requests()
            .iter()
            .filter(|r| r.url.ends_with("/review"))
            .count(),
        1
    );
}

#[test]
fn own_replies_can_be_edited_and_deleted_and_threads_reopened() {
    let (host, api) = wire();
    let mr = api.list(&ListQuery::default(), 1).unwrap().rows.remove(0);
    with_current_user(&host, |req| {
        if req.url.ends_with("/comments/list") {
            let body: Value = serde_json::from_slice(req.body.as_ref().unwrap()).unwrap();
            if body["resolved"] != true || body["comment_type"] != "GLOBAL_COMMENT" {
                return Ok(response(json!([])));
            }
            return Ok(response(
                json!([{"author":{"name":"Sam","userId":"sam"},"content":"  Question  \n","resolved":true,
                "comment_biz_id":"root","child_comments_list":[
                    {"author":{"name":"Alex","userId":"me"},"content":"Answer","comment_biz_id":"reply"},
                    {"author":{"name":"Alex","userId":"me"},"content":"Secret","state":"DRAFT","comment_biz_id":"hidden"}
                ]}]),
            ));
        }
        if req.method == "DELETE" {
            assert!(req.body.is_none() && req.url.ends_with("/comments/reply"));
        } else {
            assert_eq!(req.method, "PUT");
            let expected = if req.url.ends_with("/comments/root") {
                json!({"content":"  Question  \n","resolved":false})
            } else {
                assert!(req.url.ends_with("/comments/reply"));
                json!({"content":"Revised"})
            };
            assert_eq!(
                serde_json::from_slice::<Value>(req.body.as_ref().unwrap()).unwrap(),
                expected
            );
        }
        Ok(response(json!({"result":true})))
    });
    let c = api.comments(&mr, false).unwrap().remove(0);
    let row = crate::detail::comment_row(&c, &api.uid);
    assert_eq!(row["mine"], false);
    assert_eq!(row["replies"].as_array().unwrap().len(), 1);
    assert_eq!(row["replies"][0]["mine"], true);
    let key = c.key().unwrap();
    let reply = row["replies"][0]["key"].as_str().unwrap();
    let reopen = CommentEdit::Resolve { resolved: false };
    assert!(
        api.edit_comment(&mr, &key, false, &CommentEdit::Delete)
            .is_err()
    );
    assert!(api.edit_comment(&mr, reply, false, &reopen).is_err());
    assert!(api.edit_comment(&mr, "stale", false, &reopen).is_err());
    assert!(api.set_resolved(&mr, "..", "Question", false).is_err());
    api.edit_comment(&mr, &key, false, &reopen).unwrap();
    api.edit_comment(
        &mr,
        reply,
        false,
        &CommentEdit::Edit {
            content: "Revised".into(),
        },
    )
    .unwrap();
    api.edit_comment(&mr, reply, false, &CommentEdit::Delete)
        .unwrap();
    assert_eq!(
        host.requests()
            .iter()
            .filter(|r| matches!(r.method.as_str(), "PUT" | "DELETE"))
            .count(),
        3
    );
    with_current_user(&host, |_| Ok(response(Value::Null)));
    assert!(api.set_resolved(&mr, "root", "Question", false).is_err());
}

#[test]
fn merged_and_closed_requests_allow_metadata_but_keep_lifecycle_guards() {
    for state in ["MERGED", "CLOSED"] {
        let (host, api) = wire();
        let mut raw = sample::response("/changeRequests/42", None).unwrap();
        raw["status"] = json!(state);
        let mr: Mr = serde_json::from_value(raw.clone()).unwrap();
        let patches = api.patches(&mr).unwrap();
        let pair = Pair::latest(&patches).unwrap();
        let page = crate::detail::overview(&api, &mr, &patches, &pair, None);
        assert_eq!(page["canEditMetadata"], true);
        for flag in ["active", "canApprove", "canReject", "canMerge"] {
            assert_eq!(page[flag], false);
        }

        let mut choices = crate::creation::Session::new(api.clone());
        choices.reviewers.insert("lin".into());
        choices.labels.insert("fix".into());
        choices.work_items.extend(["item".into(), "linked".into()]);
        with_current_user(&host, move |req| {
            if req.method == "GET" {
                if req.url.ends_with("/changeRequests/42") {
                    return Ok(response(raw.clone()));
                }
                if req.url.contains("/workitems/linked/") {
                    return Ok(response(json!([{"projectId":"7","businessId":"42",
                        "category":"codeupMergeRequest","relationRecordId":"link"}])));
                }
                assert!(req.url.ends_with("/labels") || req.url.contains("/workitems/item/"));
                return Ok(response(json!([])));
            }
            if req.url.ends_with("/workitems/item/extRelationRecords") {
                return Ok(response(json!({"id":"new"})));
            }
            Ok(response(json!({"result":true})))
        });
        let apply = |change: Change| change.apply(&api, &mr, &pair, &choices);
        assert!(apply(Change::Close).is_err());
        if state == "MERGED" {
            assert!(apply(Change::Reopen).is_err());
        }
        assert!(
            apply(Change::Reviewers {
                ids: vec!["unknown".into()]
            })
            .is_err()
        );
        assert!(
            apply(Change::Labels {
                ids: vec!["unknown".into()]
            })
            .is_err()
        );
        assert!(
            apply(Change::UnlinkWorkItem {
                id: "linked".into(),
                relation: "wrong".into()
            })
            .is_err()
        );
        let mut stale = mr.clone();
        stale.description = Some("previous description".into());
        let edit = Change::Description {
            description: "New summary".into(),
        };
        assert!(edit.apply(&api, &stale, &pair, &choices).is_err());
        stale.status = Some("UNDER_REVIEW".into());
        assert!(
            Change::Title {
                title: "Changed".into()
            }
            .apply(&api, &stale, &pair, &choices)
            .is_err()
        );
        assert!(host.requests().iter().all(|req| req.method == "GET"));

        apply(Change::Title {
            title: "Updated".into(),
        })
        .unwrap();
        apply(edit).unwrap();
        apply(Change::Reviewers {
            ids: vec!["lin".into()],
        })
        .unwrap();
        apply(Change::Labels {
            ids: vec!["fix".into()],
        })
        .unwrap();
        apply(Change::WorkItem { id: "item".into() }).unwrap();
        apply(Change::UnlinkWorkItem {
            id: "linked".into(),
            relation: "link".into(),
        })
        .unwrap();
        let writes: Vec<_> = host
            .requests()
            .into_iter()
            .filter(|req| req.method != "GET")
            .collect();
        assert_eq!(writes.len(), 6);
        for (req, expected) in writes.iter().zip([
            json!({"title":"Updated"}),
            json!({"description":"New summary"}),
        ]) {
            assert_eq!(req.method, "PUT");
            assert_eq!(
                serde_json::from_slice::<Value>(req.body.as_deref().unwrap()).unwrap(),
                expected
            );
        }
        assert!(writes[2].url.ends_with("/person/REVIEWER"));
        assert!(writes[3].url.ends_with("/labels"));
        assert_eq!(writes[5].method, "DELETE");
        if state == "CLOSED" {
            apply(Change::Reopen).unwrap();
        }
    }
}

#[test]
fn unknown_request_status_does_not_enable_metadata_edits() {
    let (host, api) = wire();
    let mut raw = sample::response("/changeRequests/42", None).unwrap();
    raw["status"] = json!("UNKNOWN");
    let mr: Mr = serde_json::from_value(raw.clone()).unwrap();
    let pair = Pair::latest(&api.patches(&mr).unwrap()).unwrap();
    assert!(!mr.can_edit_metadata());
    with_current_user(&host, move |_| Ok(response(raw.clone())));
    assert!(
        Change::Title {
            title: "Updated".into()
        }
        .apply(
            &api,
            &mr,
            &pair,
            &crate::creation::Session::new(api.clone())
        )
        .is_err()
    );
    assert!(host.requests().iter().all(|req| req.method == "GET"));
}

#[test]
fn unlink_requires_the_same_work_item_repository_and_mr() {
    let (host, api) = wire();
    let mr = api
        .detail(&api.list(&ListQuery::default(), 1).unwrap().rows[0])
        .unwrap();
    let pair = Pair::latest(&api.patches(&mr).unwrap()).unwrap();
    let mut choices = crate::creation::Session::new(api.clone());
    choices.work_items.insert("item".into());
    with_current_user(&host, |req| {
        if req.method == "DELETE" {
            assert!(req.url.ends_with("/workitems/item/extRelationRecords/link"));
            assert!(req.body.is_none());
            return Ok(response(json!(true)));
        }
        if req.url.ends_with("/42") {
            return Ok(response(
                sample::response("/changeRequests/42", None).unwrap(),
            ));
        }
        assert!(
            req.url
                .ends_with("/workitems/item/extRelationRecords?category=codeupMergeRequest")
        );
        Ok(response(json!([
            {"projectId":"8","businessId":"42","category":"codeupMergeRequest","relationRecordId":"other"},
            {"projectId":"7","businessId":"42","category":"codeupMergeRequest","relationRecordId":"link"}
        ])))
    });
    let unlink = |relation: &str| {
        Change::UnlinkWorkItem {
            id: "item".into(),
            relation: relation.into(),
        }
        .apply(&api, &mr, &pair, &choices)
    };
    assert!(unlink("other").is_err());
    assert!(
        Change::WorkItem { id: "item".into() }
            .apply(&api, &mr, &pair, &choices)
            .is_err()
    );
    unlink("link").unwrap();
    assert_eq!(
        host.requests()
            .iter()
            .filter(|r| r.method == "DELETE")
            .count(),
        1
    );
}

#[test]
fn rich_comments_use_jsonml_for_display_and_original_content_for_writes() {
    let (host, api) = wire();
    let mr = api.list(&ListQuery::default(), 1).unwrap().rows.remove(0);
    let raw = json!({
        "htmlValue":"<article><img src='https://example.com/private'></article>",
        "jsonMLValue":["root",{},["p",{},["span",{"data-type":"text"},
            ["span",{"data-type":"leaf"},"第一段 **literal** "],["span",{},"<script>"]]],
            ["p",{},["span",{},"Second"],["br",{}],"line"],["p",{},["span",{},""]]]
    })
    .to_string();
    let original = raw.clone();
    with_current_user(&host, move |req| {
        let body: Value = serde_json::from_slice(req.body.as_ref().unwrap()).unwrap();
        if req.url.ends_with("/comments/list") {
            return Ok(response(
                if body["resolved"] == false && body["comment_type"] == "GLOBAL_COMMENT" {
                    json!([{"author":{"userId":"me","name":"Alex"},"comment_biz_id":"one",
                    "resolved":false,"content":original,"child_comments_list":[
                    {"author":{"name":"Lin"},"content":original}]}])
                } else {
                    json!([])
                },
            ));
        }
        assert_eq!(req.method, "PUT");
        assert_eq!(body, json!({"content":original,"resolved":true}));
        Ok(response(json!({"result":true})))
    });
    let comment = api.comments(&mr, false).unwrap().remove(0);
    let key = comment.key().unwrap();
    let row = crate::detail::comment_row(&comment, &api.uid);
    let expected = "第一段 **literal** <script>\nSecond\nline";
    assert_eq!(row["rich"], true);
    assert_eq!(row["content"], expected);
    assert!(row["html"].is_null());
    assert_eq!(row["replies"][0]["content"], expected);
    assert!(!row.to_string().contains("private"));
    assert_eq!(comment.plain_text(), expected);
    assert!(crate::report::comments(std::slice::from_ref(&comment)).contains(expected));
    assert_eq!(comment.content, raw);
    assert_eq!(
        api.edit_comment(
            &mr,
            &key,
            false,
            &CommentEdit::Edit {
                content: expected.to_owned()
            }
        )
        .unwrap_err(),
        "No changes"
    );
    api.edit_comment(&mr, &key, false, &CommentEdit::Resolve { resolved: true })
        .unwrap();
    assert_eq!(
        host.requests().iter().filter(|r| r.method == "PUT").count(),
        1
    );
}

#[test]
fn ordinary_json_is_not_a_rich_comment() {
    for text in [
        r#"{"htmlValue":"hello"}"#,
        r#"{"jsonMLValue":["root",{},"hello"]}"#,
        r#"{"htmlValue":"hello","jsonMLValue":["root",{},42]}"#,
    ] {
        let c: Comment =
            serde_json::from_value(json!({"author":{"name":"Alex"},"content":text})).unwrap();
        assert_eq!(c.rich_text(), None);
        assert_eq!(crate::detail::comment_row(&c, "")["content"], text);
    }
}

#[test]
fn comments_render_markdown_and_keep_source_and_action_metadata() {
    let _host = MockHost::install();
    let text = "**Question** <script>bad()</script> [link](https://example.com)";
    let c:Comment=serde_json::from_value(json!({
        "author":{"name":"Lin","userId":"lin"},"content":text,
        "comment_biz_id":"one","last_edit_time":"2026-10-03T15:00:00Z","last_edit_user":{"name":"Lin"},
        "last_resolved_status_change_time":"2026-10-03T16:00:00Z","last_resolved_status_change_user":{"name":"Sam"},
        "resolved":false,"child_comments_list":[{"author":{"name":"Sam"},"content":"*Reply*"}]
    })).unwrap();
    let row = crate::detail::comment_row(&c, "lin");
    let html = row["html"].as_str().unwrap();
    assert!(html.contains("<strong>Question</strong>"));
    assert!(!html.contains("<script>") && !html.contains("href="));
    assert_eq!(row["content"], text);
    assert_eq!(row["editedBy"], "Lin");
    assert_eq!(row["resolutionBy"], "Sam");
    assert_eq!(row["resolutionAt"], "2026-10-03T16:00:00Z");
    assert!(
        row["replies"][0]["html"]
            .as_str()
            .unwrap()
            .contains("<em>Reply</em>")
    );
    assert!(crate::markdown::render(&"a".repeat(65_535)).is_ok());
    assert!(crate::markdown::render(&"a".repeat(65_536)).is_err());
    assert!(crate::api::validate_description(&"a".repeat(10_001)).is_err());
}

#[test]
fn work_item_hints_never_cross_accounts_or_requests_and_are_revalidated() {
    let (host, api) = wire();
    let mr = api.list(&ListQuery::default(), 1).unwrap().rows.remove(0);
    let mut other = mr.clone();
    other.local_id += 1;
    api.remember_items(&mr, &["good".into(), "removed".into(), "good".into()], None);
    assert_eq!(api.known_items(&mr).unwrap(), ["good", "removed"]);
    assert!(api.known_items(&other).unwrap().is_empty());
    let mut account = api.clone();
    account.uid = "different".into();
    assert!(account.known_items(&mr).unwrap().is_empty());
    account.uid.clone_from(&api.uid);
    account.org = "elsewhere".into();
    assert!(account.known_items(&mr).unwrap().is_empty());
    host.on_fetch(|req|{
        assert_eq!(req.method,"GET");
        if req.url.ends_with("/workitems/good"){return Ok(response(json!({"id":"good","subject":"Receipt"})))}
        assert!(req.url.ends_with("/extRelationRecords?category=codeupMergeRequest"));
        if req.url.contains("/removed/"){return Ok(response(json!([])))}
        assert!(req.url.contains("/good/"));
        Ok(response(json!([{"projectId":"7","businessId":"42","category":"codeupMergeRequest","relationRecordId":"link"}])))
    });
    let before = host.requests().len();
    assert!(api.linked_item(&mr, "unlisted").is_err());
    assert!(api.linked_item(&mr, "removed").unwrap().is_none());
    let (item, relation) = api.linked_item(&mr, "good").unwrap().unwrap();
    assert_eq!(item.subject, "Receipt");
    assert_eq!(relation, "link");
    assert_eq!(host.requests().len() - before, 3);
    assert_eq!(api.known_items(&mr).unwrap(), ["good"]);
}
