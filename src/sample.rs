//! Synthetic wire responses for the offline preview and automated tests.
use crate::ResultOf;
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::cell::RefCell;

thread_local! {
    static CREATED: RefCell<Vec<Value>> = const { RefCell::new(Vec::new()) };
}

pub(crate) const SAMPLE_PARENT: &str = "3d4aca5100000000000000000000000000000000";
pub(crate) const SAMPLE_HEAD: &str = "4a6993bd00000000000000000000000000000000";
const OLD: &str =
    "export function formatPrice(cents: number) {\n  return String(cents / 100);\n}\n";
const NEW: &str = "export function formatPrice(cents: number) {\n  const amount = cents / 100;\n  return amount.toFixed(2);\n}\n";
const V1: &str =
    "export function formatPrice(cents: number) {\n  return (cents / 100).toFixed(2);\n}\n";
fn mr(id: u64, title: &str, branch: &str, author: &str) -> Value {
    json!({"localId":id,"sourceProjectId":7,"targetProjectId":7,"sourceBranch":branch,"targetBranch":"main",
        "createTime":"2026-10-03T08:00:00Z","author":{"name":author,"userId":match id {39=>"me",42=>"lin",_=>"sam"}},"title":title,
        "labels":if id == 42 {json!([{"id":"bug"}])} else {json!([])},
        "status":if id==39{"MERGED"}else{"UNDER_REVIEW"},"conflictCheckStatus":if id==41{"HAS_CONFLICT"}else{"NO_CONFLICT"},"unResolvedCommentCount":1,
        "totalCommentCount":2,"allRequirementsPass":id!=41,
        "description":"Show two decimal places in the order summary. Includes a regression test.",
        "detailUrl":"https://codeup.aliyun.com/","reviewers":[{"name":"Alex","userId":"me","hasReviewed":id==39,"reviewTime":if id==39{Some("2026-10-03T15:00:00Z")}else{None},"reviewOpinionStatus":if id==39{Some("PASS")}else{None}}]})
}
fn repository_labels(search: &str) -> Vec<Value> {
    [
        ("bug", "Bug", "#006AD4", "Unexpected behavior"),
        ("improvement", "Improvement", "#2FA6A4", "Improve existing functionality"),
    ].into_iter()
        .filter(|(_, name, _, _)| name.to_lowercase().contains(search))
        .map(|(id, name, color, description)| json!({ "id": id, "name": name, "color": color, "description": description }))
        .collect()
}

