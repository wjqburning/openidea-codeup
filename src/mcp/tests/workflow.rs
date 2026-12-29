use super::*;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

fn args(h: &MockHost) -> Value {
    let mr = call(h, "mr_get", json!({"number":42})).unwrap();
    json!({"number":42,"revision":mr["revision"]})
}

fn fixture() -> MockHost {
    fixture_with_mr(|_| {})
}

fn fixture_with_mr(edit: impl Fn(&mut Value) + Send + Sync + 'static) -> MockHost {
    let h = host();
    let linked = AtomicBool::new(false);
    h.on_fetch(move |req| {
        let path = req
            .url
            .strip_prefix("https://openapi-rdc.aliyuncs.com/oapi/v1")
            .unwrap();
        let body = req.body.as_deref().map(|b| std::str::from_utf8(b).unwrap());
        let value = if path.ends_with("/comments/list") && body.unwrap().contains("DRAFT") {
            let draft = |id: &str, content: &str| {
                json!({
                    "state":"DRAFT", "comment_biz_id":id, "content":content,
                    "author":{"name":"Alex","userId":"me"}
                })
            };
            json!([
                draft("d1", "publish this"),
                draft("d2", "keep private"),
                draft("d3", "second")
            ])
        } else if path.contains("/extRelationRecords") {
            match req.method.as_str() {
                "POST" => {
                    linked.store(true, Ordering::SeqCst);
                    json!({"id":"r1"})
                }
                "DELETE" => {
                    assert!(path.ends_with("/r1"));
                    linked.store(false, Ordering::SeqCst);
                    json!(true)
                }
                "GET" if linked.load(Ordering::SeqCst) => json!([{
                    "relationRecordId":"r1","businessId":"42",
                    "projectId":"7","category":"codeupMergeRequest"
                }]),
                "GET" => json!([]),
                _ => panic!("Unexpected method"),
            }
        } else if req.method == "POST" && path.ends_with("/repositories/7/labels") {
            json!({"id":"fresh","name":"New","color":"#006AD4"})
        } else if req.method == "POST" && path.ends_with("/labels") {
            let payload: Value = serde_json::from_str(body.unwrap()).unwrap();
            json!({"result":payload["label_id_list"] == json!(["improvement"])})
        } else if path.ends_with("/review")
            || path.ends_with("/person/SUBSCRIBER")
            || req.method == "PUT"
        {
            json!(true)
        } else {
            let mut data = crate::sample::response(path, body).unwrap();
            if data.get("localId").is_some() {
                data["subscribers"] = json!([{"name":"Lin","userId":"lin"}]);
                if req.method == "GET" && path.contains("/changeRequests/") {
                    edit(&mut data);
                }
            }
            data
        };
        Ok(HttpResponse {
            status: 200,
            headers: vec![],
            body: serde_json::to_vec(&value).unwrap(),
        })
    });
    h
}

fn posts(h: &MockHost, tail: &str) -> Vec<Value> {
    h.requests()
        .iter()
        .filter(|r| r.method == "POST" && r.url.ends_with(tail))
        .map(|r| serde_json::from_slice(r.body.as_ref().unwrap()).unwrap())
        .collect()
}

#[test]
fn draft_only_and_review_publish_exactly_the_confirmed_selection() {
    let h = fixture();
    let mut input = args(&h);
    let drafts = call(&h, "mr_draft_list", json!({"number":42})).unwrap();
    let keys = &drafts["items"];
    input["draftKeys"] = json!([keys[0]["key"], keys[2]["key"]]);
    assert_eq!(
        dispatch(&h, "mr_draft_publish", input.clone(), false)["status"],
        "cancelled"
    );
    assert!(posts(&h, "/review").is_empty());
    assert_eq!(
        dispatch(&h, "mr_draft_publish", input.clone(), true)["status"],
        "applied"
    );
    assert!(call(&h, "mr_changes_since_review", json!({"number":42})).is_err());
    input["opinion"] = json!("NOT_PASS");
    input["comment"] = json!("please fix");
    assert_eq!(dispatch(&h, "mr_review", input, true)["status"], "applied");
    assert_eq!(
        posts(&h, "/review"),
        [
            json!({"submitDraftCommentIds":["d1","d3"]}),
            json!({"submitDraftCommentIds":["d1","d3"],"reviewOpinion":"NOT_PASS","reviewComment":"please fix"})
        ]
    );
    let result = call(&h, "mr_changes_since_review", json!({"number":42})).unwrap();
    assert_eq!(result["upToDate"], true);
    assert_eq!(result["items"], json!([]));
}

