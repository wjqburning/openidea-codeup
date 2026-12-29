mod collaboration;
pub(crate) mod web_views;
use super::{
    api::{Api, Publication, remote_path},
    model::*,
    report, sample,
    tree::Files,
};
use openidea_plugin::{HttpResponse, mock::MockHost};

#[test]
fn markdown_hides_template_hints_but_keeps_examples_and_tables() {
    let html = crate::markdown::render(
        "## Goal\n<!--\nhint one\n\nhint two\n-->\n\n<!--- hint three -->\n\n\
         | Before | After |\n| --- | --- |\n| | |\n\n* [ ] Done <!-- hint four -->\n\n\
         ## Example\n\n`<!-- literal -->`\n\n<script>bad()</script>",
    )
    .unwrap();
    assert!(!html.contains("hint"), "{html}");
    assert!(html.contains("<table>") && html.contains("checkbox"));
    assert!(html.contains("&lt;!-- literal --&gt;"));
    assert!(html.contains("&lt;script&gt;") && !html.contains("<script>"));
}

pub(crate) fn wire() -> (MockHost, Api) {
    wire_with_budget(None, 5000)
}

fn wire_with_budget(answer_ms: Option<u32>, interrupt_ms: u32) -> (MockHost, Api) {
    let host = MockHost::install().with_capabilities(&[
        "secrets",
        "net:openapi-rdc.aliyuncs.com",
        "storage",
    ]);
    host.set_call_budget(answer_ms, interrupt_ms);
    host.set_secret("token", "test-only");
    host.on_fetch(|req| {
        let path = req
            .url
            .strip_prefix("https://openapi-rdc.aliyuncs.com/oapi/v1")
            .unwrap();
        let body = req.body.as_deref().map(|s| std::str::from_utf8(s).unwrap());
        let obj = sample::response(path, body).unwrap();
        Ok(HttpResponse {
            status: 200,
            headers: vec![],
            body: serde_json::to_vec(&obj).unwrap(),
        })
    });
    let api = Api::connect("sample/cart").unwrap();
    (host, api)
}
#[test]
fn open_command_reveals_the_web_inbox() {
    use openidea_plugin::Plugin;
    let host = MockHost::install();
    super::Codeup
        .run_command("open", &host.invocation(), None)
        .unwrap();
    assert_eq!(host.revealed_views(), ["codeup"]);
}

#[test]
fn saved_status_is_scoped_to_the_account_organization_and_repository() {
    use super::inbox::RequestList;
    let (_host, mut api) = wire();
    let mut list = RequestList::restore(&api, Filter::All).unwrap();
    let closed = list.choose("openidea.choice.off.closed").unwrap();
    list.apply(&api, closed.clone()).unwrap();
    let initial = (api.org.clone(), api.uid.clone(), api.repo);
    for (org, uid, repo) in [
        ("other".to_owned(), initial.1.clone(), initial.2),
        (initial.0.clone(), "other".to_owned(), initial.2),
        (initial.0.clone(), initial.1.clone(), 8),
    ] {
        (api.org, api.uid, api.repo) = (org, uid, repo);
        assert_eq!(
            RequestList::restore(&api, Filter::All).unwrap().query,
            ListQuery::opened(Filter::All)
        );
    }
    (api.org, api.uid, api.repo) = initial;
    assert_eq!(
        RequestList::restore(&api, Filter::All).unwrap().query,
        closed
    );
}

#[test]
fn inbox_never_queries_an_entire_organization() {
    let (host, api) = wire();
    let before = host.requests().len();
    for invalid in ["", "  ", "0", "00", " 0 ", "7"] {
        assert!(Api::connect(invalid).is_err());
    }
    assert_eq!(host.requests().len(), before);
    let query = ListQuery::opened(Filter::Mine);
    api.list(&query, 1).unwrap();
    api.state_total(&query, ListState::Opened).unwrap();
    super::inbox::RequestList::restore(&api, Filter::All).unwrap();
    let requests = host.requests();
    assert!(requests.len() >= before + 3);
    for request in &requests[before..] {
        assert!(request.url.split('&').any(|pair| pair == "projectIds=7"));
    }
}

#[test]
fn detail_updates_recheck_membership_and_only_repeat_search_when_needed() {
    use super::inbox::RequestList;
    let (host, api) = wire();
    let mut query = ListQuery::opened(Filter::All);
    query.kinds = vec!["UNDER_REVIEW".into()];
    let mut list = RequestList::fetch(&api, query).unwrap();
    let before = host.requests().len();
    let mr = list.rows[0].clone();
    let contains = |list: &RequestList| list.rows.iter().any(|row| row.identity() == mr.identity());
    let mut draft = mr.clone();
    draft.status = Some("UNDER_DEV".into());
    assert!(!list.sync_detail(&mr, &draft, &api.uid));
    assert!(!contains(&list));
    assert!(!list.sync_detail(&draft, &mr, &api.uid));
    assert!(contains(&list));
    assert!(!list.sync_detail(&mr, &mr, &api.uid));
    assert_eq!(
        list.rows
            .iter()
            .filter(|row| row.identity() == mr.identity())
            .count(),
        1
    );

    list.query.labels = vec![Choice {
        id: "needs-review".into(),
        name: "Review".into(),
    }];
    let mut tagged = mr.clone();
    tagged.labels = Some(vec![LabelRef {
        id: "needs-review".into(),
    }]);
    let mut untagged = mr.clone();
    untagged.labels = Some(vec![]);
    assert!(!list.sync_detail(&tagged, &untagged, &api.uid));
    assert!(!contains(&list));
    assert!(!list.sync_detail(&untagged, &tagged, &api.uid));
    assert!(contains(&list));

    list.query.search = "receipt".into();
    assert!(!list.sync_detail(&tagged, &tagged, &api.uid));
    let mut renamed = tagged.clone();
    renamed.title = "Updated receipt".into();
    assert!(list.sync_detail(&tagged, &renamed, &api.uid));
    assert_eq!(host.requests().len(), before);
}

#[test]
fn inbox_restores_only_successful_status_changes_for_the_same_scope() {
    use super::inbox::RequestList;
    let (host, api) = wire();
    let mut mine = RequestList::restore(&api, Filter::Mine).unwrap();
    assert_eq!(mine.query, ListQuery::opened(Filter::Mine));
    let merged = mine.choose("openidea.choice.off.merged").unwrap();
    mine.apply(&api, merged.clone()).unwrap();
    let mut reopened = RequestList::restore(&api, Filter::Mine).unwrap();
    assert_eq!(reopened.query, merged);
    for scope in [Filter::All, Filter::Pending] {
        assert_eq!(
            RequestList::restore(&api, scope).unwrap().query,
            ListQuery::opened(scope)
        );
    }
    let reset = reopened.choose("reset").unwrap();
    reopened.apply(&api, reset).unwrap();
    assert_eq!(
        RequestList::restore(&api, Filter::Mine).unwrap().query,
        ListQuery::opened(Filter::Mine)
    );
    host.on_fetch(|_| Err(openidea_plugin::Error::Failed("offline".into())));
    let before = host.tasks().len();
    let requests = host.requests().len();
    assert!(reopened.apply(&api, merged).is_err());
    assert_eq!(host.requests().len(), requests + 1);
    assert_eq!(host.tasks().len(), before + 1);
    assert!(host.tasks().iter().all(|task| task.ended));
    assert_eq!(reopened.query.state, ListState::Opened);
    assert_eq!(host.storage().into_values().collect::<Vec<_>>(), ["opened"]);
}