pub fn response(path: &str, body: Option<&str>) -> ResultOf<Value> {
    if path == "/platform/user" {
        return Ok(json!({"id":"me","lastOrganization":"sample"}));
    }
    let (tail, q) = path.split_once('?').unwrap_or((path, ""));
    if tail.ends_with("/repositories/7") || tail.ends_with("/repositories/sample%2Fcart") {
        return Ok(
            json!({"id":7,"defaultBranch":"main","webUrl":"https://codeup.aliyun.com/sample/cart"}),
        );
    }
    if tail.ends_with("/repositories/7/files/tree") {
        let args: std::collections::HashMap<_, _> = form_urlencoded::parse(q.as_bytes()).collect();
        let path = args.get("path").map(|value| value.as_ref()).unwrap_or("");
        let nodes = match path {
            "" => vec![(".Aliyun", "tree", "dir-1"), (".gitlab", "tree", "dir-2")],
            ".Aliyun" => vec![
                ("Pull_Request_Template", "tree", "dir-3"),
                ("Notes.md", "blob", "ignore"),
            ],
            ".Aliyun/Pull_Request_Template" => vec![("Verification.MD", "blob", "template-1")],
            ".gitlab" => vec![("merge_request_templates", "tree", "dir-4")],
            ".gitlab/merge_request_templates" => vec![
                ("DEFAULT.md", "blob", "template-2"),
                ("other.md", "blob", "ignore"),
            ],
            _ => return Err("Unexpected template directory".into()),
        };
        return Ok(Value::Array(nodes.into_iter().map(|(name, kind, id)| {
            let full = if path.is_empty() { name.to_owned() } else { format!("{path}/{name}") };
            json!({"name":name,"path":full,"id":id,"type":kind,"mode":if kind == "tree" {"040000"} else {"100644"}})
        }).collect()));
    }
    if tail.ends_with("/files/.Aliyun%2FPull_Request_Template%2FVerification.MD") {
        return Ok(
            json!({"blobId":"template-1","encoding":"text","content":"## Verification\n\n- [ ] Run the checkout tests.\n"}),
        );
    }
    if tail.ends_with("/projex/organizations/sample/projects:search") {
        return Ok(
            json!([{"id":"checkout","name":"Checkout","customCode":"DEMO"},{"id":"finance","name":"Finance","customCode":"FIN"}]),
        );
    }
    if tail.ends_with("/projex/organizations/sample/workitems:search") {
        let body: Value = serde_json::from_str(body.ok_or("Missing work item search")?)
            .map_err(|e| e.to_string())?;
        return match body["spaceId"].as_str() {
            Some("checkout") => Ok(
                json!([{"id":"sample-item","subject":"Preserve the price precision","serialNumber":"DEMO-42","space":{"name":"Checkout"},"assignedTo":{"name":"Alex"},"categoryId":"Bug"}]),
            ),
            Some("finance") => Ok(
                json!([{"id":"finance-item","subject":"Check the ledger totals","serialNumber":"FIN-3"}]),
            ),
            _ => Err("Unexpected project in sample work item search".into()),
        };
    }
    if let Some((repo, branch)) = tail.split_once("/branches/") {
        let rows = response(&format!("{repo}/branches?search={branch}"), None)?;
        let name = percent_encoding::percent_decode_str(branch).decode_utf8_lossy();
        return rows
            .as_array()
            .and_then(|rows| rows.iter().find(|row| row["name"] == name.as_ref()))
            .cloned()
            .ok_or_else(|| "Unknown sample branch".into());
    }
    if tail.ends_with("/branches") {
        let search = q
            .split('&')
            .find_map(|pair| pair.strip_prefix("search="))
            .unwrap_or("");
        let search = percent_encoding::percent_decode_str(search).decode_utf8_lossy();
        let branches = ["main", "fix/price-format", "feature/checkout", "release"];
        return Ok(Value::Array(
            branches
                .into_iter()
                .filter(|b| b.contains(search.as_ref()))
                .map(|name| json!({
                    "name": name, "defaultBranch": name == "main",
                    "commit": {
                        "id": if name == "main" { SAMPLE_PARENT } else { SAMPLE_HEAD },
                        "title": if name == "main" { "Update the order summary" } else { "Keep two decimal places in order totals" },
                        "authorName": if name == "main" { "Sam" } else { "Lin" },
                        "committedDate": "2026-12-11T10:18:00Z"
                    }
                }))
                .collect(),
        ));
    }
    if tail.ends_with("/repositories/7/members") {
        return Ok(json!([
            {"memberType":"USERS","state":"active","userId":"lin","name":"Lin"},
            {"memberType":"USERS","state":"active","userId":"sam","name":"Sam"},
            {"memberType":"USERS","state":"active","userId":"me","name":"Alex"},
            {"memberType":"TEAMS","teamId":"team","name":"Team"}
        ]));
    }
    if tail.ends_with("/members:search") {
        let filter: Value = serde_json::from_str(body.ok_or("Missing member search")?)
            .map_err(|e| e.to_string())?;
        let term = filter["query"].as_str().unwrap_or("").to_lowercase();
        let members = [("lin", "Lin"), ("sam", "Sam"), ("me", "Alex")];
        return Ok(Value::Array(
            members
                .into_iter()
                .filter(|(_, name)| name.to_lowercase().contains(&term))
                .map(|(id, name)| json!({"userId":id,"name":name,"username":id}))
                .collect(),
        ));
    }
    if tail.ends_with("/repositories/7/labels") {
        let search = form_urlencoded::parse(q.as_bytes())
            .find_map(|(key, value)| (key == "search").then(|| value.to_lowercase()))
            .unwrap_or_default();
        return Ok(Value::Array(repository_labels(&search)));
    }
    if tail.ends_with("/workitems/sample-item") {
        return Ok(
            json!({"id":"sample-item","subject":"Preserve the price precision","serialNumber":"DEMO-42"}),
        );
    }
    let label_mr = tail
        .split_once("/changeRequests/")
        .and_then(|(_, suffix)| suffix.strip_suffix("/labels"))
        .and_then(|s| s.parse::<u64>().ok());
    if let (Some(id), Some(body)) = (label_mr, body) {
        return CREATED.with(|created| {
            let mut created = created.borrow_mut();
            let mr = created
                .iter_mut()
                .find(|mr| mr["localId"] == id)
                .ok_or("Missing sample MR")?;
            let data: Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
            let ids = data["label_id_list"]
                .as_array()
                .ok_or("Missing sample label IDs")?;
            let labels = mr["labels"].as_array_mut().ok_or("Missing sample labels")?;
            for id in ids {
                if !labels.iter().any(|label| label["id"] == *id) {
                    labels.push(json!({"id":id,"name":id}));
                }
            }
            Ok(json!({"result":true}))
        });
    }
    if tail.ends_with("/repositories/7/changeRequests")
        && let Some(body) = body
    {
        let data: Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
        return CREATED.with(|created| {
            let mut created = created.borrow_mut();
            let id = 43 + created.len() as u64;
            let mut result = mr(
                id,
                data["title"].as_str().ok_or("Missing sample title")?,
                data["sourceBranch"]
                    .as_str()
                    .ok_or("Missing sample source branch")?,
                "Alex",
            );
            result["author"]["userId"] = json!("me");
            result["description"] = data["description"].clone();
            result["workItemIds"] = data["workItemIds"].clone();
            result["triggerAIReviewRun"] = data["triggerAIReviewRun"].clone();
            result["labels"] = json!([]);
            if result["title"]
                .as_str()
                .is_some_and(|title| title.to_ascii_lowercase().starts_with("[wip]"))
            {
                result["status"] = json!("UNDER_DEV");
            }
            result["targetBranch"] = data["targetBranch"].clone();
            result["reviewers"] = Value::Array(
                data["reviewerUserIds"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|id| {
                        let name = if id == "lin" { "Lin" } else { "Sam" };
                        json!({"userId":id,"name":name,"hasReviewed":false})
                    })
                    .collect(),
            );
            created.push(result.clone());
            Ok(result)
        });
    }
    let mut items =
        CREATED.with(|created| created.borrow().iter().rev().cloned().collect::<Vec<_>>());
    items.extend([
        mr(42, "订单金额保留两位小数", "fix/price-format", "Lin"),
        mr(41, "更新结算页文案", "feature/checkout", "Sam"),
        mr(39, "购物车空状态", "ui/empty-cart", "Alex"),
    ]);
    if let Some(id) = label_mr {
        let labels = items
            .iter()
            .find(|mr| mr["localId"] == id)
            .ok_or("Missing sample MR")?["labels"]
            .as_array()
            .ok_or("Missing sample labels")?;
        let catalog = repository_labels("");
        return labels
            .iter()
            .map(|label| {
                catalog
                    .iter()
                    .find(|entry| entry["id"] == label["id"])
                    .cloned()
                    .ok_or_else(|| "Unknown sample label".to_owned())
            })
            .collect::<Result<Vec<_>, _>>()
            .map(Value::Array);
    }
    if tail.ends_with("/changeRequests") {
        let args: std::collections::HashMap<_, _> = form_urlencoded::parse(q.as_bytes()).collect();
        let arg = |k: &str| args.get(k).map(|s| s.as_ref());
        let page = arg("page")
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(1);
        let size = arg("perPage")
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(20);
        if arg("sort") == Some("asc") {
            items.reverse();
        }
        let timestamp = |s: &str| chrono::DateTime::parse_from_rfc3339(s).ok();
        let start = arg("createdAfter").and_then(timestamp);
        let end = arg("createdBefore").and_then(timestamp);
        return Ok(Value::Array(
            items
                .into_iter()
                .filter(|v| {
                    let matches_any = |param, field: &str, key: &str| {
                        arg(param).is_none_or(|ids| {
                            v[field].as_array().is_some_and(|rows| {
                                rows.iter().any(|r| ids.split(',').any(|id| r[key] == id))
                            })
                        })
                    };
                    let created = v["createTime"].as_str().and_then(timestamp);
                    start.is_none_or(|s| created.is_some_and(|d| d >= s))
                        && end.is_none_or(|e| created.is_some_and(|d| d <= e))
                        && arg("authorIds")
                            .is_none_or(|ids| ids.split(',').any(|id| v["author"]["userId"] == id))
                        && matches_any("reviewerIds", "reviewers", "userId")
                        && matches_any("labelIds", "labels", "id")
                        && arg("search").is_none_or(|s| v["title"].as_str().unwrap().contains(s))
                        && match arg("state") {
                            Some("opened") => v["status"] != "MERGED" && v["status"] != "CLOSED",
                            Some("merged") => v["status"] == "MERGED",
                            Some("closed") => v["status"] == "CLOSED",
                            _ => true,
                        }
                })
                .skip(page.saturating_sub(1) * size)
                .take(size)
                .collect(),
        ));
    }
    if let Some(m) = items
        .into_iter()
        .find(|v| tail.ends_with(&format!("/changeRequests/{}", v["localId"])))
    {
        return Ok(m);
    }
    if tail.ends_with("/diffs/patches") {
        let mut versions = json!([
            {"createTime":"2026-10-03T10:00:00Z","versionNo":2,"commitId":"source2","patchSetBizId":"s2","relatedMergeItemType":"MERGE_SOURCE"},
            {"createTime":"2026-10-03T08:02:00Z","versionNo":1,"commitId":"target","patchSetBizId":"t1","relatedMergeItemType":"MERGE_TARGET"},
            {"createTime":"2026-10-03T08:01:00Z","versionNo":1,"commitId":"source1","patchSetBizId":"s1","relatedMergeItemType":"MERGE_SOURCE"}
        ]);
        if tail.contains("/41/") {
            versions.as_array_mut().unwrap().push(json!({"createTime":"2026-10-03T11:00:00Z","versionNo":3,"commitId":"source3","patchSetBizId":"s3","relatedMergeItemType":"MERGE_SOURCE"}));
        }
        return Ok(versions);
    }
    if tail.ends_with("/diffs/changeTree") {
        let to = match q.split("toPatchSetId=").nth(1) {
            Some("s1") => "source1",
            Some("s2") => "source2",
            Some("s3") => "source3",
            _ => return Err("Unexpected patch".into()),
        };
        let rows = changes("target", to)?;
        return Ok(json!({"count":rows.len(),"changedTreeItems":rows}));
    }
    if tail.ends_with("/compares") {
        let arg = |name: &str| {
            q.split('&')
                .find_map(|s| {
                    s.split_once('=')
                        .filter(|(k, _)| *k == name)
                        .map(|(_, v)| v)
                })
                .ok_or("Missing ref")
        };
        let (from, to) = (arg("from")?, arg("to")?);
        if arg("sourceType").is_ok_and(|value| value == "branch") {
            let mut diffs = changes("target", "source2")?;
            diffs[0]["diff"] = json!(
                "@@ -1,3 +1,4 @@\n export function formatPrice(cents: number) {\n-  return String(cents / 100);\n+  const amount = cents / 100;\n+  return amount.toFixed(2);\n }"
            );
            return Ok(json!({
                "commits": [{"id":SAMPLE_HEAD,"parentIds":[SAMPLE_PARENT],"title":"Keep two decimal places in order totals","authorName":"Lin"}],
                "diffs": diffs
            }));
        }
        if arg("straight")? == "false" {
            let mut commits = vec![
                json!({"id":"source2","title":"补充金额格式测试","authorName":"Lin","parentIds":["source1"]}),
                json!({"id":"source1","title":"统一金额精度","authorName":"Lin","parentIds":["target"]}),
            ];
            if to == "source3" {
                commits.insert(0,json!({"id":"source3","title":"调整结算页文案","authorName":"Sam","parentIds":["source2"]}));
            }
            return Ok(json!({"commits":commits}));
        }
        let mut diffs = changes(from, to)?;
        for item in &mut diffs {
            for (a, b) in [
                ("oldObjectId", "oldId"),
                ("newObjectId", "newId"),
                ("isBinary", "binary"),
            ] {
                item[b] = item[a].take();
                item.as_object_mut().unwrap().remove(a);
            }
        }
        return Ok(json!({"diffs":diffs}));
    }
    if tail.contains("/files/") {
        let (id, txt) = if tail.contains("legacy") {
            ("legacy", "export const precision = 0;\n")
        } else if tail.contains("tests") {
            (
                "test",
                "import { formatPrice } from '../src/cart/price';\nexpect(formatPrice(510)).toBe('5.10');\n",
            )
        } else {
            match q.strip_prefix("ref=").ok_or("Missing ref")? {
                "target" | SAMPLE_PARENT => ("old", OLD),
                "source1" => ("v1", V1),
                "source2" | SAMPLE_HEAD => ("new", NEW),
                "source3" => ("v3", V3),
                _ => return Err("Unexpected ref".into()),
            }
        };
        return Ok(json!({"blobId":id,"encoding":"base64","content":STANDARD.encode(txt)}));
    }
    if tail.ends_with("/ciCheckList") {
        if tail.contains("/41/") {
            return Ok(
                json!({"status":"FAIL","checkStatInfo":{"successCount":1,"failureCount":1,"runningCount":1},
            "checkList":[{"taskName":"Code scan","state":"FAIL","required":true,"consumeTime":"48 s","blockerCount":1,"criticalCount":2,"majorCount":0,"gateList":[{"gateType":"blocker_count","mathSymbols":"<=","ruleCount":0}]},{"taskName":"Unit tests","state":"PASS","required":true,"pipelineId":761,"consumeTime":"1 min 12 s"}],
            "commitStatuses":[{"context":"UI tests","state":"running","required":false,"description":"Testing checkout"}]}),
            );
        }
        return Ok(
            json!({"status":"PASS","checkStatInfo":{"successCount":1,"failureCount":0,"runningCount":0},"checkList":[{"taskName":"Unit tests","state":"PASS","required":true,"pipelineId":718,"consumeTime":"1 min 18 s"}]}),
        );
    }
    if tail.ends_with("/comments/list") {
        let query: Value = serde_json::from_str(body.ok_or("Missing comment query")?)
            .map_err(|e| e.to_string())?;
        if query["state"] != "OPENED" {
            return Err("Unexpected comment state".into());
        }
        let version = if tail.contains("/41/") { 3 } else { 2 };
        return match (query["comment_type"].as_str(), query["resolved"].as_bool()) {
            (Some("INLINE_COMMENT"), Some(false)) => Ok(
                json!([{"author":{"name":"Lin"},"filePath":"src/cart/price.ts","comment_biz_id":"price-question","from_patchset_biz_id":"t1","to_patchset_biz_id":format!("s{version}"),"line_number":2,"related_patchset":{"patchSetBizId":format!("s{version}"),"versionNo":version},"comment_time":"2026-10-03T12:00:00Z","content":"金额为零时也保留两位小数吗？","resolved":false}]),
            ),
            (Some("GLOBAL_COMMENT"), Some(true)) => Ok(
                json!([{"author":{"name":"Sam"},"comment_time":"2026-10-03T13:00:00Z","last_resolved_status_change_time":"2026-10-03T13:15:00Z","last_resolved_status_change_user":{"name":"Sam"},"content":"已补充回归测试。","resolved":true}]),
            ),
            (Some("INLINE_COMMENT" | "GLOBAL_COMMENT"), Some(_)) => Ok(json!([])),
            _ => Err("Missing comment type or resolution".into()),
        };
    }
    Err("No matching sample request".into())
}