#[test]
fn edited_draft_after_confirmation_cannot_be_published() {
    let h = host();
    let reads = AtomicUsize::new(0);
    h.on_fetch(move |req| {
        let path = req
            .url
            .strip_prefix("https://openapi-rdc.aliyuncs.com/oapi/v1")
            .unwrap();
        let value = if path.ends_with("/comments/list") {
            let changed = reads.fetch_add(1, Ordering::SeqCst) >= 4;
            json!([{
                "state":"DRAFT", "comment_biz_id":"id",
                "content":if changed{"edited"}else{"old"}, "author":{"name":"Alex","userId":"me"}
            }])
        } else {
            crate::sample::response(path, None).unwrap()
        };
        Ok(HttpResponse {
            status: 200,
            headers: vec![],
            body: serde_json::to_vec(&value).unwrap(),
        })
    });
    let mut input = args(&h);
    let key = call(&h, "mr_draft_list", json!({"number":42})).unwrap()["items"][0]["key"].clone();
    input["draftKeys"] = json!([key, key]);
    assert!(call(&h, "mr_draft_publish", input.clone()).is_err());
    input["draftKeys"] = json!([]);
    assert!(call(&h, "mr_draft_publish", input.clone()).is_err());
    input["draftKeys"] = json!([key]);
    assert_eq!(
        dispatch(&h, "mr_draft_publish", input, true)["status"],
        "error"
    );
    assert!(posts(&h, "/review").is_empty());
}

#[test]
fn since_review_only_uses_an_exact_checkpoint_in_the_same_mr() {
    let h = host();
    let api = Api::connect("sample/cart").unwrap();
    let mr = immediate(api.read_mr_number(&Read::Inline, 41)).unwrap();
    let mut patch = api
        .patches(&mr)
        .unwrap()
        .into_iter()
        .find(|p| p.patch_set_biz_id == "s1")
        .unwrap();
    crate::view::save_checkpoint(&api, &mr, &patch).unwrap();
    let diff = call(&h, "mr_changes_since_review", json!({"number":41})).unwrap();
    assert_eq!(diff["fromPatchSetId"], "s1");
    assert_eq!(diff["toPatchSetId"], "s3");
    assert!(diff["total"].as_u64().unwrap() > 0);
    assert!(call(&h, "mr_changes_since_review", json!({"number":42})).is_err());
    patch.commit_id = "replacement".into();
    crate::view::save_checkpoint(&api, &mr, &patch).unwrap();
    assert!(call(&h, "mr_changes_since_review", json!({"number":41})).is_err());
}

#[test]
fn public_activity_has_versions_votes_and_resolution_without_drafts() {
    let h = fixture();
    let data = call(&h, "mr_activity_list", json!({"number":39})).unwrap();
    assert_eq!(data["snapshotOnly"], true);
    assert_eq!(data["state"], "MERGED");
    let kinds = data["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["kind"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        kinds,
        [
            "created", "version", "version", "version", "comment", "comment", "resolved", "review"
        ]
    );
    assert!(!data.to_string().contains("keep private"));
}

#[test]
fn work_item_relationships_are_checked_before_unlink() {
    let h = fixture();
    let mut input = args(&h);
    input["workItemId"] = json!("sample-item");
    assert_eq!(
        dispatch(&h, "mr_work_item_link", input.clone(), true)["status"],
        "applied"
    );
    let list = call(&h, "mr_work_item_list", json!({"number":42})).unwrap();
    assert_eq!(list["complete"], false);
    assert_eq!(list["items"][0]["relationId"], "r1");
    input["relationId"] = json!("stale");
    assert_eq!(
        dispatch(&h, "mr_work_item_unlink", input.clone(), true)["status"],
        "error"
    );
    input["relationId"] = json!("r1");
    assert_eq!(
        dispatch(&h, "mr_work_item_unlink", input, true)["status"],
        "applied"
    );
    assert_eq!(
        h.requests().iter().filter(|r| r.method == "DELETE").count(),
        1
    );
    assert_eq!(
        call(
            &h,
            "mr_work_item_list",
            json!({"number":42,"workItemIds":["sample-item"]})
        )
        .unwrap()["items"],
        json!([])
    );
}

#[test]
fn confirmed_subscribers_wip_and_repository_label_use_distinct_endpoints() {
    let h = fixture();
    let mut input = args(&h);
    input["subscriberIds"] = json!(["sam"]);
    assert_eq!(
        dispatch(&h, "mr_subscriber_set", input, true)["status"],
        "applied"
    );
    assert_eq!(
        posts(&h, "/person/SUBSCRIBER"),
        [json!({"userIds":["sam"]})]
    );
    let mut wip = args(&h);
    wip["wip"] = json!(true);
    assert_eq!(dispatch(&h, "mr_wip_set", wip, true)["status"], "applied");
    let reqs = h.requests();
    let update = reqs.iter().find(|r| r.method == "PUT").unwrap();
    let body: Value = serde_json::from_slice(update.body.as_ref().unwrap()).unwrap();
    assert_eq!(body, json!({"title":"[WIP] 订单金额保留两位小数"}));
    let label = json!({"name":"New","color":"#006AD4"});
    assert_eq!(
        dispatch(&h, "repo_label_create", label, true)["label"]["id"],
        "fresh"
    );
    assert_eq!(
        posts(&h, "/repositories/7/labels"),
        [json!({"label_name":"New","label_description":"","label_color":"#006AD4"})]
    );
}