#[test]
fn remote_matching_is_host_specific() {
    for remote in [
        "https://codeup.aliyun.com/team/repo.git",
        "git@codeup.aliyun.com:team/repo.git",
        "ssh://git@codeup.aliyun.com:22/team/repo",
    ] {
        assert_eq!(remote_path(remote), Some("team/repo"));
    }
    for remote in [
        "https://codeup.aliyun.com.evil/foo/bar",
        "git@github.com:o/r",
        "https://codeup.aliyun.com/a/../b",
    ] {
        assert!(remote_path(remote).is_none());
    }
}
#[test]
fn project_connection_uses_only_current_remotes_even_with_legacy_settings() {
    let host = MockHost::install().with_capabilities(&[
        "project.read",
        "vcs.read",
        "secrets",
        "net:openapi-rdc.aliyuncs.com",
    ]);
    host.set_secret("token", "test-only");
    host.set_project_root(Some("/demo"));
    host.on_fetch(|request| {
        let path = request
            .url
            .strip_prefix("https://openapi-rdc.aliyuncs.com/oapi/v1")
            .unwrap();
        let body = match path {
            "/platform/user" => r#"{"id":"me","lastOrganization":"team"}"#,
            "/codeup/organizations/team/repositories/team%2Ffirst" => r#"{"id":7}"#,
            "/codeup/organizations/team/repositories/team%2Fsecond" => r#"{"id":8}"#,
            "/codeup/organizations/team/repositories/team%2Fmissing" => {
                return Err(openidea_plugin::Error::Failed("offline".into()));
            }
            path if path.starts_with("/codeup/organizations/team/changeRequests?") => "[]",
            _ => panic!("Unexpected request {path}"),
        };
        Ok(HttpResponse {
            status: 200,
            headers: vec![],
            body: body.as_bytes().to_vec(),
        })
    });
    let github = ("origin", "https://github.com/example/repo.git");
    let upstream = ("upstream", "https://codeup.aliyun.com/team/second.git");
    let origin = ("origin", "git@codeup.aliyun.com:team/first.git");
    let connect = || Api::for_project(&host.invocation()).unwrap().unwrap();
    host.set_vcs_remotes(&[upstream, origin]);
    let first = connect();
    assert_eq!(first.repo, 7);
    assert!(first.same_scope(&connect()));
    host.set_vcs_remotes(&[github, upstream]);
    let second = connect();
    assert_eq!(second.repo, 8);
    assert!(!first.same_scope(&second));
    let query = ListQuery::opened(Filter::Mine);
    second.list(&query, 1).unwrap();
    assert!(host.requests().last().unwrap().url.contains("projectIds=8"));
    host.set_vcs_remotes(&[("origin", "https://codeup.aliyun.com/team/missing.git")]);
    assert!(Api::for_project(&host.invocation()).is_err());
    let before = host.requests().len();
    for remotes in [&[github][..], &[]] {
        host.set_vcs_remotes(remotes);
        assert!(Api::for_project(&host.invocation()).unwrap().is_none());
    }
    assert_eq!(host.requests().len(), before);
    host.set_setting("repository", r#""7""#);
    host.set_setting("organization", r#""different""#);
    assert!(Api::for_project(&host.invocation()).unwrap().is_none());
    assert_eq!(host.requests().len(), before);
    host.set_vcs_remotes(&[upstream]);
    assert!(second.same_scope(&connect()));
    host.set_vcs_remotes(&[origin]);
    assert!(first.same_scope(&connect()));
}

#[test]
fn scope_auth_filters_and_read_only_endpoints() {
    let (host, api) = wire();
    let before = host.requests().len();
    let super::api::RequestPage {
        rows: mut list,
        more,
        ..
    } = api.list(&ListQuery::opened(Filter::Pending), 1).unwrap();
    assert!(!more);
    assert_eq!(list.len(), 2);
    assert_eq!(
        api.list(
            &ListQuery {
                scope: Filter::Mine,
                ..Default::default()
            },
            1
        )
        .unwrap()
        .rows[0]
            .local_id,
        39
    );
    assert_eq!(
        api.list(
            &ListQuery {
                search: "金额".into(),
                ..Default::default()
            },
            1
        )
        .unwrap()
        .rows
        .len(),
        1
    );
    let m = api.detail(&list.remove(0)).unwrap();
    let pair = Pair::latest(&api.patches(&m).unwrap()).unwrap();
    let report = report::overview(&api, &m, &pair);
    assert_eq!(report["tasks"][0]["name"], "Unit tests");
    assert_eq!(report["tasks"][0]["state"], "PASS");
    let ov = report.to_string();
    assert!(ov.contains("Unit tests") && ov.contains("PASS") && ov.contains("NO_CONFLICT"));
    assert_eq!(api.comments(&m, false).unwrap().len(), 2);
    let progress = host.tasks().pop().unwrap();
    assert!(progress.ended);
    assert_eq!(
        progress.reports,
        (1..=4)
            .map(|step| (step, Some(4), None))
            .collect::<Vec<_>>()
    );
    let c = api.comments(&m, true).unwrap();
    assert_eq!(c.len(), 1);
    assert!(report::comments(&c).contains("price.ts:2"));
    for r in host.requests() {
        assert!(
            r.headers
                .contains(&("x-yunxiao-token".into(), "test-only".into()))
        );
        assert!(r.method == "GET" || (r.method == "POST" && r.url.ends_with("/comments/list")));
    }
    assert!(
        host.requests()[before]
            .url
            .contains("projectIds=7&reviewerIds=me&state=opened")
    );
    assert!(host.requests()[before + 2].url.contains("search=%"));
    assert!(m.url().is_ok());
}
#[test]
fn regroup_and_locate_preserve_identity_but_new_version_does_not() {
    let (_host, api) = wire();
    let m = api.list(&ListQuery::default(), 1).unwrap().rows.remove(0);
    let versions = api.patches(&m).unwrap();
    let p = Pair::latest(&versions).unwrap();
    assert_eq!(p.right.version_no, 2);
    let mut tree = Files::new(&api.org, &m, p.range(), api.tree(&m, &p).unwrap()).unwrap();
    let rows = tree.rows();
    assert!(
        rows.iter()
            .any(|r| r.label == "src/cart" && r.parent.is_none())
    );
    let row = rows.iter().find(|e| e.label == "price.ts").unwrap();
    let key = row.key.clone();
    tree.collapse_all();
    assert!(tree.collapsed.contains("d:src/cart"));
    tree.locate(&key).unwrap();
    assert!(!tree.collapsed.contains("d:src/cart"));
    tree.flat = true;
    assert!(
        tree.rows()
            .iter()
            .any(|e| e.key == key && e.parent.is_none())
    );
    let incremental = Pair::select(
        &versions,
        &versions[2].patch_set_biz_id,
        &p.right.patch_set_biz_id,
    )
    .unwrap();
    let mut files = Files::new(
        &api.org,
        &m,
        incremental.range(),
        api.tree(&m, &incremental).unwrap(),
    )
    .unwrap();
    assert!(files.locate(&key).is_err());
    assert!(
        api.diff(&m, incremental.range(), &files.changes[0])
            .unwrap()
            .left
            .unwrap()
            .contains("toFixed")
    );
}
#[test]
fn missing_sides_binary_and_mismatched_objects() {
    let (host, api) = wire();
    let m = api.list(&ListQuery::default(), 1).unwrap().rows.remove(0);
    let pair = Pair::latest(&api.patches(&m).unwrap()).unwrap();
    let mut changes = api.tree(&m, &pair).unwrap();
    let before = host.requests().len();
    let diff = api.diff(&m, pair.range(), &changes[0]).unwrap();
    assert!(diff.left.unwrap().contains("String("));
    assert!(diff.right.unwrap().contains("toFixed"));
    assert!(
        api.diff(&m, pair.range(), &changes[1])
            .unwrap()
            .left
            .is_none()
    );
    assert!(
        api.diff(&m, pair.range(), &changes[2])
            .unwrap()
            .right
            .is_none()
    );
    assert_eq!(host.requests().len() - before, 4);
    changes[0].is_binary = true;
    assert!(api.diff(&m, pair.range(), &changes[0]).is_err());
    assert_eq!(host.requests().len() - before, 4);
    changes[0].is_binary = false;
    changes[0].old_object_id = Some("different-base".into());
    assert!(
        api.diff(&m, pair.range(), &changes[0])
            .unwrap_err()
            .contains("snapshot")
    );
}
#[test]
fn no_token_and_denied_requests_do_not_expose_data() {
    let host = MockHost::install().with_capabilities(&["secrets", "net:openapi-rdc.aliyuncs.com"]);
    assert!(Api::connect("sample/cart").is_err());
    assert!(host.requests().is_empty());
    host.set_secret("token", "test-only");
    host.on_fetch(|_| {
        Ok(HttpResponse {
            status: 403,
            headers: vec![],
            body: b"private response".to_vec(),
        })
    });
    let e = Api::connect("sample/cart").err().unwrap();
    assert!(e.contains("403") && !e.contains("private") && !e.contains("test-only"));
}

#[test]
fn renamed_file_uses_separate_encoded_paths_and_repo_ids() {
    let (host, api) = wire();
    let mut m = api.list(&ListQuery::default(), 1).unwrap().rows.remove(0);
    m.source_project_id = 8;
    let p = Pair::latest(&api.patches(&m).unwrap()).unwrap();
    let mut c = api.tree(&m, &p).unwrap().remove(0);
    c.renamed_file = true;
    c.old_path = Some("lib/a #1.ts".into());
    c.new_path = Some("src/a+.ts".into());
    assert_eq!(c.summary(), "← lib/a #1.ts · +2 −1");
    let diff = api.diff(&m, p.range(), &c).unwrap();
    assert_ne!(diff.left, diff.right);
    let req = host.requests();
    assert!(
        req[req.len() - 2]
            .url
            .ends_with("repositories/7/files/lib%2Fa%20%231.ts?ref=target")
    );
    assert!(
        req.last()
            .unwrap()
            .url
            .ends_with("repositories/8/files/src%2Fa%2B.ts?ref=source2")
    );
    m.detail_url = "https://codeup.aliyun.com.attacker.invalid/".into();
    assert!(m.url().is_err());
}
#[test]
fn truncated_trees_and_duplicate_comparisons_are_errors() {
    let (host, api) = wire();
    let m = api.list(&ListQuery::default(), 1).unwrap().rows.remove(0);
    let p = Pair::latest(&api.patches(&m).unwrap()).unwrap();
    let one = api.tree(&m, &p).unwrap().remove(0);
    let two = api.tree(&m, &p).unwrap().remove(0);
    assert!(Files::new(&api.org, &m, p.range(), vec![one, two]).is_err());
    host.on_fetch(|_| {
        Ok(HttpResponse {
            status: 200,
            headers: vec![],
            body: br#"{"count":1,"changedTreeItems":[]}"#.to_vec(),
        })
    });
    assert!(api.tree(&m, &p).is_err());
}

#[test]
fn discussion_merges_resolved_races_without_collapsing_anonymous_comments() {
    use serde_json::json;
    let (host, api) = wire();
    let mr = api.list(&ListQuery::default(), 1).unwrap().rows.remove(0);
    host.on_fetch(|req|{
        let body:serde_json::Value=serde_json::from_slice(req.body.as_deref().unwrap()).unwrap();
        let rows=if body["comment_type"]=="INLINE_COMMENT"{
            json!([{"author":{"name":"A"},"content":"thread","comment_biz_id":"1",
            "comment_time":"2026-10-03T12:00:00Z","resolved":body["resolved"],
            "last_resolved_status_change_time":if body["resolved"]==true{"2026-10-03T12:10:00Z"}else{"2026-10-03T12:05:00Z"}}])
        }else{
            json!([{"author":{"name":"A"},"content":"anonymous","comment_time":"2026-10-03T11:00:00Z"}])
        };
        Ok(HttpResponse{status:200,headers:vec![],body:serde_json::to_vec(&rows).unwrap()})
    });
    let rows = api.comments(&mr, false).unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[2].resolved, Some(true));
    assert_eq!(rows[0].content, "anonymous");
    assert_eq!(rows[1].content, "anonymous");
}

#[test]
fn reply_identity_follows_the_comment_not_its_text_or_list_position() {
    let (_host, api) = wire();
    let m = api.list(&ListQuery::default(), 1).unwrap().rows.remove(0);
    let p = Pair::latest(&api.patches(&m).unwrap()).unwrap();
    let thread_key = |id: &str, shift: bool| {
        let mut comments = api.comments(&m, false).unwrap();
        comments[0].comment_biz_id = Some(id.to_owned());
        if shift {
            comments.swap(0, 1);
        }
        let d = crate::discussion::Discussion::new(comments, false, None, &p);
        d.groups[&Some("src/cart/price.ts".into())][0].key.clone()
    };
    assert_eq!(thread_key("one", false), thread_key("one", true));
    assert_ne!(thread_key("one", false), thread_key("two", false));
}

#[test]
fn discussion_refresh_follows_identity_and_the_unresolved_reading_order() {
    use super::discussion::Discussion;
    let (_host, api) = wire();
    let m = api.list(&ListQuery::default(), 1).unwrap().rows.remove(0);
    let pair = Pair::latest(&api.patches(&m).unwrap()).unwrap();
    let discussion = |ids: &[&str]| {
        let comments = ids
            .iter()
            .map(|id| {
                let row = serde_json::json!({
                    "author": {"name": "Sam"}, "comment_biz_id": id,
                    "content": "Same", "resolved": false
                });
                serde_json::from_value(row).unwrap()
            })
            .collect();
        Discussion::new(comments, true, None, &pair)
    };
    let mut previous = discussion(&["a", "b", "c", "d"]);
    let first = previous.step(None, false);
    let selected = previous.step(first.as_deref(), false);
    for (ids, expected) in [
        (vec!["d", "c", "b", "a"], Some("b")),
        (vec!["d", "a", "c"], Some("c")),
        (vec!["new", "a"], Some("a")),
        (vec![], None),
    ] {
        let mut next = discussion(&ids);
        let key = next.restore_selection(&previous, selected.as_deref());
        assert_eq!(next.focused, key);
        let id = key.as_deref().and_then(|k| {
            let (_, thread) = next.thread(k)?;
            next.comments[thread.index].comment_biz_id.as_deref()
        });
        assert_eq!(id, expected);
    }
}

#[test]
fn file_discussions_resolve_only_unambiguous_current_files() {
    use super::discussion::Discussion;
    let (_host, api) = wire();
    let m = api.list(&ListQuery::default(), 1).unwrap().rows.remove(0);
    let p = Pair::latest(&api.patches(&m).unwrap()).unwrap();
    let files = Files::new(&api.org, &m, p.range(), api.tree(&m, &p).unwrap()).unwrap();
    let mut comments = api.comments(&m, false).unwrap();
    let mut archived = api.comments(&m, true).unwrap().remove(0);
    archived.patch.as_mut().unwrap().patch_set_biz_id = "s1".into();
    assert_eq!(archived.patch.as_ref().unwrap().version_no, 2);
    comments.push(archived);
    let mut other = api.comments(&m, true).unwrap().remove(0);
    other.path = Some("/src/cart/price.ts".into());
    other.line_number = Some(3);
    comments.push(other);
    let mut discussion = Discussion::new(comments, false, Some(&files), &p);
    assert!(!discussion.unresolved);
    assert_eq!(discussion.comments.len(), 4);
    assert_eq!(discussion.groups.len(), 2);
    let group = &discussion.groups[&Some("src/cart/price.ts".into())];
    assert_eq!(group.len(), 3);
    assert_eq!(group[0].index, 0);
    let (g, first) = discussion.thread(&group[0].key).unwrap();
    let index = first.file.unwrap();
    assert_eq!(files.changes[index].name(), "src/cart/price.ts");
    assert!(discussion.thread(&group[1].key).unwrap().1.file.is_none());
    assert_ne!(group[0].key, group[2].key);
    let (other_group, other) = discussion.thread(&group[2].key).unwrap();
    assert_eq!((other_group, other.file), (g, Some(index)));
    let (_, general) = discussion.thread(&discussion.groups[&None][0].key).unwrap();
    assert!(general.file.is_none());
    assert!(discussion.thread("missing").is_none());
    discussion.collapsed.insert(format!("discussion:{g}"));
    assert_eq!(discussion.collapsed.len(), 1);
}

#[test]
fn patch_comparison_is_ordered_and_can_skip_a_version() {
    let (host, api) = wire();
    let m = api.list(&ListQuery::default(), 1).unwrap().rows.remove(1);
    let patches = api.patches(&m).unwrap();
    let forward = Pair::select(&patches, "s1", "s3").unwrap();
    let backward = Pair::select(&patches, "s3", "s1").unwrap();
    assert!(Pair::select(&patches, "s1", "s1").is_err());
    assert!(Pair::select(&patches, "s1", "unknown").is_err());
    let compare = |p: &Pair| {
        let changes = api.tree(&m, p).unwrap();
        let c = &changes[0];
        assert_eq!(c.name(), "src/cart/price.ts");
        (
            c.key(&api.org, &m, p.range()),
            api.diff(&m, p.range(), c).unwrap(),
        )
    };
    let (a, x) = compare(&forward);
    let (b, y) = compare(&backward);
    assert_ne!(a, b);
    assert_ne!(x.left, x.right);
    assert_eq!(x.left, y.right);
    assert_eq!(x.right, y.left);
    assert!(host.requests().iter().any(|r| {
        r.url
            .ends_with("compares?from=source1&to=source3&straight=true")
    }));
}

#[test]
fn commits_use_the_first_parent_and_source_repository() {
    let (host, api) = wire();
    let mut m = api.list(&ListQuery::default(), 1).unwrap().rows.remove(0);
    m.source_project_id = 8;
    let patches = api.patches(&m).unwrap();
    let latest = Pair::latest(&patches).unwrap();
    let mut commits = api.commits(&m, &latest).unwrap();
    assert!(latest.range().review_bases.unwrap().get().is_some());
    assert_eq!(commits.len(), 2);
    let c = &mut commits[0];
    assert_eq!(c.author_name, "Lin");
    c.message = Some(format!("{}\n\nbody", c.title));
    c.committed_date = Some("2026-12-10T12:00:00Z".into());
    let row = super::detail::commit_row(c);
    assert_eq!(row["committedDate"], "2026-12-10T12:00:00Z");
    assert_eq!(row["hasMessage"], true);
    assert!(row.get("message").is_none());
    assert!(!c.title.is_empty());
    c.parent_ids.push("other".into());
    let range = c.range().unwrap();
    let changes = api.exact_changes(&m, range).unwrap();
    let diff = api.diff(&m, range, &changes[0]).unwrap();
    assert!(diff.left.unwrap().contains("(cents / 100).toFixed"));
    assert!(diff.right.unwrap().contains("amount.toFixed"));
    assert_ne!(
        changes[0].key(&api.org, &m, range),
        changes[0].key(
            &api.org,
            &m,
            Pair::select(&patches, "s1", "s2").unwrap().range()
        )
    );
    let req = host.requests();
    assert!(req.iter().any(|r| {
        r.url
            .ends_with("repositories/8/compares?from=target&to=source2&straight=false")
    }));
    assert!(req.iter().any(|r| {
        r.url
            .ends_with("repositories/8/compares?from=source1&to=source2&straight=true")
    }));
    assert!(
        req.iter()
            .rev()
            .take(2)
            .all(|r| r.url.contains("repositories/8/files/"))
    );
    c.parent_ids.clear();
    assert!(c.range().is_err());
}

#[test]
fn required_check_failures_are_distinct_from_optional_checks() {
    let (_host, api) = wire();
    let list = api.list(&ListQuery::default(), 1).unwrap().rows;
    assert!(report::summary(&list[2]).contains("Merged · approved 1 · Comments 2"));
    let m = &list[1];
    let p = Pair::latest(&api.patches(m).unwrap()).unwrap();
    let report = report::overview(&api, m, &p);
    assert_eq!(report["tasks"][0]["tag"], "Required · failed");
    assert_eq!(report["tasks"][0]["state"], "FAIL");
    let text = report.to_string();
    for expected in [
        "Not satisfied",
        "Blocked by merge conflicts",
        "Required · failed",
        "Code scan",
        "blocker_count <= 0",
        "Pipeline #761",
        "1 min 12 s",
        "Optional",
        "Running 1",
    ] {
        assert!(text.contains(expected), "{expected}: {text}");
    }
    assert_eq!(text.matches("Required · failed").count(), 1);
}

#[test]
fn list_state_and_detail_status_are_both_used_without_extra_queries() {
    let (host, api) = wire();
    host.on_fetch(|request| {
        let mut rows = sample::response("/changeRequests", None).unwrap();
        let mut mr = rows[0].take();
        let body = if request.url.contains("/changeRequests?") {
            mr.as_object_mut().unwrap().remove("status");
            mr["state"] = "OPENED".into();
            serde_json::json!([mr])
        } else {
            mr["status"] = "UNDER_REVIEW".into();
            mr
        };
        Ok(HttpResponse {
            status: 200,
            headers: vec![],
            body: serde_json::to_vec(&body).unwrap(),
        })
    });
    let before = host.requests().len();
    let item = api.list(&ListQuery::default(), 1).unwrap().rows.remove(0);
    assert_eq!(item.state(), Some("OPENED"));
    assert_eq!(api.detail(&item).unwrap().state(), Some("UNDER_REVIEW"));
    assert_eq!(host.requests().len(), before + 2);
}

#[test]
fn sparse_lists_resolve_state_in_batches_by_repository_and_id() {
    let (host, api) = wire();
    let before = host.requests().len();
    host.on_fetch(|r| {
        let mut items = sample::response("/changeRequests", None).unwrap();
        for item in items.as_array_mut().unwrap() {
            item.as_object_mut().unwrap().remove("status");
        }
        items[2]["mergedRevision"] = "abc".into();
        if r.url.contains("state=opened") {
            items[1]["targetProjectId"] = 11.into();
            items.as_array_mut().unwrap().truncate(2);
        } else if r.url.contains("state=closed") {
            items = serde_json::json!([items[1]]);
        }
        Ok(HttpResponse {
            status: 200,
            headers: vec![],
            body: serde_json::to_vec(&items).unwrap(),
        })
    });
    let list = api.list(&ListQuery::default(), 1).unwrap().rows;
    assert_eq!(
        list.iter().map(Mr::state).collect::<Vec<_>>(),
        vec![Some("OPENED"), Some("CLOSED"), Some("MERGED")]
    );
    assert_eq!(host.requests().len() - before, 3);
}

#[test]
fn sparse_status_follows_full_batches_but_limits_requests_on_deep_pages() {
    let (host, api) = wire();
    host.on_fetch(|r| {
        let mut item = sample::response("/changeRequests", None).unwrap()[0].clone();
        item.as_object_mut().unwrap().remove("status");
        let start = if r.url.contains("state=closed") {
            0
        } else if r.url.contains("page=6&") {
            101
        } else if r.url.contains("page=500&") {
            9981
        } else if r.url.contains("page=2&") {
            101
        } else if r.url.contains("page=100&") {
            9901
        } else {
            1
        };
        let n = if start == 0 {
            0
        } else if r.url.contains("state=opened") {
            100
        } else {
            1
        };
        let rows: Vec<_> = (start..start + n)
            .map(|id| {
                item["localId"] = id.into();
                item.clone()
            })
            .collect();
        Ok(HttpResponse {
            status: 200,
            headers: vec![],
            body: serde_json::to_vec(&rows).unwrap(),
        })
    });
    let before = host.requests().len();
    let list = api.list(&ListQuery::default(), 6).unwrap();
    assert_eq!(list.rows[0].state(), Some("OPENED"));
    assert_eq!(host.requests().len() - before, 3);
    let before = host.requests().len();
    let deep = api.list(&ListQuery::default(), 500).unwrap();
    assert_eq!(deep.rows[0].state(), Some("OPENED"));
    assert_eq!(host.requests().len() - before, 4);
}

#[test]
fn an_empty_ci_tab_does_not_imply_a_passing_run() {
    let (host, api) = wire();
    let mr = api.list(&ListQuery::default(), 1).unwrap().rows.remove(0);
    let pair = Pair::latest(&api.patches(&mr).unwrap()).unwrap();
    host.on_fetch(|req| {
        assert!(req.url.contains("/ciCheckList?patchSetBizId="));
        Ok(HttpResponse {
            status: 200,
            headers: vec![],
            body: br#"{"itemCount":0,"status":"PASS","checkList":[],"commitStatuses":[]}"#.to_vec(),
        })
    });
    let report = report::overview(&api, &mr, &pair);
    assert_eq!(report["tasks"], serde_json::json!([]));
    let text = report["summary"].as_str().unwrap();
    let (_, ci) = text.split_once("CI  ·  ").unwrap();
    assert!(ci.contains("No runs for this version"));
    assert!(!ci.contains("PASS"));
}

#[test]
fn added_file_preview_preserves_extension_and_encodes_reserved_characters() {
    let (host, api) = wire();
    let m = api.list(&ListQuery::default(), 1).unwrap().rows.remove(0);
    let pair = Pair::latest(&api.patches(&m).unwrap()).unwrap();
    let mut added = api.tree(&m, &pair).unwrap().remove(1);
    added.new_path = Some("docs/active/review-note_v1~草稿 #1+%.md".into());
    let expected = added.new_object_id.clone().unwrap();
    let before = host.requests().len();
    host.on_fetch(move |r| {
        assert_eq!(r.method, "GET");
        assert!(r.url.ends_with("repositories/7/files/docs%2Factive%2Freview-note_v1~%E8%8D%89%E7%A8%BF%20%231%2B%25.md?ref=source2"), "{}", r.url);
        Ok(HttpResponse {
            status: 200,
            headers: vec![],
            body: serde_json::to_vec(&serde_json::json!({"blobId":expected,"encoding":"base64","content":"bm90ZQo="})).unwrap(),
        })
    });
    let preview = api.diff(&m, pair.range(), &added).unwrap();
    assert_eq!(host.requests().len(), before + 1);
    assert!(preview.left.is_none());
    assert_eq!(preview.right.as_deref(), Some("note\n"));
}

#[test]
fn review_reads_the_verified_old_blob_across_merge_parents() {
    let (host, api) = wire();
    let m = api.list(&ListQuery::default(), 1).unwrap().rows.remove(0);
    let patches = api.patches(&m).unwrap();
    let pair = Pair::latest(&patches).unwrap();
    let mut change = api.tree(&m, &pair).unwrap().remove(0);
    let start = host.requests().len();
    host.on_fetch(|r| {
        assert_eq!(r.method, "GET");
        let mut status = 200;
        let body = if r
            .url
            .ends_with("/compares?from=target&to=source2&straight=false")
        {
            serde_json::json!({"commits":[
                {"id":"source1","parentIds":["older"]},
                {"id":"source2","parentIds":["source1","base","missing","other"]}
            ]})
        } else {
            let (id, text) = match r.url.split_once("?ref=").unwrap().1 {
                "target" if r.url.contains("/files/deleted.ts?") => {
                    status = 404;
                    ("", "")
                }
                "target" => ("later", "unrelated target changes"),
                "source2" => ("new", "reviewed source"),
                "base" => ("old", "reviewed base"),
                "missing" => {
                    status = 404;
                    ("", "")
                }
                "older" | "other" => ("unrelated", "wrong parent"),
                other => panic!("unexpected revision: {other}"),
            };
            serde_json::json!({"blobId":id,"encoding":"text","content":text})
        };
        Ok(HttpResponse {
            status,
            headers: vec![],
            body: serde_json::to_vec(&body).unwrap(),
        })
    });
    let text = api.diff(&m, pair.range(), &change).unwrap();
    assert_eq!(text.left.as_deref(), Some("reviewed base"));
    assert_eq!(text.right.as_deref(), Some("reviewed source"));
    change.deleted_file = true;
    change.old_path = Some("deleted.ts".into());
    let deleted = api.diff(&m, pair.range(), &change).unwrap();
    assert_eq!(deleted.left, text.left);
    assert_eq!(deleted.right, None);
    change.old_path = Some("unmatched.ts".into());
    change.old_object_id = Some("unmatched".into());
    assert!(
        api.diff(&m, pair.range(), &change)
            .unwrap_err()
            .contains("snapshot")
    );
    assert_eq!(
        host.requests()[start..]
            .iter()
            .filter(|r| r.url.contains("/compares?"))
            .count(),
        1
    );
}

#[test]
fn history_supplies_review_base_candidates_without_a_second_compare() {
    let (host, api) = wire();
    let mr = api.list(&ListQuery::default(), 1).unwrap().rows.remove(0);
    let pair = Pair::latest(&api.patches(&mr).unwrap()).unwrap();
    let mut change = api.tree(&mr, &pair).unwrap().remove(0);
    change.deleted_file = true;
    change.old_object_id = Some("verified".into());
    host.on_fetch(|r| {
        let data = if r.url.contains("/compares?") {
            serde_json::json!({"commits":[{
                "id":"source2", "title":"topic", "authorName":"Lin", "parentIds":["base"]
            }]})
        } else {
            let sha = r.url.split_once("?ref=").unwrap().1;
            let id = if sha == "base" { "verified" } else { "wrong" };
            serde_json::json!({"blobId":id, "encoding":"text", "content":sha})
        };
        Ok(HttpResponse {
            status: 200,
            headers: vec![],
            body: serde_json::to_vec(&data).unwrap(),
        })
    });
    api.commits(&mr, &pair).unwrap();
    assert_eq!(
        api.diff(&mr, pair.range(), &change)
            .unwrap()
            .left
            .as_deref(),
        Some("base")
    );
    assert_eq!(
        host.requests()
            .iter()
            .filter(|r| r.url.contains("/compares?"))
            .count(),
        1
    );
}

#[test]
fn preview_cache_bounds_memory_and_retains_only_the_active_line_target() {
    let (_host, api) = wire();
    let mr = api.list(&ListQuery::default(), 1).unwrap().rows.remove(0);
    let pair = Pair::latest(&api.patches(&mr).unwrap()).unwrap();
    let file = api.tree(&mr, &pair).unwrap().remove(0);
    let mut files = Files::new(
        &api.org,
        &mr,
        pair.range(),
        (0..10)
            .map(|i| {
                let mut change = file.clone();
                change.new_path = Some(i.to_string());
                change
            })
            .collect(),
    )
    .unwrap();
    let small = |_: &Change| {
        Ok(TextPair {
            left: None,
            right: Some("hello".into()),
        })
    };
    for index in 0..8 {
        files.preview(index, small).unwrap();
    }
    files.preview(0, |_| panic!("expected a hit")).unwrap();
    files.preview(8, small).unwrap();
    assert!(files.active_preview(0).is_err());
    assert!(files.preview(1, |_| Err("evicted".into())).is_err());
    assert!(files.active_preview(8).is_ok());
    files
        .preview(0, |_| panic!("recent entry evicted"))
        .unwrap();
    files
        .preview(9, |_| {
            Ok(TextPair {
                left: Some("a".repeat(1024 * 1024)),
                right: Some("b".repeat(1024 * 1024)),
            })
        })
        .unwrap();
    assert!(files.preview(0, |_| Err("evicted".into())).is_err());
    files.preview(0, small).unwrap();
}

#[test]
fn review_base_search_is_scoped_to_the_selected_pair_and_old_side() {
    let (host, api) = wire();
    let m = api.list(&ListQuery::default(), 1).unwrap().rows.remove(0);
    let patches = api.patches(&m).unwrap();
    let latest = Pair::latest(&patches).unwrap();
    let earlier = Pair::select(&patches, "t1", "s1").unwrap();
    let direct = Pair::select(&patches, "s1", "s2").unwrap();
    let mut change = api.tree(&m, &latest).unwrap().remove(0);
    change.deleted_file = true;
    host.on_fetch(|r| {
        let body = if r.url.contains("/compares?") {
            assert!(r.url.ends_with("straight=false"));
            let revision = r.url.split_once("&to=").unwrap().1.split('&').next().unwrap();
            serde_json::json!({"commits":[{"id":revision,"parentIds":[format!("base-{revision}")]}]})
        } else {
            let sha = r.url.split_once("?ref=").unwrap().1;
            let id = sha.strip_prefix("base-").unwrap_or("wrong");
            serde_json::json!({"blobId":id,"encoding":"text","content":sha})
        };
        Ok(HttpResponse { status: 200, headers: vec![], body: serde_json::to_vec(&body).unwrap() })
    });
    for (pair, expected) in [(&latest, "source2"), (&earlier, "source1")] {
        change.old_object_id = Some(expected.into());
        assert_eq!(
            api.diff(&m, pair.range(), &change).unwrap().left,
            Some(format!("base-{expected}"))
        );
    }
    let before = host.requests().len();
    assert!(
        api.diff(&m, direct.range(), &change)
            .unwrap_err()
            .contains("snapshot")
    );
    change.new_file = true;
    change.deleted_file = false;
    assert!(
        api.diff(&m, latest.range(), &change)
            .unwrap_err()
            .contains("snapshot")
    );
    assert_eq!(host.requests().len() - before, 2);
}

#[test]
fn review_base_search_does_not_bypass_permission_errors() {
    let (host, api) = wire();
    let m = api.list(&ListQuery::default(), 1).unwrap().rows.remove(0);
    let pair = Pair::latest(&api.patches(&m).unwrap()).unwrap();
    let change = api.tree(&m, &pair).unwrap().remove(0);
    let before = host.requests().len();
    host.on_fetch(|_| {
        Ok(HttpResponse {
            status: 403,
            headers: vec![],
            body: vec![],
        })
    });
    assert!(
        api.diff(&m, pair.range(), &change)
            .unwrap_err()
            .contains("403")
    );
    assert_eq!(host.requests().len(), before + 1);
}

fn with_current_user(
    host: &MockHost,
    handler: impl Fn(&openidea_plugin::HttpRequest) -> Result<HttpResponse, openidea_plugin::Error>
    + 'static,
) {
    host.on_fetch(move |req| {
        if req.url.ends_with("/platform/user") {
            assert_eq!(req.method, "GET");
            return Ok(HttpResponse {
                status: 200,
                headers: vec![],
                body: br#"{"id":"me"}"#.to_vec(),
            });
        }
        handler(req)
    });
}

#[test]
fn changed_account_or_sign_in_method_blocks_writes_from_open_tabs() {
    let (host, api) = wire();
    let mr = api.list(&ListQuery::default(), 1).unwrap().rows.remove(0);
    let before = host.requests().len();
    host.set_secret("token", "second-test-account");
    host.on_fetch(|req| {
        assert_eq!(req.method, "GET");
        assert!(req.url.ends_with("/platform/user"));
        Ok(HttpResponse {
            status: 200,
            headers: vec![],
            body: br#"{"id":"other"}"#.to_vec(),
        })
    });
    let close = || api.change_request(&mr, &crate::actions::Change::Close);
    assert!(close().unwrap_err().contains("account changed"));
    assert!(
        api.set_resolved(&mr, "thread", "Question?", true)
            .unwrap_err()
            .contains("account changed")
    );
    assert!(
        api.attach_labels(&mr, &["bug".into()], false)
            .unwrap_err()
            .contains("account changed")
    );
    assert_eq!(host.requests().len(), before + 3);

    host.set_secret(crate::auth::ACCESS, "new-browser-session");
    assert!(close().unwrap_err().contains("account changed"));
    assert_eq!(host.requests().len(), before + 3);
}

#[test]
fn failed_account_check_stops_creation_before_the_post() {
    let (host, api) = wire();
    let before = host.requests().len();
    host.on_fetch(|req| {
        assert_eq!(req.method, "GET");
        assert!(req.url.ends_with("/platform/user"));
        Err(openidea_plugin::Error::Failed("profile unavailable".into()))
    });
    let draft = crate::creation::Draft {
        source: "feature".into(),
        target: "main".into(),
        title: "Change".into(),
        ..Default::default()
    };
    let error = api.create(&draft.payload(7)).unwrap_err();
    assert!(
        matches!(
            &error,
            crate::api::CreateError::Rejected(reason) if reason.contains("No change was sent") && !reason.contains("profile unavailable")
        ),
        "{error:?}"
    );
    assert_eq!(host.requests().len(), before + 1);
}

#[test]
fn review_write_requests_use_explicit_targets_and_payloads() {
    let (host, api) = wire();
    let m = api.list(&ListQuery::default(), 1).unwrap().rows.remove(0);
    let author = serde_json::json!({"name":"Lin"});
    let parent: Comment = serde_json::from_value(serde_json::json!({
        "comment_biz_id":"thread#1", "author":author, "content":"Question?",
        "filePath":"/old/path.rs", "line_number":42,
        "from_patchset_biz_id":"t1", "to_patchset_biz_id":"s2",
        "related_patchset":{"patchSetBizId":"t1","versionNo":1}
    }))
    .unwrap();
    let before = host.requests().len();
    with_current_user(&host, |r| {
        let (status, body) = match r.url.rsplit('/').next().unwrap() {
            "comments" => {
                assert_eq!(r.method, "POST");
                let body: serde_json::Value =
                    serde_json::from_slice(r.body.as_deref().unwrap()).unwrap();
                assert_eq!(body["comment_type"], "INLINE_COMMENT");
                assert_eq!(body["from_patchset_biz_id"], "t1");
                assert_eq!(body["to_patchset_biz_id"], "s2");
                assert_eq!(body["draft"], false);
                if body["content"] == "reply" {
                    assert_eq!(body["line_number"], 42);
                    assert_eq!(body["patchset_biz_id"], "t1");
                    assert_eq!(body["parent_comment_biz_id"], "thread#1");
                    assert_eq!(body["file_path"], "/old/path.rs");
                } else {
                    assert_eq!(body["line_number"], 8);
                    assert_eq!(body["patchset_biz_id"], "s2");
                    assert!(body.get("parent_comment_biz_id").is_none());
                    assert_eq!(body["file_path"], "src/new.rs");
                }
                (201, br#"{"comment_biz_id":"new-id"}"#.to_vec())
            }
            "thread%231" => {
                assert_eq!(r.method, "PUT");
                assert_eq!(
                    serde_json::from_slice::<serde_json::Value>(r.body.as_deref().unwrap())
                        .unwrap(),
                    serde_json::json!({"content":"Question?","resolved":true})
                );
                (204, vec![])
            }
            "review" => {
                assert_eq!(r.method, "POST");
                assert_eq!(
                    r.body.as_deref(),
                    Some(br#"{"reviewOpinion":"PASS"}"#.as_slice())
                );
                (200, b"true".to_vec())
            }
            _ => panic!("unexpected request {}", r.url),
        };
        Ok(HttpResponse {
            status,
            body,
            headers: vec![],
        })
    });
    let new_comment = || super::api::CommentAnchor {
        patch: "s2",
        file: Some(("src/new.rs", 8, "t1", "s2")),
        parent: None,
    };
    api.post_comment(&m, new_comment(), "  note\n", Publication::Publish)
        .unwrap();
    api.post_comment(
        &m,
        parent.reply_anchor().unwrap(),
        "reply",
        Publication::Publish,
    )
    .unwrap();
    api.set_resolved(&m, "thread#1", &parent.content, true)
        .unwrap();
    api.change_request(
        &m,
        &crate::actions::Change::Review {
            opinion: crate::actions::Opinion::Pass,
            drafts: vec![],
            comment: String::new(),
        },
    )
    .unwrap();
    assert!(
        api.post_comment(&m, new_comment(), " ", Publication::Publish)
            .is_err()
    );
    let requests = host.requests();
    assert_eq!(requests.len() - before, 8);
    for [identity, write] in requests[before..].as_chunks::<2>().0 {
        assert!(identity.url.ends_with("/platform/user"));
        assert!(write.url.contains("/repositories/7/changeRequests/42/"));
    }
}

#[test]
fn replies_require_accurate_coordinates_and_approval_is_scoped_to_reviewer() {
    let (_host, api) = wire();
    let mut m = api.list(&ListQuery::default(), 1).unwrap().rows.remove(0);
    assert!(m.can_approve("me"));
    assert!(!m.can_approve("other"));
    m.status = Some("MERGED".into());
    assert!(!m.can_approve("me"));
    let comment: Comment = serde_json::from_value(serde_json::json!({
        "comment_biz_id":"thread1", "author":{"name":"Lin"}, "content":"Question?",
        "filePath":"/old/path.rs", "line_number":42,
        "related_patchset":{"patchSetBizId":"old","versionNo":1}
    }))
    .unwrap();
    assert!(comment.reply_anchor().is_err());
}

#[test]
fn reviewer_assignment_only_searches_the_organization_for_explicit_queries() {
    use super::creation::{Action, Session};
    let (host, api) = wire();
    let mut form = Session::new(api);
    let before = host.requests().len();
    let data = form
        .handle(Action::ReviewerPage {
            page: 1,
            query: "  ".into(),
        })
        .unwrap();
    assert_eq!(data["more"], false);
    assert_eq!(data["rows"].as_array().unwrap().len(), 3);
    assert_eq!(host.requests().len(), before + 1);
    assert!(
        host.requests()
            .last()
            .unwrap()
            .url
            .ends_with("/repositories/7/members")
    );
    assert!(
        form.handle(Action::ReviewerPage {
            page: 2,
            query: "".into()
        })
        .is_err()
    );
    assert_eq!(host.requests().len(), before + 1);
}

#[test]
fn reviewer_pages_only_authorize_members_returned_by_codeup() {
    use super::creation::{Action, Session};
    let (host, api) = wire();
    let mut form = Session::new(api);
    let search = |page| Action::ReviewerPage {
        page,
        query: "Lin".into(),
    };
    assert!(form.handle(search(0)).is_err());
    assert!(form.reviewers.is_empty());
    let data = form.handle(search(1)).unwrap();
    assert!(
        data["rows"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["id"] == "lin")
    );
    assert!(
        host.requests()
            .last()
            .unwrap()
            .url
            .ends_with("/members:search")
    );
    assert!(form.reviewers.contains("lin"));
    assert!(!form.reviewers.contains("unlisted"));
}

#[test]
fn creation_form_uses_remote_branch_names_and_selected_reviewer_ids() {
    use super::creation::{Action, CompareList, Draft, Session};
    let (host, api) = wire();
    let mut form = Session::new(api.clone());
    let draft = || Draft {
        source: "fix/price-format".into(),
        target: "main".into(),
        title: " Review two decimals ".into(),
        description: "Reason\n\nTest steps".into(),
        reviewers: vec!["lin".into(), "sam".into()],
        ..Default::default()
    };
    let before = host.requests().len();
    assert!(form.handle(Action::Submit { draft: draft() }).is_err());
    assert_eq!(host.requests().len(), before);
    let branches = form
        .handle(Action::Branches {
            page: 1,
            query: "".into(),
        })
        .unwrap();
    assert_eq!(branches["rows"][0]["commit"]["authorName"], "Sam");
    assert_eq!(branches["rows"][1]["name"], "fix/price-format");
    assert!(form.handle(Action::Submit { draft: draft() }).is_err());
    for (query, id) in [("Lin", "lin"), ("Sam", "sam")] {
        let page = form
            .handle(Action::ReviewerPage {
                page: 1,
                query: query.into(),
            })
            .unwrap();
        assert!(
            page["rows"]
                .as_array()
                .unwrap()
                .iter()
                .any(|row| row["id"] == id)
        );
        assert!(form.reviewers.contains(id));
    }
    let compare = |list| Action::Compare {
        source: "fix/price-format".into(),
        target: "main".into(),
        list,
        offset: 0,
    };
    let commits = form.handle(compare(CompareList::Commits)).unwrap();
    assert!(
        commits["rows"][0]["title"]
            .as_str()
            .is_some_and(|title| !title.is_empty())
    );
    let files = form.handle(compare(CompareList::Files)).unwrap();
    assert_eq!(files["revision"], commits["revision"]);
    assert_eq!(files["files"], 3);
    assert_eq!(files["rows"], serde_json::json!([]));
    let revision = serde_json::from_value(files["revision"].clone()).unwrap();
    let mut review = form.review(revision).unwrap();
    assert_eq!(review.source, "fix/price-format");
    assert_eq!(review.target, "main");
    assert!(review.status.contains("3 "));
    let index = review
        .files
        .changes
        .iter()
        .position(|file| file.name() == "src/cart/price.ts")
        .unwrap();
    let key = review.files.keys[index].clone();
    let (_, text) = review.preview(&key).unwrap();
    assert!(
        text.left
            .as_deref()
            .unwrap()
            .contains("String(cents / 100)")
    );
    assert!(text.right.as_deref().unwrap().contains("amount.toFixed(2)"));
    let count = host.requests().len();
    assert!(review.preview("stale").is_err());
    review.preview(&key).unwrap();
    assert_eq!(host.requests().len(), count);
    for (index, key) in review.files.keys.clone().iter().enumerate() {
        let added = review.files.changes[index].new_file;
        let deleted = review.files.changes[index].deleted_file;
        let (_, text) = review.preview(key).unwrap();
        assert_eq!(text.left.is_none(), added);
        assert_eq!(text.right.is_none(), deleted);
    }
    let reads = host.requests().len();
    review.preview(&key).unwrap();
    assert_eq!(host.requests().len(), reads);

    let receipt = form.handle(Action::Submit { draft: draft() }).unwrap();
    let created = form.created.as_ref().unwrap();
    assert_eq!(receipt["created"], created.local_id);
    assert_eq!(created.source_branch, "fix/price-format");
    assert_eq!(created.target_branch, "main");
    let requests = host.requests();
    let create = requests.last().unwrap();
    assert_eq!(create.method, "POST");
    assert!(create.url.ends_with("/repositories/7/changeRequests"));
    let body: serde_json::Value = serde_json::from_slice(create.body.as_deref().unwrap()).unwrap();
    assert_eq!(
        body,
        serde_json::json!({
            "sourceProjectId": 7,
            "targetProjectId": 7,
            "sourceBranch": "fix/price-format",
            "targetBranch": "main",
            "title": "Review two decimals",
            "description": "Reason\n\nTest steps",
            "reviewerUserIds": ["lin", "sam"],
        })
    );
    let compares: Vec<_> = requests
        .iter()
        .filter(|r| r.url.contains("/compares?"))
        .collect();
    assert_eq!(compares.len(), 1);
    assert!(compares[0].url.ends_with(
        "/compares?from=main&to=fix%2Fprice-format&sourceType=branch&targetType=branch&straight=false"
    ));
    assert!(requests.iter().any(|r| {
        r.url
            .ends_with("/platform/organizations/sample/members:search")
    }));
    assert_eq!(api.detail(created).unwrap().local_id, created.local_id);

    let before = host.requests().len();
    assert_eq!(
        form.handle(Action::Submit { draft: draft() }).unwrap(),
        receipt
    );
    assert_eq!(host.requests().len(), before);
}

#[test]
fn creation_comparison_orders_commits_and_previews_large_utf8_files() {
    use super::creation::{Action, CompareList, Session};
    use serde_json::json;

    let (host, api) = wire();
    let sha = "a".repeat(40);
    let patch = format!("@@ -2 +2,2 @@\n-before\n+{}\n+after\n", "金额".repeat(5000));
    let response_sha = sha.clone();
    let response_patch = patch.clone();
    host.on_fetch(move |req| {
        let path = req
            .url
            .strip_prefix("https://openapi-rdc.aliyuncs.com/oapi/v1")
            .unwrap();
        let data = if path.contains("/compares?") {
            json!({
                "commits": [
                    {"id":"short","title":"Older","committedDate":"2026-12-11T07:00:00+08:00"},
                    {"id":response_sha,"parentIds":["b".repeat(40), "c".repeat(40)],"title":"Newer","message":"Newer\n\nSee the notes.",
                     "committedDate":"2026-12-10T23:30:00Z"}
                ],
                "diffs": [{"oldPath":"src/price.ts","newPath":"src/price.ts","oldId":"before","newId":"after","diff":response_patch,
                           "newFile":false,"deletedFile":false,"renamedFile":false,"binary":false}]
            })
        } else if path.contains("/files/src%2Fprice.ts") {
            if path.ends_with(&format!("ref={}", sample::SAMPLE_PARENT)) || path.ends_with(&format!("ref={}", "b".repeat(40))) {
                json!({"blobId":"before","encoding":"text","content":"first\nbefore\n"})
            } else {
                json!({"blobId":"after","encoding":"text","content":format!("first\n{}\nafter\n","金额".repeat(5000))})
            }
        } else if path.ends_with("/repositories/7") {
            json!({"id":7,"webUrl":"https://codeup.aliyun.com/sample/team/demo"})
        } else {
            sample::response(path, None).unwrap()
        };
        Ok(HttpResponse {
            status: 200,
            headers: vec![],
            body: serde_json::to_vec(&data).unwrap(),
        })
    });

    let mut form = Session::new(api);
    let source = "fix/price-format".to_owned();
    let target = "main".to_owned();
    form.handle(Action::Branches {
        page: 1,
        query: String::new(),
    })
    .unwrap();
    let compare = |list| Action::Compare {
        source: source.clone(),
        target: target.clone(),
        list,
        offset: 0,
    };
    let commits = form.handle(compare(CompareList::Commits)).unwrap();
    assert_eq!(commits["lineCounts"], json!({"added":2,"deleted":1}));
    assert_eq!(commits["aiReviewLimit"], json!(null));
    assert_eq!(commits["rows"][0]["title"], "Newer");
    assert_eq!(commits["rows"][0]["hasMessage"], true);
    assert_eq!(commits["rows"][0]["canOpen"], true);
    let details = form
        .handle(Action::CommitDetails {
            source: source.clone(),
            target: target.clone(),
            sha: sha.clone(),
        })
        .unwrap();
    assert_eq!(details["message"], "See the notes.");
    assert!(
        form.handle(Action::OpenCommit {
            source: target.clone(),
            target: source.clone(),
            sha: sha.clone()
        })
        .is_err()
    );
    form.handle(Action::OpenCommit {
        source: source.clone(),
        target: target.clone(),
        sha: sha.clone(),
    })
    .unwrap();
    assert_eq!(
        host.opened_urls(),
        [format!(
            "https://codeup.aliyun.com/sample/team/demo/commit/{sha}"
        )]
    );

    for branch in ["unknown", &source] {
        assert!(
            form.handle(Action::CheckConflicts {
                source: branch.into(),
                target: target.clone(),
                source_sha: sample::SAMPLE_HEAD.into(),
                target_sha: sample::SAMPLE_PARENT.into(),
            })
            .is_err()
        );
    }
    assert_eq!(host.opened_urls().len(), 1);
    assert!(host.process_runs().is_empty());
    assert!(
        form.handle(Action::CopySha {
            sha: "not a commit".into()
        })
        .is_err()
    );
    assert!(form.handle(Action::CopySha { sha: sha.clone() }).is_err());
    assert_eq!(host.clipboard(), None);
    let host = host.with_capabilities(&["secrets", "net:openapi-rdc.aliyuncs.com", "clipboard"]);
    form.handle(Action::CopySha { sha: sha.clone() }).unwrap();
    assert_eq!(host.clipboard(), Some(sha.clone()));

    let files = form.handle(compare(CompareList::Files)).unwrap();
    assert_eq!(files["lineCounts"], json!({"added":2,"deleted":1}));
    let revision = serde_json::from_value(files["revision"].clone()).unwrap();
    let mut review = form.review(revision).unwrap();
    let key = review.files.keys[0].clone();
    let (change, text) = review.preview(&key).unwrap();
    assert_eq!((change.add_lines, change.del_lines), (Some(2), Some(1)));
    assert_eq!(text.left.as_deref(), Some("first\nbefore\n"));
    assert_eq!(
        text.right.as_ref().unwrap(),
        &format!("first\n{}\nafter\n", "金额".repeat(5000))
    );
    assert!(patch.len() > 24 * 1024);
    let draft = form.draft_review(revision).unwrap();
    let result = draft.comparison(&key).unwrap().preview();
    assert_eq!(result["hunks"], json!([[1, 2, 1, 3]]));
    let calls = host.requests().len();
    draft.comparison(&key).unwrap().open().unwrap();
    assert_eq!(host.requests().len(), calls);
    assert_eq!(host.opened_diffs().len(), 1);
    let native = &host.opened_diffs()[0].0;
    assert_eq!(json!(native.left), result["left"]);
    assert_eq!(json!(native.right), result["right"]);
    assert_eq!(json!(native.left_label), result["leftLabel"]);
    assert_eq!(json!(native.right_label), result["rightLabel"]);
    assert_eq!(
        native.title.as_deref(),
        result["path"].as_str().unwrap().rsplit('/').next()
    );
    assert!(form.draft_review(revision + 1).is_err());

    let preview = |id: &str| Action::PreviewCommit {
        source: source.clone(),
        target: target.clone(),
        sha: id.to_owned(),
    };
    let before = host.requests().len();
    assert!(form.handle(preview(&"f".repeat(40))).is_err());
    assert!(form.handle(preview("short")).is_err());
    assert_eq!(host.requests().len(), before);
    let single = form.handle(preview(&sha)).unwrap();
    assert_eq!(host.opened_urls().len(), 1);
    assert!(host.requests()[before].url.ends_with(&format!(
        "/compares?from={}&to={sha}&straight=true",
        "b".repeat(40)
    )));
    let commit_id = serde_json::from_value(single["revision"].clone()).unwrap();
    assert_ne!(commit_id, revision);
    let mut single = form.review(commit_id).unwrap();
    assert!(single.preview(&key).is_err());
    let commit_key = single.files.keys[0].clone();
    let (_, text) = single.preview(&commit_key).unwrap();
    assert_eq!(text.left.as_deref(), Some("first\nbefore\n"));
    assert!(text.right.as_ref().unwrap().ends_with("after\n"));
    assert!(form.review(revision).unwrap().preview(&commit_key).is_err());

    let swapped = form
        .handle(Action::Compare {
            source: target.clone(),
            target: source.clone(),
            list: CompareList::Files,
            offset: 0,
        })
        .unwrap();
    assert_ne!(swapped["revision"], revision);
    assert!(form.review(commit_id).is_err());
    assert!(form.review(revision).is_err());
    let requests = host.requests().len();
    for stale in [
        preview(&sha),
        Action::CommitDetails {
            source: source.clone(),
            target: target.clone(),
            sha: sha.clone(),
        },
        Action::OpenCommit {
            source: source.clone(),
            target: target.clone(),
            sha: sha.clone(),
        },
    ] {
        assert!(form.handle(stale).is_err());
    }
    assert_eq!(host.opened_urls().len(), 1);
    assert_eq!(host.requests().len(), requests);
    let mut current = form
        .review(serde_json::from_value(swapped["revision"].clone()).unwrap())
        .unwrap();
    assert!(current.preview(&key).is_err());
    let swapped_key = current.files.keys[0].clone();
    assert!(current.preview(&swapped_key).is_err());
    assert!(
        host.requests()
            .iter()
            .all(|request| request.method == "GET")
    );
}

#[test]
fn creation_options_use_documented_fields_and_retry_labels_on_the_existing_mr() {
    use super::creation::{Action, Draft, Session};
    use serde_json::{Value, json};
    let (host, api) = wire();
    host.on_fetch(|req| {
        let path = req
            .url
            .strip_prefix("https://openapi-rdc.aliyuncs.com/oapi/v1")
            .unwrap();
        let body = req
            .body
            .as_deref()
            .map(|bytes| std::str::from_utf8(bytes).unwrap());
        // Simulate a first attach that applies one label before the reply is lost.
        if path.contains("/changeRequests/")
            && path.ends_with("/labels")
            && let Some(body) = body
            && serde_json::from_str::<Value>(body).unwrap()["label_id_list"]
                .as_array()
                .unwrap()
                .len()
                == 2
        {
            sample::response(path, Some(r#"{"label_id_list":["bug"]}"#)).unwrap();
            return Ok(HttpResponse {
                status: 503,
                headers: vec![],
                body: vec![],
            });
        }
        let data = sample::response(path, body).unwrap();
        Ok(HttpResponse {
            status: 200,
            headers: vec![],
            body: serde_json::to_vec(&data).unwrap(),
        })
    });
    let mut form = Session::new(api);
    form.handle(Action::Branches {
        page: 1,
        query: String::new(),
    })
    .unwrap();
    let labels = form
        .handle(Action::Labels {
            page: 1,
            query: String::new(),
        })
        .unwrap();
    assert_eq!(labels["rows"][0]["id"], "bug");
    let item = form
        .handle(Action::WorkItem {
            query: "sample-item".into(),
        })
        .unwrap();
    assert_eq!(item["serialNumber"], "DEMO-42");
    let notes = form
        .handle(Action::CommitNotes {
            source: "fix/price-format".into(),
            target: "main".into(),
        })
        .unwrap();
    assert!(
        notes["text"]
            .as_str()
            .unwrap()
            .starts_with("- Keep two decimal")
    );
    let mut draft = Draft {
        source: "fix/price-format".into(),
        target: "main".into(),
        title: "Review price formatting".into(),
        description: notes["text"].as_str().unwrap().into(),
        wip: true,
        ai_review: true,
        labels: vec!["bug".into(), "improvement".into()],
        work_items: vec!["unverified-item".into()],
        ..Default::default()
    };
    let before = host.requests().len();
    assert!(
        form.handle(Action::Submit {
            draft: Draft {
                source: draft.source.clone(),
                target: draft.target.clone(),
                title: draft.title.clone(),
                work_items: draft.work_items.clone(),
                ..Default::default()
            }
        })
        .is_err()
    );
    assert_eq!(host.requests().len(), before);

    draft.work_items = vec!["sample-item".into()];
    let creation = form.handle(Action::Submit { draft }).unwrap();
    assert_eq!(creation["labelsPending"], true);
    assert!(creation["labelError"].is_null());
    let receipt = form.handle(Action::AttachLabels).unwrap();
    assert_eq!(creation["created"], receipt["created"]);
    assert!(receipt["labelError"].as_str().unwrap().contains("503"));
    assert!(receipt["wipUnconfirmed"].is_null());
    assert_eq!(form.created.as_ref().unwrap().state(), Some("UNDER_DEV"));
    let id = receipt["created"].as_u64().unwrap();
    let retried = form.handle(Action::RetryLabels).unwrap();
    assert_eq!(retried, json!({"created":id}));
    let writes: Vec<_> = host
        .requests()
        .into_iter()
        .filter(|r| r.method == "POST")
        .collect();
    assert_eq!(writes.len(), 3);
    assert!(writes[0].url.ends_with("/repositories/7/changeRequests"));
    let created: Value = serde_json::from_slice(writes[0].body.as_deref().unwrap()).unwrap();
    assert_eq!(created["title"], "[wip] Review price formatting");
    assert_eq!(created["triggerAIReviewRun"], true);
    assert_eq!(created["workItemIds"], "sample-item");
    assert!(
        writes[2]
            .url
            .ends_with(&format!("/changeRequests/{id}/labels"))
    );
    let labels: Value = serde_json::from_slice(writes[2].body.as_deref().unwrap()).unwrap();
    assert_eq!(labels, json!({"label_id_list":["improvement"]}));
}

#[test]
fn creation_form_loads_repo_templates_recent_reviewers_and_project_work_items() {
    use super::creation::{Action, Draft, Session};
    use serde_json::{Value, json};
    let (host, api) = wire();
    let mut form = Session::new(api);
    let before = host.requests().len();
    assert!(
        form.handle(Action::ProjectWorkItems {
            project: "checkout".into(),
            page: 1,
            query: "price".into()
        })
        .is_err()
    );
    assert!(
        form.handle(Action::TemplateText {
            path: "README.md".into()
        })
        .is_err()
    );
    assert_eq!(host.requests().len(), before);
    let markdown = form.handle(Action::Markdown {
        text: "# Verification\n\n- [x] done\n\n[Link](https://example.com/) ![Alt](https://example.com/image.png)\n\n<script>bad()</script>".into()
    }).unwrap();
    let html = markdown["html"].as_str().unwrap();
    assert!(html.contains("<h1>Verification</h1>") && html.contains("checked"));
    assert!(
        html.contains("&lt;script&gt;") && html.contains("Alt") && html.contains("markdown-link")
    );
    assert!(!html.contains("<script>") && !html.contains("<img") && !html.contains("https://"));
    assert_eq!(host.requests().len(), before);

    let recent = form.handle(Action::RecentReviewers).unwrap();
    assert_eq!(
        recent,
        json!([{"name":"Alex","userId":"me","username":null}])
    );
    let projects = form
        .handle(Action::Projects {
            page: 1,
            query: "Checkout".into(),
        })
        .unwrap();
    assert_eq!(projects["rows"][0]["id"], "checkout");
    let items = form
        .handle(Action::ProjectWorkItems {
            project: "checkout".into(),
            page: 1,
            query: "price".into(),
        })
        .unwrap();
    assert_eq!(items["rows"][0]["serialNumber"], "DEMO-42");
    let catalog = form.handle(Action::ListTemplates).unwrap();
    assert_eq!(
        catalog,
        json!({"reference":"main","files":[
            {"path":".Aliyun/Pull_Request_Template/Verification.MD"},
            {"path":".gitlab/merge_request_templates/DEFAULT.md"}
        ]})
    );
    let text = form
        .handle(Action::TemplateText {
            path: catalog["files"][0]["path"].as_str().unwrap().into(),
        })
        .unwrap();
    assert!(
        text["text"]
            .as_str()
            .unwrap()
            .starts_with("## Verification")
    );

    form.handle(Action::Branches {
        page: 1,
        query: "".into(),
    })
    .unwrap();
    form.handle(Action::Submit {
        draft: Draft {
            title: "Test checkout changes".into(),
            source: "fix/price-format".into(),
            target: "main".into(),
            description: text["text"].as_str().unwrap().into(),
            reviewers: vec!["me".into()],
            work_items: vec!["sample-item".into()],
            ..Default::default()
        },
    })
    .unwrap();
    let requests = host.requests();
    assert!(requests.iter().any(|r| {
        r.url
            .ends_with("projectIds=7&authorIds=me&orderBy=created_at&sort=desc")
    }));
    let search = requests
        .iter()
        .find(|r| r.url.ends_with("/workitems:search"))
        .unwrap();
    let search_body: Value = serde_json::from_slice(search.body.as_ref().unwrap()).unwrap();
    assert_eq!(search_body["spaceId"], "checkout");
    let conditions: Value =
        serde_json::from_str(search_body["conditions"].as_str().unwrap()).unwrap();
    assert_eq!(
        conditions["conditionGroups"][0][0]["value"],
        json!(["price"])
    );
    let create: Value =
        serde_json::from_slice(requests.last().unwrap().body.as_ref().unwrap()).unwrap();
    assert_eq!(create["workItemIds"], "sample-item");
    assert_eq!(create["reviewerUserIds"], json!(["me"]));
}

#[test]
fn creation_wip_prefix_is_preserved_and_needs_a_title() {
    use super::creation::Draft;
    let _host = MockHost::install();
    let mut draft = Draft {
        source: "feature".into(),
        target: "main".into(),
        title: format!("[WIP]{}", "题".repeat(251)),
        wip: true,
        ..Default::default()
    };
    assert_eq!(draft.payload(7).title, draft.title);
    assert!(draft.payload(7).validate(7).is_ok());
    draft.title.push('目');
    assert!(draft.payload(7).validate(7).is_err());
    draft.title = "[wIp] ".into();
    assert!(draft.payload(7).validate(7).is_err());
}

#[test]
fn ai_review_checks_the_entire_comparison_before_writing() {
    use super::creation::{Action, CompareList, Draft, Session};
    use serde_json::json;
    let (host, api) = wire();
    host.on_fetch(|req| {
        let path = req
            .url
            .strip_prefix("https://openapi-rdc.aliyuncs.com/oapi/v1")
            .unwrap();
        let data = if path.contains("/compares?") {
            let mut diffs = vec![
                json!({"newPath":"file","newFile":false,"deletedFile":false,
                "renamedFile":false,"binary":false,"addLines":0,"delLines":0});
                400
            ];
            diffs[399]["addLines"] = json!(19000);
            diffs[399]["delLines"] = json!(38297);
            json!({"commits":vec![json!({"id":"abc"});1001], "diffs":diffs})
        } else {
            sample::response(
                path,
                req.body.as_deref().map(|b| std::str::from_utf8(b).unwrap()),
            )
            .unwrap()
        };
        Ok(HttpResponse {
            status: 200,
            headers: vec![],
            body: serde_json::to_vec(&data).unwrap(),
        })
    });
    let mut comparison = api.compare_branches("feature", "main").unwrap();
    comparison.commits.truncate(1000);
    comparison.diffs.truncate(200);
    comparison.lines.deleted = 1000;
    assert_eq!(comparison.ai_review_limit(), None);
    comparison.lines.deleted += 1;
    assert!(
        comparison
            .ai_review_limit()
            .unwrap()
            .contains("20001/20000")
    );
    comparison.lines.incomplete = true;
    assert!(
        comparison
            .ai_review_limit()
            .unwrap()
            .contains("≥20001/20000")
    );

    let mut form = Session::new(api);
    form.handle(Action::Branches {
        page: 1,
        query: String::new(),
    })
    .unwrap();
    let draft = |ai_review| Draft {
        source: "fix/price-format".into(),
        target: "main".into(),
        title: "Review".into(),
        ai_review,
        ..Default::default()
    };
    let comparison = form
        .handle(Action::Compare {
            source: draft(true).source,
            target: draft(true).target,
            list: CompareList::Commits,
            offset: 0,
        })
        .unwrap();
    let reason = comparison["aiReviewLimit"].as_str().unwrap();
    for count in ["400/200", "57297/20000", "1001/1000"] {
        assert!(reason.contains(count));
    }
    let before = host.requests().len();
    assert_eq!(
        form.handle(Action::Submit { draft: draft(true) })
            .unwrap_err(),
        reason
    );
    assert_eq!(host.requests().len(), before);
    form.handle(Action::OpenAiReviewDocs).unwrap();
    assert_eq!(
        host.opened_urls(),
        ["https://help.aliyun.com/zh/yunxiao/user-guide/ai-intelligent-code-review"]
    );
    form.handle(Action::Submit {
        draft: draft(false),
    })
    .unwrap();
    let requests = host.requests();
    assert_eq!(requests.len(), before + 2);
    assert!(requests[before].url.ends_with("/platform/user"));
    let payload: serde_json::Value =
        serde_json::from_slice(requests[before + 1].body.as_ref().unwrap()).unwrap();
    assert!(payload.get("triggerAIReviewRun").is_none());
}

#[test]
fn creation_picker_recommendations_and_related_items_use_the_current_scope() {
    use super::creation::{Action, Session};
    use serde_json::{Value, json};
    let (host, api) = wire();
    let mut form = Session::new(api);
    let page = |query: &str| Action::ReviewerPage {
        page: 1,
        query: query.into(),
    };
    let people = form.handle(page("")).unwrap();
    assert_eq!(people["rows"].as_array().unwrap().len(), 3);
    assert!(
        people["rows"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["name"] == "Alex")
    );
    assert_eq!(people["more"], false);
    assert!(
        host.requests()
            .last()
            .unwrap()
            .url
            .ends_with("/repositories/7/members")
    );
    let filtered = form.handle(page("Sam")).unwrap();
    assert!(
        filtered["rows"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["id"] == "sam")
    );
    let search = host.requests().pop().unwrap();
    assert!(search.url.ends_with("/members:search"));
    assert_eq!(
        serde_json::from_slice::<Value>(&search.body.unwrap()).unwrap()["query"],
        "Sam"
    );
    form.handle(Action::Projects {
        page: 1,
        query: String::new(),
    })
    .unwrap();
    let items = form
        .handle(Action::ProjectWorkItems {
            project: "checkout".into(),
            page: 1,
            query: String::new(),
        })
        .unwrap();
    assert_eq!(items["rows"][0]["categoryId"], "Bug");
    assert_eq!(items["rows"][0]["assignedTo"]["name"], "Alex");
    let requests = host.requests();
    let body: Value =
        serde_json::from_slice(requests.last().unwrap().body.as_ref().unwrap()).unwrap();
    assert_eq!(body["spaceId"], "checkout");
    let conditions: Value = serde_json::from_str(body["conditions"].as_str().unwrap()).unwrap();
    let groups = &conditions["conditionGroups"];
    for (i, field) in ["assignedTo", "creator"].into_iter().enumerate() {
        assert_eq!(groups[i][0]["fieldIdentifier"], field);
        assert_eq!(groups[i][0]["value"], json!(["me"]));
    }
}

#[test]
fn label_edits_require_a_known_repository_label_and_a_separate_request_id() {
    use super::creation::{Action, Session};
    use serde_json::{Value, json};
    let (host, api) = wire();
    let mut form = Session::new(api);
    let save = |label_id: Option<&str>| {
        serde_json::from_value::<Action>(json!({
            "id": 12, "action": "saveLabel", "labelId": label_id,
            "name": " Fix ", "color": "#006AD4", "description": "Repair"
        }))
        .unwrap()
    };
    let before = host.requests().len();
    assert!(form.handle(save(Some("unknown"))).is_err());
    assert_eq!(host.requests().len(), before);
    with_current_user(&host, |req| {
        let body: Value = serde_json::from_slice(req.body.as_ref().unwrap()).unwrap();
        assert_eq!(
            body,
            json!({"label_name":"Fix","label_color":"#006AD4","label_description":"Repair"})
        );
        Ok(HttpResponse {
            status: 200,
            headers: vec![],
            body: br##"{"id":"abc","name":"Fix","color":"#006AD4","description":"Repair"}"##
                .to_vec(),
        })
    });
    assert_eq!(form.handle(save(None)).unwrap()["id"], "abc");
    assert_eq!(
        form.handle(save(Some("abc"))).unwrap()["description"],
        "Repair"
    );
    let requests = host.requests();
    assert_eq!(requests.len(), before + 4);
    assert!(requests[before].url.ends_with("/platform/user"));
    assert_eq!(requests[before + 1].method, "POST");
    assert!(requests[before + 1].url.ends_with("/repositories/7/labels"));
    assert!(requests[before + 2].url.ends_with("/platform/user"));
    assert_eq!(requests[before + 3].method, "PUT");
    assert!(
        requests[before + 3]
            .url
            .ends_with("/repositories/7/labels/abc")
    );
}

#[test]
fn create_rejects_invalid_drafts_without_a_request_and_does_not_retry_uncertain_writes() {
    use super::{
        api::CreateError,
        creation::{Action, Session},
    };
    let (host, api) = wire();
    let mut draft = super::creation::Draft {
        title: "Review test change".into(),
        source: "fix/test".into(),
        target: "fix/test".into(),
        ..Default::default()
    };
    let before = host.requests().len();
    assert!(matches!(
        api.create(&draft.payload(7)),
        Err(CreateError::Rejected(_))
    ));
    draft.target = "main".into();
    assert!(matches!(
        api.create(&draft.payload(8)),
        Err(CreateError::Rejected(_))
    ));
    assert_eq!(host.requests().len(), before);

    with_current_user(&host, |_| {
        Ok(HttpResponse {
            status: 403,
            headers: vec![],
            body: vec![],
        })
    });
    assert!(
        matches!(api.create(&draft.payload(7)), Err(CreateError::Rejected(e)) if e.contains("403"))
    );
    with_current_user(&host, |_| {
        Ok(HttpResponse {
            status: 201,
            headers: vec![],
            body: br#"{"unexpected":true}"#.to_vec(),
        })
    });
    assert!(matches!(
        api.create(&draft.payload(7)),
        Err(CreateError::Unconfirmed)
    ));
    assert_eq!(host.requests().len(), before + 4);
    for [identity, write] in host.requests()[before..].as_chunks::<2>().0 {
        assert!(identity.url.ends_with("/platform/user"));
        assert_eq!(write.method, "POST");
    }

    with_current_user(&host, |r| {
        let (status, body) = if r.url.contains("/branches?") {
            (200, br#"[{"name":"fix/test"},{"name":"main"}]"#.to_vec())
        } else {
            (201, br#"{"unexpected":true}"#.to_vec())
        };
        Ok(HttpResponse {
            status,
            headers: vec![],
            body,
        })
    });
    let mut form = Session::new(api);
    form.handle(Action::Branches {
        page: 1,
        query: "".into(),
    })
    .unwrap();
    let receipt = form.handle(Action::Submit { draft }).unwrap();
    assert_eq!(receipt["unconfirmed"], true);
    let before = host.requests().len();
    let result = form
        .handle(Action::Submit {
            draft: Default::default(),
        })
        .unwrap();
    assert_eq!(result, receipt);
    assert_eq!(host.requests().len(), before);
}

#[test]
fn inbox_paging_preserves_rows_and_retries_the_same_page() {
    use super::{api::PAGE, inbox::RequestList};
    use std::sync::atomic::{AtomicUsize, Ordering};
    let (host, api) = wire();
    let sequence = AtomicUsize::new(0);
    host.on_fetch(move |req| {
        let call = sequence.fetch_add(1, Ordering::Relaxed);
        let page = [1, 2, 2, 1][call];
        assert!(req.url.contains(&format!("?page={page}&")));
        assert!(req.url.contains("search=order"));
        let rows = if page == 1 {
            (1..=PAGE).map(|id| (7, id)).collect::<Vec<_>>()
        } else {
            vec![(7, PAGE), (8, PAGE), (7, PAGE + 1)]
        };
        let rows = rows
            .into_iter()
            .map(|(repo, id)| {
                serde_json::json!({
                    "localId": id, "targetProjectId": repo, "sourceProjectId": repo,
                    "title": "order", "sourceBranch": "fix", "targetBranch": "main",
                    "status": "OPENED", "detailUrl": "", "author": {"name":"Sam"},
                    "reviewers": [{"userId":"me","name":"Me","hasReviewed": call == 3}]
                })
            })
            .collect::<Vec<_>>();
        Ok(HttpResponse {
            status: if call == 1 { 503 } else { 200 },
            headers: vec![],
            body: serde_json::to_vec(&rows).unwrap(),
        })
    });
    let mut list = RequestList::fetch(
        &api,
        ListQuery {
            search: "order".into(),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(list.rows.len(), PAGE);
    assert!(list.can_load_more());
    assert!(list.load_more(&api).is_err());
    assert_eq!(list.rows.len(), PAGE);
    list.load_more(&api).unwrap();
    assert_eq!(list.rows.len(), PAGE + 2);
    assert_eq!(list.rows[PAGE].target_project_id, 8);
    assert!(!list.can_load_more());
    list.load_more(&api).unwrap();
    let filtered = RequestList::fetch(
        &api,
        ListQuery {
            search: "order".into(),
            ..ListQuery::opened(Filter::Pending)
        },
    )
    .unwrap();
    assert!(filtered.rows.is_empty());
    assert!(filtered.can_load_more());
}

#[test]
fn local_conflicts_use_selected_commits_and_distinguish_failure_from_conflict() {
    use super::creation::{Action, Session};
    use openidea_plugin::ProcessOutput;
    use serde_json::json;

    let (host, api) = wire();
    let host = host.with_capabilities(&[
        "project.read",
        "vcs.read",
        "secrets",
        "net:openapi-rdc.aliyuncs.com",
    ]);
    host.set_project_root(Some("/demo"));
    let source = "a".repeat(40);
    let target = "b".repeat(40);
    let rows = json!([
        {"name":"feature","commit":{"id":source}},
        {"name":"main","commit":{"id":target}},
    ]);
    let moved = "c".repeat(40);
    let updated = json!([{"name":"feature","commit":{"id":moved}}]);
    host.on_fetch(move |request| {
        assert!(request.url.contains("/branches?"));
        Ok(HttpResponse {
            status: 200,
            headers: vec![],
            body: if request.url.ends_with("search=feature") {
                &updated
            } else {
                &rows
            }
            .to_string()
            .into_bytes(),
        })
    });
    let mut form = Session::new(api);
    form.handle(Action::Branches {
        page: 1,
        query: String::new(),
    })
    .unwrap();
    let action = |sha: &str| {
        serde_json::from_value::<Action>(json!({
            "action": "checkConflicts", "source": "feature", "target": "main",
            "sourceSha": sha, "targetSha": target
        }))
        .unwrap()
    };
    // Browsing a newer tip must neither change the active comparison nor permit a stale selection.
    form.handle(Action::Branches {
        page: 1,
        query: "feature".into(),
    })
    .unwrap();
    let select = |sha: &str| Action::SelectBranch {
        name: "feature".into(),
        sha: Some(sha.into()),
    };
    assert!(form.handle(select(&source)).is_err());
    let ctx = host.invocation();
    assert!(
        form.handle_in(action(&source), Some(&ctx))
            .unwrap_err()
            .contains("process:git")
    );
    let host = host.with_capabilities(&["project.read", "vcs.read", "process:git"]);
    assert!(form.handle_in(action(&target), Some(&ctx)).is_err());
    assert!(host.process_runs().is_empty());

    for (status, tree, verdict) in [
        (Some(0), true, Some(false)),
        (Some(1), true, Some(true)),
        (Some(1), false, None),
        (Some(128), false, None),
        (None, false, None),
    ] {
        let tips = format!("{target}\n{source}\n");
        host.on_process("git", move |args, stdin| {
            if let Some(data) = stdin {
                assert_eq!(data, tips);
                return Ok(ProcessOutput {
                    status: Some(0),
                    stdout: data.lines().map(|id| format!("{id} commit 10\n")).collect(),
                    ..Default::default()
                });
            }
            let first = args.iter().position(|s| s == "merge-tree").unwrap();
            assert!(args[first..].contains(&"--write-tree".to_owned()));
            assert!(!args.contains(&"--quiet".to_owned()));
            assert_eq!(args[args.len() - 2..], ["b".repeat(40), "a".repeat(40)]);
            Ok(ProcessOutput {
                status,
                stdout: if tree { "c".repeat(40) } else { String::new() },
                ..Default::default()
            })
        });
        let result = form.handle_in(action(&source), Some(&ctx));
        assert_eq!(
            result.ok(),
            verdict.map(|conflicts| json!({"conflicts":conflicts}))
        );
    }
    form.handle(select(&moved)).unwrap();
    assert!(
        form.handle_in(action(&source), Some(&ctx))
            .unwrap_err()
            .contains("Comparison changed")
    );
    assert!(host.opened_urls().is_empty());
}

#[test]
fn local_conflicts_fetch_only_missing_objects_once_from_matching_remote() {
    use openidea_plugin::ProcessOutput;
    use std::{cell::Cell, rc::Rc};

    let (host, api) = wire();
    let host = host.with_capabilities(&[
        "project.read",
        "vcs.read",
        "process:git",
        "secrets",
        "net:openapi-rdc.aliyuncs.com",
    ]);
    host.set_project_root(Some("/demo"));
    let project = host.invocation().project().unwrap();
    host.on_fetch(|request| {
        assert!(request.url.ends_with("/repositories/7"));
        Ok(HttpResponse {
            status: 200,
            headers: vec![],
            body: br#"{"id":7,"webUrl":"https://codeup.aliyun.com/sample/team/demo"}"#.to_vec(),
        })
    });
    let fetched = Rc::new(Cell::new(false));
    let done = fetched.clone();
    let remote = "git@codeup.aliyun.com:sample/team/demo.git";
    host.on_process("git", move |args, stdin| {
        let has = |option: &str| args.iter().any(|s| s == option);
        let stdout = if has("cat-file") {
            let mut ids = stdin.unwrap().lines();
            let first = ids.next().unwrap();
            let second = ids.next().unwrap();
            let kind = if done.get() { "commit 123" } else { "missing" };
            format!("{first} commit 234\n{second} {kind}\n")
        } else if has("get-url") {
            assert_eq!(args.last().unwrap(), "upstream");
            format!("{remote}\n")
        } else if has("fetch") {
            assert!(has("--refmap=") && has("--no-write-fetch-head") && has("--no-tags"));
            assert_eq!(
                args[args.len() - 2..],
                ["upstream".to_owned(), "a".repeat(40)]
            );
            assert!(!has(&"b".repeat(40)));
            assert!(!done.replace(true));
            String::new()
        } else {
            assert!(has("merge-tree") && done.get());
            "c".repeat(40)
        };
        Ok(ProcessOutput {
            status: Some(0),
            stdout,
            ..Default::default()
        })
    });
    let check = || super::conflict::check(&project, &api, &"b".repeat(40), &"a".repeat(40));
    let other = ("origin", "git@codeup.aliyun.com:sample/team/other.git");
    host.set_vcs_remotes(&[other]);
    assert!(check().is_err());
    assert!(!fetched.get());
    host.set_vcs_remotes(&[other, ("upstream", remote)]);
    assert!(!check().unwrap());
    assert!(fetched.get());
    assert!(!check().unwrap());
    assert!(host.opened_urls().is_empty());
}

fn select_filter(
    list: &crate::inbox::RequestList,
    api: &crate::api::Api,
    field: &str,
    ids: &[&str],
) -> Option<ListQuery> {
    let mut picker = crate::filters::Picker::start(list, field).unwrap();
    picker.initial(api).unwrap();
    picker
        .apply(list, &ids.iter().map(|v| v.to_string()).collect::<Vec<_>>())
        .unwrap()
}

#[test]
fn member_pickers_share_profiles_without_exposing_them_in_filter_state() {
    use super::{
        creation::{Action, Session},
        inbox::RequestList,
    };
    use serde_json::json;
    let (host, api) = wire();
    let list = RequestList::fetch(&api, ListQuery::opened(Filter::All)).unwrap();
    let before = host.requests().len();
    host.on_fetch(|req| {
        let rows = if req.url.ends_with("/members:search") {
            json!([{"userId":"me","name":"Alex","email":"a@example.test"},
                   {"userId":"alex2","name":"Alex","email":"b@example.test"}])
        } else {
            assert!(req.url.ends_with("/repositories/7/members"));
            json!([{"memberType":"USERS","userId":"me","name":"Alex","username":"aliyun_ram:alex_123","accessLevel":30,"avatarUrl":"https://example.invalid/profile"},
                   {"memberType":"USERS","userId":"blocked","name":"Blocked","state":"blocked"}])
        };
        Ok(HttpResponse {status:200, headers:vec![], body:serde_json::to_vec(&rows).unwrap()})
    });
    let mut picker = crate::filters::Picker::start(&list, "author").unwrap();
    let page = picker.initial(&api).unwrap();
    assert_eq!(page["viewer"], api.uid);
    assert_eq!(page["rows"].as_array().unwrap().len(), 2);
    assert_eq!(page["rows"][0]["username"], "aliyun_ram:alex_123");
    assert_eq!(page["rows"][0]["accessLevel"], 30);
    assert_eq!(page["rows"][0]["email"], "a@example.test");
    assert!(page["rows"][0]["avatar"].is_null());
    let q = picker.apply(&list, &["me".into()]).unwrap().unwrap();
    assert_eq!(
        serde_json::to_value(&q.authors).unwrap(),
        json!([{"id":"me","name":"Alex"}])
    );
    let mut form = Session::new(api.clone());
    let repo = form
        .handle(Action::ReviewerPage {
            page: 1,
            query: String::new(),
        })
        .unwrap();
    assert_eq!(repo["viewer"], api.uid);
    assert_eq!(repo["rows"][0]["username"], page["rows"][0]["username"]);
    assert_eq!(repo["rows"][0]["accessLevel"], 30);
    assert!(!form.reviewers.contains("blocked"));
    let org = form
        .handle(Action::ReviewerPage {
            page: 1,
            query: "Alex".into(),
        })
        .unwrap();
    assert_eq!(org["rows"][1]["email"], "b@example.test");
    assert_eq!(host.requests().len(), before + 4);
}

#[test]
fn member_filter_searches_the_organization_and_keeps_repository_choices() {
    use super::inbox::RequestList;
    use serde_json::json;
    let (host, api) = wire();
    let list = RequestList::fetch(&api, ListQuery::opened(Filter::All)).unwrap();
    host.on_fetch(|req| {
        let rows = if req.url.ends_with("/members:search") {
            let data: serde_json::Value = serde_json::from_slice(req.body.as_ref().unwrap()).unwrap();
            if data["query"] == "" {
                return Ok(HttpResponse { status: 200, headers: vec![], body: b"[]".to_vec() });
            }
            if data["query"] == "Sam" {
                return Ok(HttpResponse {
                    status: 503,
                    headers: vec![],
                    body: b"Unavailable".to_vec(),
                });
            }
            assert_eq!(data["query"], "Lin");
            assert_eq!(data["page"], 1);
            json!([{"userId":"lin","name":"Lin"},{"userId":"lin2","name":"Lin"}])
        } else {
            assert!(req.url.ends_with("/repositories/7/members"));
            json!([{"memberType":"USERS","userId":"lin","name":"Lin"},{"memberType":"USERS","userId":"sam","name":"Sam"}])
        };
        Ok(HttpResponse {
            status: 200,
            headers: vec![],
            body: serde_json::to_vec(&rows).unwrap(),
        })
    });
    for (field, search, user) in [
        ("author", " Lin ", "lin2"),
        ("reviewer", "Lin", "sam"),
        ("reviewer", "Sam", "sam"),
    ] {
        let mut picker = crate::filters::Picker::start(&list, field).unwrap();
        picker.initial(&api).unwrap();
        let page = picker.page(&api, search, 1).unwrap();
        assert_eq!(page["error"].is_string(), search == "Sam");
        let q = picker.apply(&list, &[user.into()]).unwrap().unwrap();
        let selected = if field == "author" {
            q.authors
        } else {
            q.reviewers
        };
        assert_eq!(selected[0].id, user);
    }
    let mut picker = crate::filters::Picker::start(&list, "author").unwrap();
    picker.initial(&api).unwrap();
    picker.page(&api, "Lin", 1).unwrap();
    assert!(picker.apply(&list, &["unknown".into()]).is_err());
    drop(picker);
    assert!(list.query.authors.is_empty());
}

#[test]
fn inbox_combines_multi_selects_and_hides_review_types_outside_open_requests() {
    use super::inbox::RequestList;
    let (host, api) = wire();
    let list = RequestList::fetch(&api, ListQuery::opened(Filter::All)).unwrap();
    let q = select_filter(&list, &api, "author", &["lin", "sam"]).unwrap();
    assert_eq!(q.authors.len(), 2);
    let list = RequestList::fetch(&api, q).unwrap();
    assert_eq!(list.rows.len(), 2);
    assert!(
        host.requests()
            .iter()
            .any(|r| r.url.contains("authorIds=lin,sam"))
    );
    let q = select_filter(&list, &api, "label", &["bug", "improvement"]).unwrap();
    assert_eq!(q.labels.len(), 2);
    let list = RequestList::fetch(&api, q).unwrap();
    assert_eq!(list.rows.len(), 1);
    assert_eq!(list.scanned, 1);
    let requests = host.requests();
    let url = &requests.last().unwrap().url;
    assert!(url.contains("authorIds=lin,sam") && url.contains("labelIds=bug,improvement"));
    let q = select_filter(&list, &api, "label", &["bug"]).unwrap();
    assert_eq!(q.labels.len(), 1);
    let empty = select_filter(&list, &api, "label", &["improvement"]).unwrap();
    let mut filtered = RequestList::fetch(&api, empty).unwrap();
    assert_eq!(filtered.scanned, 0);
    let clear = select_filter(&filtered, &api, "label", &[]).unwrap();
    filtered.apply(&api, clear).unwrap();
    assert_eq!(filtered.rows.len(), 2);
    assert!(!host.requests().last().unwrap().url.contains("labelIds"));
    let q = list.choose("openidea.choice.off.closed").unwrap();
    let list = RequestList::fetch(&api, q).unwrap();
    assert!(!list.fields().iter().any(|f| f.0 == "kinds"));
}

#[test]
fn inbox_type_all_clears_only_the_type_and_keeps_the_current_scope() {
    use super::inbox::RequestList;
    let (_host, api) = wire();
    let mut query = ListQuery::opened(Filter::Mine);
    query.target = Some("main".into());
    query.search = "金额".into();
    let list = RequestList::fetch(&api, query.clone()).unwrap();
    let action = "openidea.filter.kinds";
    let caption = |list: &RequestList| {
        list.filter_controls()
            .into_iter()
            .find(|(id, _)| id == action)
            .unwrap()
            .1
    };
    assert_eq!(caption(&list), "Type: All");
    assert!(select_filter(&list, &api, "kinds", &[]).is_none());

    for (key, label) in [("UNDER_DEV", "Draft (WIP)"), ("UNDER_REVIEW", "In review")] {
        let selected = select_filter(&list, &api, "kinds", &[key]).unwrap();
        assert_eq!(selected.kinds, [key]);
        let filtered = RequestList::fetch(&api, selected).unwrap();
        assert_eq!(caption(&filtered), format!("Type: {label}"));
        let mut picker = crate::filters::Picker::start(&filtered, "kinds").unwrap();
        assert_eq!(picker.initial(&api).unwrap()["selected"][0]["id"], key);
        drop(picker);
        assert_eq!(filtered.query.kinds, [key]);
        assert_eq!(
            select_filter(&filtered, &api, "kinds", &[]),
            Some(query.clone())
        );
    }
}

#[test]
fn inbox_pickers_combine_cancel_reset_and_keep_scope() {
    use super::inbox::RequestList;
    let (host, api) = wire();
    let mut list = RequestList::fetch(&api, ListQuery::opened(Filter::All)).unwrap();
    assert_eq!(list.rows.len(), 2);
    let ids = |list: &RequestList| {
        list.state_tabs()
            .into_iter()
            .map(|tab| tab.id)
            .chain(list.filter_controls().into_iter().map(|v| v.0))
            .collect::<Vec<_>>()
    };
    let defaults = [
        "openidea.choice.on.opened",
        "openidea.choice.off.merged",
        "openidea.choice.off.closed",
        "openidea.choice.off.all",
        "openidea.filter.author",
        "openidea.filter.reviewer",
        "openidea.filter.kinds",
        "openidea.filter.target",
        "openidea.filter.label",
    ];
    assert_eq!(ids(&list), defaults);
    assert!(list.choose("openidea.choice.on.opened").is_none());
    assert!(select_filter(&list, &api, "kinds", &[]).is_none());
    for (field, keys) in [
        ("author", vec!["lin"]),
        ("reviewer", vec!["me"]),
        ("kinds", vec!["UNDER_DEV", "UNDER_REVIEW"]),
        ("target", vec!["main"]),
        ("label", vec!["bug"]),
        ("search", vec![" 金额 "]),
    ] {
        let changed = if field == "search" {
            list.search(keys[0])
        } else {
            select_filter(&list, &api, field, &keys)
        };
        if field == "kinds" {
            assert!(changed.is_none(), "Both types include all opened requests");
            continue;
        }
        let q = changed.unwrap();
        list = RequestList::fetch(&api, q).unwrap();
        assert_eq!(list.rows.len(), 1, "{field}");
        assert_eq!(list.rows[0].local_id, 42);
    }
    assert_eq!(
        ids(&list),
        defaults.into_iter().chain(["reset"]).collect::<Vec<_>>()
    );
    assert!(
        list.filter_controls()
            .iter()
            .any(|v| v.0 == "openidea.filter.target" && v.1.ends_with("main"))
    );
    let filtered = select_filter(&list, &api, "kinds", &["UNDER_REVIEW"]).unwrap();
    assert_eq!(filtered.kinds, ["UNDER_REVIEW"]);
    list = RequestList::fetch(&api, filtered).unwrap();
    assert!(
        select_filter(&list, &api, "kinds", &[])
            .unwrap()
            .kinds
            .is_empty()
    );
    assert_eq!(list.query.target.as_deref(), Some("main"));
    assert_eq!(list.query.reviewers[0].name, "Alex");
    assert!(
        list.filter_controls()
            .iter()
            .any(|(id, label)| id == "openidea.filter.reviewer" && label.ends_with("Alex"))
    );
    assert_eq!(list.query.labels[0].id, "bug");
    assert_eq!(list.query.search, "金额");
    assert!(host.requests().last().unwrap().url.contains(
        "authorIds=lin&reviewerIds=me&labelIds=bug&state=opened&search=%E9%87%91%E9%A2%9D"
    ));
    assert!(
        !host
            .requests()
            .iter()
            .any(|r| r.url.ends_with("/42/labels"))
    );
    assert!(select_filter(&list, &api, "target", &["main"]).is_none());
    assert!(
        select_filter(&list, &api, "target", &[])
            .unwrap()
            .target
            .is_none()
    );
    assert_eq!(list.query.target.as_deref(), Some("main"));
    let q = list.choose("openidea.choice.off.merged").unwrap();
    assert!(q.kinds.is_empty());
    assert_eq!(q.labels, list.query.labels);
    let previous = list.rows[0].clone();
    let mut changed = previous.clone();
    changed.status = Some("MERGED".into());
    assert!(!list.sync_detail(&previous, &changed, &api.uid));
    assert!(list.rows.is_empty());
    assert_eq!(list.counts[ListState::Opened as usize], Some(0));
    assert_eq!(
        list.choose("reset").unwrap(),
        ListQuery::opened(Filter::All)
    );
    let mine = RequestList::fetch(&api, ListQuery::opened(Filter::Mine)).unwrap();
    assert!(crate::filters::Picker::start(&mine, "author").is_err());
    assert!(!mine.fields().iter().any(|v| v.0 == "author"));
    let q = mine.choose("openidea.choice.off.merged").unwrap();
    let mine = RequestList::fetch(&api, q).unwrap();
    assert_eq!(mine.rows[0].local_id, 39);
    assert_eq!(
        mine.choose("reset").unwrap(),
        ListQuery::opened(Filter::Mine)
    );
    let pending = RequestList::fetch(&api, ListQuery::opened(Filter::Pending)).unwrap();
    assert_eq!(
        ids(&pending)
            .iter()
            .filter(|id| id.starts_with("openidea.choice."))
            .count(),
        1
    );
    assert_eq!(ids(&pending)[0], "openidea.choice.on.opened");
    assert!(!pending.state_tabs()[0].enabled);
    assert!(pending.choose("openidea.choice.off.merged").is_none());
    assert!(crate::filters::Picker::start(&pending, "reviewer").is_err());
    assert!(pending.fields().iter().any(|v| v.0 == "label"));
    assert!(!pending.fields().iter().any(|v| v.0 == "reviewer"));
}

#[test]
fn inbox_state_counts_use_scoped_totals_and_cap_badges_only() {
    use super::inbox::RequestList;
    let (host, api) = wire_with_budget(None, 60_000);
    let before = host.requests().len();
    host.on_fetch(|req| {
        assert!(req.url.contains("projectIds=7&authorIds=me&reviewerIds=me"));
        assert!(req.url.contains("search=fix%26a"));
        let total = if req.url.contains("state=opened") {
            0
        } else if req.url.contains("state=merged") {
            123
        } else {
            assert!(req.url.contains("state=closed"));
            76
        };
        let mut body = sample::response("/changeRequests?authorIds=me", None).unwrap();
        if total == 0 {
            body = serde_json::json!([]);
        }
        Ok(HttpResponse {
            status: 200,
            headers: vec![("X-Total".into(), total.to_string())],
            body: serde_json::to_vec(&body).unwrap(),
        })
    });
    let q = ListQuery {
        search: "fix&a".into(),
        reviewers: vec![Choice {
            id: "me".into(),
            name: "Me".into(),
        }],
        ..ListQuery::opened(Filter::Mine)
    };
    let mut list = RequestList::fetch(&api, q).unwrap();
    assert_eq!(list.counts, [Some(0), None, None, None]);
    assert_eq!(host.requests().len() - before, 1);
    let ticket = list.count_ticket.unwrap();
    assert!(list.finish_counts(&api, ticket));
    assert!(!list.finish_counts(&api, ticket));
    assert_eq!(list.counts, [Some(0), Some(123), Some(76), Some(199)]);
    assert_eq!(
        list.state_tabs()
            .iter()
            .map(|tab| tab.count)
            .collect::<Vec<_>>(),
        [Some(0), Some(123), Some(76), Some(199)]
    );
    let requests = host.requests();
    assert_eq!(requests.len() - before, 3);
    assert!(requests.iter().all(|req| req.timeout_ms == Some(10_000)));
    // Connection, list and optional badges finish independently.
    assert_eq!(host.tasks().len(), 3);
    assert!(host.tasks().iter().all(|task| task.ended));
}

#[test]
fn inbox_retains_pending_totals_only_for_the_same_filters() {
    use super::inbox::RequestList;
    let (host, api) = wire_with_budget(None, 60_000);
    host.on_fetch(|req| {
        let total = if !req.url.contains("perPage=1&") {
            0
        } else if req.url.contains("state=opened") {
            3
        } else {
            100
        };
        Ok(HttpResponse {
            status: 200,
            headers: vec![("X-Total".into(), total.to_string())],
            body: b"[]".to_vec(),
        })
    });
    let mut list = RequestList::fetch(&api, ListQuery::opened(Filter::All)).unwrap();
    assert!(list.finish_counts(&api, list.count_ticket.unwrap()));
    assert_eq!(list.counts, [Some(0), Some(100), Some(100), Some(200)]);

    let merged = list.choose("openidea.choice.off.merged").unwrap();
    list.apply(&api, merged).unwrap();
    assert_eq!(list.counts, [Some(0), Some(0), Some(100), Some(200)]);
    assert!(list.finish_counts(&api, list.count_ticket.unwrap()));
    assert_eq!(list.counts, [Some(3), Some(0), Some(100), Some(103)]);

    list.apply(&api, list.query.clone()).unwrap();
    let pending = list.count_ticket.unwrap();
    assert_eq!(list.counts, [Some(3), Some(0), Some(100), Some(103)]);
    let search = list.search("fix").unwrap();
    list.apply(&api, search).unwrap();
    assert!(!list.finish_counts(&api, pending));
    assert_eq!(list.counts, [None, Some(0), None, None]);
}

#[test]
fn inbox_offers_login_without_contacting_codeup_until_credentials_are_set() {
    use openidea_plugin::views::{ViewEvent, Views};
    use serde_json::{Value, json};
    let host = MockHost::install().with_capabilities(&[
        "project.read",
        "vcs.read",
        "storage",
        "secrets",
        "net:openapi-rdc.aliyuncs.com",
    ]);
    host.set_project_root(Some("/signed-out"));
    host.set_vcs_remotes(&[("origin", "git@codeup.aliyun.com:team/project.git")]);
    super::Codeup
        .handle(
            "codeup",
            ViewEvent::Message(json!({"id":1,"action":"load","window":[1,2,3,4]}).to_string()),
            &host.invocation(),
        )
        .unwrap();
    let reply: Value = serde_json::from_str(&host.view_messages().last().unwrap().1).unwrap();
    let review = &reply["data"]["review"];
    assert_eq!(review["rows"][0]["key"], "error");
    assert!(
        review["toolbar"]
            .as_array()
            .unwrap()
            .iter()
            .any(|b| b["id"] == "login" && b["enabled"] == true)
    );
    assert!(host.requests().is_empty());
    // Even the signed-out path must protect the keychain probe, but it
    // must not start a detached network task or leave progress visible.
    let tasks = host.tasks();
    assert_eq!(tasks.len(), 1);
    assert!(tasks[0].detached_id.is_none() && tasks[0].ended);
    assert_eq!(tasks[0].title, "Connect to Codeup");
}

#[test]
fn inbox_pages_and_counts_use_the_same_label_selection() {
    use super::inbox::RequestList;
    let (host, api) = wire();
    let initial = RequestList::fetch(&api, ListQuery::opened(Filter::All)).unwrap();
    let query = select_filter(&initial, &api, "label", &["improvement", "bug"]).unwrap();
    let before = host.requests().len();
    host.on_fetch(|req| {
        assert!(req.url.contains("/changeRequests?"));
        assert!(req.url.contains("&labelIds=improvement,bug&"));
        let (total, rows) = if req.url.contains("state=opened") {
            assert!(req.url.contains("perPage=20&"));
            let range = if req.url.contains("?page=1&") {
                1..=20
            } else {
                assert!(req.url.contains("?page=2&"));
                21..=21
            };
            let mut row = sample::response("/changeRequests/42", None).unwrap();
            let rows: Vec<_> = range
                .map(|id| {
                    row["localId"] = id.into();
                    row.clone()
                })
                .collect();
            (21, rows)
        } else {
            assert!(req.url.contains("perPage=1&"));
            let mut merged = sample::response("/changeRequests/42", None).unwrap();
            merged["status"] = "MERGED".into();
            if req.url.contains("state=merged") {
                (1, vec![merged])
            } else {
                assert!(req.url.contains("state=closed"));
                (0, vec![])
            }
        };
        Ok(HttpResponse {
            status: 200,
            headers: vec![("X-Total".into(), total.to_string())],
            body: serde_json::to_vec(&rows).unwrap(),
        })
    });
    let mut list = RequestList::fetch(&api, query).unwrap();
    assert_eq!(list.rows.len(), 20);
    assert!(list.can_load_more());
    assert!(list.finish_counts(&api, list.count_ticket.unwrap()));
    assert_eq!(list.counts, [Some(21), Some(1), Some(0), Some(22)]);
    list.load_more(&api).unwrap();
    assert_eq!(list.rows.len(), 21);
    assert!(!list.can_load_more());
    assert_eq!(host.requests().len(), before + 4);

    let mut merged = list.rows[0].clone();
    merged.local_id = 42;
    merged.status = Some("MERGED".into());
    let mut untagged = merged.clone();
    untagged.labels = Some(vec![]);
    assert!(!list.sync_detail(&untagged, &merged, &api.uid));
    assert!(list.count_ticket.is_some());
}

#[test]
fn inbox_keeps_list_labels_when_only_the_review_type_needs_a_detail_lookup() {
    let (host, api) = wire();
    let before = host.requests().len();
    host.on_fetch(|req| {
        let mut row = sample::response("/changeRequests/42", None).unwrap();
        let body = if req.url.ends_with("/changeRequests/42") {
            row.as_object_mut().unwrap().remove("labels");
            row
        } else {
            assert!(req.url.contains("&labelIds=bug&"));
            row["status"] = "OPENED".into();
            serde_json::json!([row])
        };
        Ok(HttpResponse {
            status: 200,
            headers: vec![],
            body: serde_json::to_vec(&body).unwrap(),
        })
    });
    let query = ListQuery {
        labels: vec![Choice {
            id: "bug".into(),
            name: "Bug".into(),
        }],
        kinds: vec!["UNDER_REVIEW".into()],
        ..ListQuery::opened(Filter::All)
    };
    let page = api.list(&query, 1).unwrap();
    assert_eq!(page.rows[0].local_id, 42);
    assert_eq!(host.requests().len(), before + 2);
}

#[test]
fn inbox_sparse_label_pages_use_scoped_lookups_without_losing_progress() {
    use super::inbox::RequestList;
    let (host, api) = wire();
    let before = host.requests().len();
    host.on_fetch(|req| {
        let body = if req.url.ends_with("/42/labels") {
            serde_json::json!([{"id":"bug"}])
        } else if req.url.ends_with("/42") {
            let mut detail = sample::response("/changeRequests/42", None).unwrap();
            detail.as_object_mut().unwrap().remove("labels");
            detail
        } else {
            assert!(req.url.contains("perPage=5"));
            assert!(req.url.contains("&labelIds=bug&"));
            let mut row = sample::response("/changeRequests", None).unwrap()[0].clone();
            row.as_object_mut().unwrap().remove("labels");
            row.as_object_mut().unwrap().remove("status");
            if req.url.contains("?page=1&") {
                row["targetBranch"] = "dev".into();
                serde_json::Value::Array(
                    (1..=5)
                        .map(|i| {
                            row["localId"] = i.into();
                            row.clone()
                        })
                        .collect(),
                )
            } else {
                assert!(req.url.contains("?page=2&"));
                serde_json::json!([row])
            }
        };
        Ok(HttpResponse {
            status: 200,
            headers: vec![("x-total".into(), "6".into())],
            body: serde_json::to_vec(&body).unwrap(),
        })
    });
    let q = ListQuery {
        target: Some("main".into()),
        kinds: vec!["UNDER_REVIEW".into()],
        labels: vec![Choice {
            id: "bug".into(),
            name: "Bug".into(),
        }],
        ..ListQuery::opened(Filter::All)
    };
    let mut list = RequestList::fetch(&api, q).unwrap();
    assert!(list.rows.is_empty() && list.can_load_more());
    assert_eq!(list.scanned, 5);
    assert_eq!(list.counts, [None; 4]);
    list.load_more(&api).unwrap();
    assert_eq!(list.rows[0].local_id, 42);
    assert_eq!(list.scanned, 6);
    assert_eq!(list.counts, [Some(1), None, None, None]);
    assert!(!list.can_load_more());
    assert_eq!(host.requests().len() - before, 4);
}

#[test]
fn detail_tabs_isolate_accounts_and_repositories_and_render_the_selected_pair() {
    let (_host, mut api) = wire();
    let list = api.list(&ListQuery::opened(Filter::Pending), 1).unwrap();
    let mut mr = api.detail(&list.rows[0]).unwrap();
    let key = api.request_key(&mr);
    assert_eq!(key, api.request_key(&list.rows[0]));
    assert_ne!(key, api.request_key(&list.rows[1]));
    let mut other = mr.clone();
    other.target_project_id += 1;
    assert_ne!(key, api.request_key(&other));
    let patches = api.patches(&mr).unwrap();
    let pair = Pair::latest(&patches).unwrap();
    let files = Files::new(&api.org, &mr, pair.range(), api.tree(&mr, &pair).unwrap()).unwrap();
    mr.description = Some("**Example** <script>bad()</script>".into());
    let page = super::detail::overview(&api, &mr, &patches, &pair, Some(&files));
    assert_eq!(page["createdAt"], "2026-10-03T08:00:00Z");
    assert_eq!(page["right"], pair.right.patch_set_biz_id);
    assert_eq!(page["base"], true);
    let reverse = Pair::select(
        &patches,
        &pair.right.patch_set_biz_id,
        &pair.left.patch_set_biz_id,
    )
    .unwrap();
    assert_eq!(
        super::detail::overview(&api, &mr, &patches, &reverse, Some(&files))["base"],
        false
    );
    let mut discussion = super::discussion::Discussion::new(
        api.comments(&mr, false).unwrap(),
        false,
        Some(&files),
        &pair,
    );
    let first = discussion.step(None, false).unwrap();
    let last = discussion.step(Some(&first), true).unwrap();
    assert_ne!(first, last);
    assert_eq!(discussion.step(Some(&last), false), Some(first));
    assert_eq!(page["tree"]["count"], files.changes.len());
    assert_eq!(
        page["tree"]["files"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|row| row["file"].is_object())
            .count(),
        files.changes.len()
    );
    assert!(
        page["description"]["html"]
            .as_str()
            .unwrap()
            .contains("<strong>Example</strong>")
    );
    assert!(!page.to_string().contains("<script>"));
    assert!(!page.to_string().contains("test-only"));
    api.uid.push('2');
    assert_ne!(key, api.request_key(&mr));
}

#[test]
fn detail_actions_verify_state_identity_and_latest_versions_before_writing() {
    use crate::actions::{Change, Opinion, Strategy};
    use crate::creation::Session;
    use serde_json::json;
    let (host, api) = wire();
    let mut mr = api
        .detail(&api.list(&ListQuery::default(), 1).unwrap().rows[0])
        .unwrap();
    assert_eq!(mr.local_id, 42);
    let mut pair = Pair::latest(&api.patches(&mr).unwrap()).unwrap();
    let choices = Session::new(api.clone());
    let approve = Change::Review {
        opinion: Opinion::Pass,
        drafts: vec![],
        comment: String::new(),
    };
    let merge = Change::Merge {
        strategy: Strategy::NoFastForward,
        remove_source_branch: false,
        message: "merge".into(),
    };
    let before = host.requests().len();
    pair.right.commit_id.push('1');
    assert!(approve.apply(&api, &mr, &pair, &choices).is_err());
    assert!(merge.apply(&api, &mr, &pair, &choices).is_err());
    pair.right.commit_id.pop();
    mr.title.push('!');
    assert!(
        Change::Title {
            title: "Edit".into()
        }
        .apply(&api, &mr, &pair, &choices)
        .is_err()
    );
    mr.title.pop();
    assert!(Change::Reopen.apply(&api, &mr, &pair, &choices).is_err());
    assert!(
        Change::Reviewers {
            ids: vec!["unlisted".into()]
        }
        .apply(&api, &mr, &pair, &choices)
        .is_err()
    );
    assert!(
        Change::Labels {
            ids: vec!["unlisted".into()]
        }
        .apply(&api, &mr, &pair, &choices)
        .is_err()
    );
    assert!(
        Change::WorkItem {
            id: "unlisted".into()
        }
        .apply(&api, &mr, &pair, &choices)
        .is_err()
    );
    let mut conflict = sample::response("/changeRequests/42", None).unwrap();
    conflict["conflictCheckStatus"] = json!("HAS_CONFLICT");
    conflict["reviewers"] = json!([]);
    let displayed: Mr = serde_json::from_value(conflict.clone()).unwrap();
    assert!(displayed.can_approve(&api.uid) && displayed.can_review(&api.uid, "NOT_PASS"));
    assert!(!displayed.can_merge());
    host.on_fetch(move |req| {
        let result = if req.url.ends_with("/42") {
            conflict.clone()
        } else {
            sample::response("/changeRequests/42/diffs/patches", None).unwrap()
        };
        Ok(HttpResponse {
            status: 200,
            headers: vec![],
            body: serde_json::to_vec(&result).unwrap(),
        })
    });
    assert!(merge.apply(&api, &mr, &pair, &choices).is_err());
    assert!(
        host.requests()[before..]
            .iter()
            .all(|req| req.method == "GET")
    );
    assert!(
        serde_json::from_value::<Change>(json!({"kind":"merge","strategy":"force","message":""}))
            .is_err()
    );
}

#[test]
fn list_options_apply_to_paging_and_validate_creation_range() {
    let (host, api) = wire();
    let mut query = ListQuery {
        options: ListOptions {
            order: ListOrder::CreatedAsc,
            from: Some("2026-10-01T00:00:00Z".into()),
            through: Some("2026-10-05T23:59:59Z".into()),
        },
        ..ListQuery::default()
    };
    query.options.validate().unwrap();
    api.list(&query, 1).unwrap();
    let requests = host.requests();
    let url = &requests.last().unwrap().url;
    assert!(url.contains("orderBy=created_at&sort=asc"));
    assert!(url.contains("&createdAfter=2026-10-01T00%3A00%3A00Z"));
    assert!(url.contains("&createdBefore=2026-10-05T23%3A59%3A59Z"));
    std::mem::swap(&mut query.options.from, &mut query.options.through);
    assert!(query.options.validate().is_err());
}

#[test]
fn delete_source_requires_exact_unprotected_tip_and_confirmed_response() {
    use crate::actions::Change;
    use serde_json::json;
    let (host, api) = wire();
    let mut mr = api.list(&ListQuery::default(), 1).unwrap().rows.remove(0);
    let mut pair = Pair::latest(&api.patches(&mr).unwrap()).unwrap();
    pair.right.commit_id = "a".repeat(40);
    mr.status = Some("MERGED".into());
    mr.source_branch = "feature/test".into();
    for (protected, default, head, ok) in [
        (true, false, "a", false),
        (false, true, "a", false),
        (false, false, "b", false),
        (false, false, "a", true),
    ] {
        with_current_user(&host, move |req| {
            assert!(req.url.ends_with("/repositories/7/branches/feature%2Ftest"));
            let result = if req.method == "GET" {
                json!({"name":"feature/test","protected":protected,"defaultBranch":default,"commit":{"id":head.repeat(40)}})
            } else {
                assert_eq!(req.method, "DELETE");
                assert!(req.body.is_none());
                json!({"branchName":"feature/test"})
            };
            Ok(HttpResponse {
                status: 200,
                headers: vec![],
                body: result.to_string().into_bytes(),
            })
        });
        assert_eq!(api.check_source_for_deletion(&mr, &pair).is_ok(), ok);
    }
    api.change_request(&mr, &Change::DeleteSource).unwrap();
    mr.source_project_id += 1;
    assert!(api.check_source_for_deletion(&mr, &pair).is_err());
}

#[test]
fn clearing_subscribers_checks_the_actual_list_without_repeating_the_post() {
    use crate::actions::Change;
    use serde_json::json;
    for (status, remaining, expected) in [
        (200, json!([]), None),
        (
            200,
            json!([{"userId":"me","name":"Alex"}]),
            Some("HTTP 200"),
        ),
        (
            500,
            json!([{"userId":"me","name":"Alex"}]),
            Some("HTTP 500"),
        ),
        (500, json!([]), Some("HTTP 500")),
        (200, json!(null), Some("HTTP 200")),
    ] {
        let (host, api) = wire();
        let mr = api.list(&ListQuery::default(), 1).unwrap().rows.remove(0);
        let before = host.requests().len();
        with_current_user(&host, move |req| {
            let (status, body) = if req.method == "POST" {
                assert!(req.url.ends_with("/42/person/SUBSCRIBER"));
                let body: serde_json::Value =
                    serde_json::from_slice(req.body.as_ref().unwrap()).unwrap();
                assert_eq!(body, json!({"userIds":[]}));
                let response = if status == 500 {
                    json!({"errorCode":"SYSTEM_UNKNOWN_ERROR"})
                } else {
                    json!({"result":true})
                };
                (status, response)
            } else {
                assert!(req.url.ends_with("/changeRequests/42"));
                let mut data = sample::response("/changeRequests/42", None).unwrap();
                data["subscribers"] = remaining.clone();
                (200, data)
            };
            Ok(HttpResponse {
                status,
                headers: vec![],
                body: body.to_string().into_bytes(),
            })
        });
        let result = api.change_request(&mr, &Change::Subscribers { ids: vec![] });
        if let Some(code) = expected {
            assert!(result.unwrap_err().contains(code));
        } else {
            result.unwrap();
        }
        let requests = host.requests();
        let methods: Vec<_> = requests[before..]
            .iter()
            .map(|req| req.method.as_str())
            .collect();
        assert_eq!(methods, ["GET", "POST", "GET"]);
    }
}

#[test]
fn subscriber_updates_preserve_unseen_changes_and_allow_self_subscription() {
    use crate::actions::Change;
    use crate::creation::Session;
    use serde_json::json;
    let (host, api) = wire();
    let mut mr = api
        .detail(&api.list(&ListQuery::default(), 1).unwrap().rows[0])
        .unwrap();
    let pair = Pair::latest(&api.patches(&mr).unwrap()).unwrap();
    let choices = Session::new(api.clone());
    let action = Change::Subscribers {
        ids: vec!["lin".into(), api.uid.clone()],
    };
    mr.subscribers = Some(Vec::new());
    with_current_user(&host, |req| {
        let body = if req.method == "GET" {
            let mut data = sample::response("/changeRequests/42", None).unwrap();
            data["subscribers"] = json!([{"userId":"lin","name":"Lin"}]);
            data
        } else {
            assert!(req.url.ends_with("/person/SUBSCRIBER"));
            json!({"result":true})
        };
        Ok(HttpResponse {
            status: 200,
            headers: vec![],
            body: body.to_string().into_bytes(),
        })
    });
    assert!(action.apply(&api, &mr, &pair, &choices).is_err());
    mr.subscribers = Some(serde_json::from_value(json!([{"userId":"lin","name":"Lin"}])).unwrap());
    let unselected = Change::Subscribers {
        ids: vec!["unknown".into()],
    };
    assert!(unselected.apply(&api, &mr, &pair, &choices).is_err());
    action.apply(&api, &mr, &pair, &choices).unwrap();
    assert_eq!(
        host.requests()
            .iter()
            .filter(|r| r.method == "POST")
            .count(),
        1
    );
}

#[test]
fn external_checks_keep_only_one_presentation_and_show_invalid_runs() {
    let (host, api) = wire();
    let mr = api.list(&ListQuery::default(), 1).unwrap().rows.remove(0);
    let pair = Pair::latest(&api.patches(&mr).unwrap()).unwrap();
    host.on_fetch(|_|Ok(HttpResponse{status:200,headers:vec![],body:serde_json::json!({
        "checkRuns":{"groupedCheckRuns":[{"checkRuns":[{"name":"Lint"}]}],
        "tiledCheckRuns":[{"name":"Lint","conclusion":"failure","detailsUrl":"https://example.com/lint"}]},
        "checkList":[{"taskName":"Compile","triggerUser":{"name":"Sam"},"buildUrl":"https://example.com/build","invalid":true}]
    }).to_string().into_bytes()}));
    let report = report::overview(&api, &mr, &pair);
    let tasks = report["tasks"].as_array().unwrap();
    assert_eq!(tasks.len(), 2);
    assert_eq!(tasks[0]["state"], "failure");
    assert_eq!(tasks[1]["link"], "https://example.com/build");
    assert_eq!(tasks[1]["invalid"], true);
    assert!(tasks[1]["details"].as_str().unwrap().contains("Sam"));
}

#[test]
fn detail_action_wire_contracts_and_download_links() {
    use crate::actions::{Archive, Change};
    use serde_json::{Value, json};
    let (host, api) = wire();
    let mut m = api
        .detail(&api.list(&ListQuery::default(), 1).unwrap().rows[0])
        .unwrap();
    let pair = Pair::latest(&api.patches(&m).unwrap()).unwrap();
    m.detail_url = "https://codeup.aliyun.com/sample/org/project/change/42".into();
    for (file, kind) in [(Archive::Patch, "patch"), (Archive::Diff, "diff")] {
        assert_eq!(
            file.url(&m, &pair).unwrap(),
            format!(
                "https://codeup.aliyun.com/sample/org/project/repository/codereview/{kind}.zip?local_id=42&from_patch_id={}&to_patch_id={}",
                pair.left.patch_set_biz_id, pair.right.patch_set_biz_id
            )
        );
    }
    with_current_user(&host, |req| {
        let body = if req.url.ends_with("/merge") {
            json!({"targetProjectId":7,"localId":42,"status":"MERGED"})
        } else if req.url.ends_with("/extRelationRecords") {
            json!({"id":"linked"})
        } else {
            json!({"result":true})
        };
        Ok(HttpResponse {
            status: 200,
            headers: vec![],
            body: serde_json::to_vec(&body).unwrap(),
        })
    });
    for (action, method, path, body) in [
        (
            json!({"kind":"review","opinion":"NOT_PASS","comment":"fix"}),
            "POST",
            "/42/review",
            json!({"reviewOpinion":"NOT_PASS","reviewComment":"fix"}),
        ),
        (
            json!({"kind":"subscribers","ids":["me","alex"]}),
            "POST",
            "/42/person/SUBSCRIBER",
            json!({"userIds":["me","alex"]}),
        ),
        (
            json!({"kind":"merge","strategy":"squash","message":"","removeSourceBranch":true}),
            "POST",
            "/42/merge",
            json!({"mergeType":"squash","removeSourceBranch":true}),
        ),
        (
            json!({"kind":"merge","strategy":"no-fast-forward","message":"merge"}),
            "POST",
            "/42/merge",
            json!({"mergeType":"no-fast-forward","mergeMessage":"merge","removeSourceBranch":false}),
        ),
        (json!({"kind":"close"}), "POST", "/42/close", json!({})),
        (json!({"kind":"reopen"}), "POST", "/42/reopen", json!({})),
        (
            json!({"kind":"title","title":"[WIP]title"}),
            "PUT",
            "/42",
            json!({"title":"[WIP]title"}),
        ),
        (
            json!({"kind":"description","description":""}),
            "PUT",
            "/42",
            json!({"description":""}),
        ),
        (
            json!({"kind":"reviewers","ids":["me","lin"]}),
            "POST",
            "/42/person/REVIEWER",
            json!({"userIds":["me","lin"]}),
        ),
        (
            json!({"kind":"workItem","id":"demo1"}),
            "POST",
            "/workitems/demo1/extRelationRecords",
            json!({"projectId":"7","mergeRequestId":"42","category":"codeupMergeRequest","sourceBranch":m.source_branch,"targetBranch":m.target_branch,"title":m.title,"url":m.detail_url}),
        ),
    ] {
        let change: Change = serde_json::from_value(action).unwrap();
        api.change_request(&m, &change).unwrap();
        let requests = host.requests();
        let req = requests.last().unwrap();
        assert!(req.url.ends_with(path));
        assert_eq!(req.method, method);
        assert_eq!(
            serde_json::from_slice::<Value>(req.body.as_ref().unwrap()).unwrap(),
            body
        );
    }
    for response in [
        json!({"result":false}),
        json!({}),
        json!({"status":"MERGED","targetProjectId":8,"localId":42}),
    ] {
        with_current_user(&host, move |_| {
            Ok(HttpResponse {
                status: 200,
                headers: vec![],
                body: serde_json::to_vec(&response).unwrap(),
            })
        });
        let before = host.requests().len();
        assert!(
            api.change_request(
                &m,
                &Change::Merge {
                    strategy: crate::actions::Strategy::Squash,
                    remove_source_branch: false,
                    message: String::new()
                }
            )
            .is_err()
        );
        let requests = host.requests();
        assert_eq!(requests.len(), before + 2);
        assert!(requests[before].url.ends_with("/platform/user"));
        assert!(requests[before + 1].url.ends_with("/merge"));
    }
}

mod resolve;

#[test]
fn discussion_feed_preserves_dates_and_omits_deleted_replies() {
    let comment: Comment = serde_json::from_value(serde_json::json!({
        "author":{"name":"Lin"},"content":"Question", "comment_time":"2026-12-10T12:00:00Z",
        "child_comments_list":[
            {"author":{"name":"Lee"},"content":"Hidden","is_deleted":true},
            {"author":{"name":"Lee"},"content":"Answer","comment_time":"2026-12-10T13:00:00Z"}
        ]
    }))
    .unwrap();
    let row = super::detail::comment_row(&comment, "me");
    assert_eq!(row["date"], "2026-12-10T12:00:00Z");
    assert_eq!(row["replies"].as_array().unwrap().len(), 1);
    assert_eq!(row["replies"][0]["content"], "Answer");
    assert_eq!(row["replies"][0]["date"], "2026-12-10T13:00:00Z");
}

#[test]
fn sample_inbox_needs_no_network_or_background_task() {
    let host = MockHost::install().with_capabilities(&["storage"]);
    let api = Api::sample().unwrap();
    let list = super::inbox::RequestList::restore(&api, Filter::All).unwrap();
    let review = list.rows.iter().find(|mr| mr.local_id == 42).unwrap();
    let labels = api.attached_labels(review).unwrap();
    assert_eq!(labels.len(), 1);
    assert_eq!(labels[0].name, "Bug");
    assert_eq!(labels[0].color.as_deref(), Some("#006AD4"));
    let other = list.rows.iter().find(|mr| mr.local_id == 41).unwrap();
    assert!(api.attached_labels(other).unwrap().is_empty());
    assert!(host.requests().is_empty());
    assert!(host.tasks().is_empty());
}

#[test]
fn sample_commit_can_be_reviewed_against_its_first_parent() {
    use crate::creation::{Action, CompareList, Session};
    let (_host, api) = wire();
    let mut form = Session::new(api);
    form.handle(Action::Branches {
        page: 1,
        query: String::new(),
    })
    .unwrap();
    let source = "fix/price-format".to_string();
    let target = "main".to_string();
    let data = form
        .handle(Action::Compare {
            source: source.clone(),
            target: target.clone(),
            list: CompareList::Commits,
            offset: 0,
        })
        .unwrap();
    let row = &data["rows"][0];
    assert_eq!(row["canOpen"], true);
    let single = form
        .handle(Action::PreviewCommit {
            source,
            target,
            sha: row["id"].as_str().unwrap().into(),
        })
        .unwrap();
    let draft = form
        .draft_review(serde_json::from_value(single["revision"].clone()).unwrap())
        .unwrap();
    let price = draft
        .files
        .changes
        .iter()
        .position(|file| file.name() == "src/cart/price.ts")
        .unwrap();
    let key = draft.files.keys[price].clone();
    assert!(
        serde_json::to_string(&draft.model())
            .unwrap()
            .contains("price.ts")
    );
    let (_, text) = draft.preview(&key).unwrap();
    assert!(
        text.left
            .as_deref()
            .unwrap()
            .contains("String(cents / 100)")
    );
    assert!(text.right.as_deref().unwrap().contains("amount.toFixed(2)"));
}

#[test]
fn read_deadlines_respect_queue_time_and_leave_the_list_usable() {
    use crate::inbox::RequestList;
    let (host, api) = wire();
    host.set_call_budget(Some(3000), 30_000);
    let mut list = RequestList::fetch(&api, ListQuery::opened(Filter::All)).unwrap();
    assert_eq!(host.requests().last().unwrap().timeout_ms, Some(2750));
    let ticket = list.count_ticket.unwrap();
    let before = host.requests().len();
    host.set_call_budget(Some(0), 60000);
    assert!(list.finish_counts(&api, ticket));
    assert_eq!(host.requests().len(), before);
    assert!(list.count_error.is_some());
    assert_eq!(list.rows.len(), 2);
    assert_eq!(list.counts, [Some(2), None, None, None]);
    host.set_call_budget(None, 2500);
    api.branches(1, "").unwrap();
    assert_eq!(host.requests().last().unwrap().timeout_ms, Some(2250));
    host.set_call_budget(None, 0);
    assert!(api.branches(1, "").is_err());
    assert_eq!(host.requests().len(), before + 1);
}

#[test]
fn remote_target_search_preserves_other_filters_and_exact_branch_names() {
    use crate::inbox::RequestList;
    let (host, api) = wire();
    let mut query = ListQuery::opened(Filter::All);
    query.search = "fix".into();
    let list = RequestList::fetch(&api, query.clone()).unwrap();
    let name = format!("feature/{}", "中文".repeat(50));
    let branch = name.clone();
    host.on_fetch(move |request| {
        let data = if request.url.ends_with("search=feature%2F") {
            assert!(request.url.contains("page=2&"));
            serde_json::json!([{"name":branch}])
        } else {
            assert!(request.url.ends_with("search="));
            serde_json::json!([{"name":"main"}])
        };
        Ok(HttpResponse {
            status: 200,
            headers: vec![],
            body: data.to_string().into_bytes(),
        })
    });
    let mut picker = crate::filters::Picker::start(&list, "target").unwrap();
    assert_eq!(
        picker.initial(&api).unwrap()["selected"],
        serde_json::json!([])
    );
    assert!(picker.apply(&list, std::slice::from_ref(&name)).is_err());
    assert_eq!(
        picker.page(&api, " feature/ ", 2).unwrap()["rows"][0]["name"],
        name
    );
    assert!(picker.apply(&list, &["main".into(), name.clone()]).is_err());
    query.target = Some(name.clone());
    assert_eq!(picker.apply(&list, &[name]).unwrap(), Some(query));
    assert_eq!(list.query.target, None);
}

#[test]
fn browse_branch_pages_and_return_to_the_first_page() {
    use crate::inbox::RequestList;
    let (host, api) = wire();
    let list = RequestList::fetch(&api, ListQuery::opened(Filter::All)).unwrap();
    host.on_fetch(|request| {
        assert!(request.url.ends_with("search="));
        let names = if request.url.contains("?page=1&") {
            (0..crate::api::PAGE)
                .map(|i| serde_json::json!({"name": format!("branch-{i}")}))
                .collect()
        } else {
            assert!(request.url.contains("?page=2&"));
            vec![serde_json::json!({"name":"another"})]
        };
        Ok(HttpResponse {
            status: 200,
            headers: vec![],
            body: serde_json::to_vec(&names).unwrap(),
        })
    });
    let mut picker = crate::filters::Picker::start(&list, "target").unwrap();
    assert_eq!(picker.initial(&api).unwrap()["more"], true);
    let second = picker.page(&api, "", 2).unwrap();
    assert_eq!(second["more"], false);
    assert_eq!(second["rows"][0]["name"], "another");
    assert_eq!(
        picker
            .apply(&list, &["branch-1".into()])
            .unwrap()
            .unwrap()
            .target
            .as_deref(),
        Some("branch-1")
    );
}