const V3: &str = "export function formatPrice(cents: number) {\n  const amount = cents / 100;\n  return 'Total: ' + amount.toFixed(2);\n}\n";
fn changes(from: &str, to: &str) -> ResultOf<Vec<Value>> {
    let snapshot = |sha: &str| match sha {
        "target" | SAMPLE_PARENT => Ok(["old", "", "legacy"]),
        "source1" => Ok(["v1", "", ""]),
        "source2" | SAMPLE_HEAD => Ok(["new", "test", ""]),
        "source3" => Ok(["v3", "test", ""]),
        _ => Err("Unknown sample commit"),
    };
    let a = snapshot(from)?;
    let b = snapshot(to)?;
    let mut rows = Vec::new();
    for (i, path) in [
        "src/cart/price.ts",
        "tests/price.test.ts",
        "src/cart/legacy.ts",
    ]
    .iter()
    .enumerate()
    {
        if a[i] == b[i] {
            continue;
        }
        let lines = |blob: &str| match blob {
            "" => 0,
            "test" => 2,
            "new" | "v3" if matches!(a[i], "old" | "v1") || matches!(b[i], "old" | "v1") => 2,
            _ => 1,
        };
        rows.push(json!({"oldPath":path,"newPath":path,"oldObjectId":a[i],"newObjectId":b[i],"newFile":a[i].is_empty(),"deletedFile":b[i].is_empty().to_string(),"renamedFile":"false","isBinary":false,"addLines":lines(b[i]),"delLines":lines(a[i])}));
    }
    Ok(rows)
}