#[test]
fn creation_keeps_number_and_original_subscribers_when_label_attachment_fails() {
    let h = fixture();
    let created = dispatch(
        &h,
        "mr_create",
        json!({"sourceBranch":"release","targetBranch":"main",
        "title":"Test","wip":true,"reviewerIds":["sam"],"workItemIds":["sample-item"],"subscriberIds":["me"],"labelIds":["bug"]}),
        true,
    );
    assert_eq!(created["status"], "partial", "{created}");
    assert!(created["number"].is_number());
    assert!(created["errors"]["labels"].is_string());
    assert!(created["errors"]["subscribers"].is_null(), "{created}");
    let sent = posts(&h, "/changeRequests");
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["reviewerUserIds"], json!(["sam"]));
    assert_eq!(sent[0]["workItemIds"], "sample-item");
    assert_eq!(sent[0]["title"], "[wip] Test");
    assert_eq!(
        posts(&h, "/person/SUBSCRIBER"),
        [json!({"userIds":["lin","me"]})]
    );
}

#[test]
fn creation_with_ai_review_and_followups_succeeds_once() {
    let h = fixture();
    let created = dispatch(
        &h,
        "mr_create",
        json!({
            "sourceBranch":"release", "targetBranch":"main", "title":"Test",
            "triggerAiReview":true, "reviewerIds":["sam"], "workItemIds":["sample-item"],
            "subscriberIds":["me"], "labelIds":["improvement"]
        }),
        true,
    );
    assert_eq!(created["status"], "applied", "{created}");
    assert!(created["number"].is_number());
    let sent = posts(&h, "/changeRequests");
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["triggerAIReviewRun"], true);
    assert_eq!(sent[0]["title"], "Test");
    assert_eq!(
        posts(&h, "/labels"),
        [json!({"label_id_list":["improvement"]})]
    );
    assert_eq!(
        posts(&h, "/person/SUBSCRIBER"),
        [json!({"userIds":["lin","me"]})]
    );
}

fn create_during_transition(state: &'static str, target: &'static str) -> (Value, Vec<Value>) {
    let h = fixture_with_mr(move |data| {
        data["status"] = json!(state);
        data["targetBranch"] = json!(target);
    });
    let receipt = dispatch(
        &h,
        "mr_create",
        json!({"sourceBranch":"release","targetBranch":"main",
            "title":"Test","subscriberIds":["me"]}),
        true,
    );
    assert_eq!(posts(&h, "/changeRequests").len(), 1, "{receipt}");
    (receipt, posts(&h, "/person/SUBSCRIBER"))
}

#[test]
fn creation_preserves_subscribers_when_the_mr_becomes_merge_ready() {
    let (receipt, sent) = create_during_transition("TO_BE_MERGED", "main");
    assert_eq!(receipt["status"], "applied", "{receipt}");
    assert_eq!(sent, [json!({"userIds":["lin","me"]})]);
}

#[test]
fn creation_does_not_subscribe_to_a_closed_mr() {
    let (receipt, sent) = create_during_transition("CLOSED", "main");
    assert_eq!(receipt["status"], "partial");
    assert!(receipt["errors"]["subscribers"].is_string());
    assert!(sent.is_empty());
}

#[test]
fn creation_does_not_subscribe_to_a_retargeted_mr() {
    let (receipt, sent) = create_during_transition("TO_BE_MERGED", "other");
    assert_eq!(receipt["status"], "partial");
    assert!(receipt["errors"]["subscribers"].is_string());
    assert!(sent.is_empty());
}

#[test]
fn subscribers_changed_after_preview_are_not_overwritten() {
    let reads = AtomicUsize::new(0);
    let h = fixture_with_mr(move |data| {
        if reads.fetch_add(1, Ordering::SeqCst) < 2 {
            data["subscribers"] = json!([]);
        }
    });
    let mut input = args(&h);
    input["subscriberIds"] = json!(["sam"]);
    assert_eq!(
        dispatch(&h, "mr_subscriber_set", input, true)["status"],
        "error"
    );
    assert!(posts(&h, "/person/SUBSCRIBER").is_empty());
}

#[test]
fn removing_wip_clears_repeated_prefixes_only() {
    let h = fixture_with_mr(|data| {
        data["title"] = json!("[WIP] [wip] Example [WIP]");
        data["status"] = json!("UNDER_DEV");
    });
    let mut input = args(&h);
    input["wip"] = json!(false);
    let receipt = dispatch(&h, "mr_wip_set", input, true);
    assert_eq!(receipt["status"], "applied", "{receipt}");
    let reqs = h.requests();
    let update = reqs.iter().find(|r| r.method == "PUT").unwrap();
    let body: Value = serde_json::from_slice(update.body.as_ref().unwrap()).unwrap();
    assert_eq!(body, json!({"title":"Example [WIP]"}));
}
