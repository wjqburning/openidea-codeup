use super::*;
use openidea_plugin::{OpenEditor, mock::MockHost};

const PRICE: &str = "src/cart/price.ts";
const TEST: &str = "tests/price.test.ts";
const TEXT: &str = "a\n😀b\n";
const OID: &str = "85d955b85e6842240467d22b75aa0e2d35baebfe";

fn fixture() -> (MockHost, Session, ReviewState, Comment, usize) {
    let (host, api) = crate::tests::wire();
    let host = host.with_capabilities(&[
        "net:openapi-rdc.aliyuncs.com",
        "storage",
        "secrets",
        "vcs.read",
        "project.read",
        "editor.read",
        "events",
    ]);
    host.set_declared_commands(&["open-thread"]);
    host.set_project_root(Some("/demo"));
    let mr = api.list(&ListQuery::default(), 1).unwrap().rows.remove(0);
    let mut r = ReviewState::new(&api, &mr).unwrap();
    r.mr.detail_url = format!(
        "https://codeup.aliyun.com/sample/cart/change/{}",
        mr.local_id
    );
    r.load_tree(&api).unwrap();
    let files = r.files.as_mut().unwrap();
    let index = files
        .changes
        .iter()
        .position(|c| c.name() == PRICE)
        .unwrap();
    files.changes[index].new_object_id = Some(OID.into());
    host.add_file(PRICE, TEXT);
    host.open_editor(PRICE, "text", TEXT, &[]);
    host.set_vcs_repositories(vec![openidea_plugin::RepositoryInfo {
        root: "/demo".into(),
        commit: Some(r.pair.right.commit_id.clone()),
        remotes: vec![(
            "origin".into(),
            "git@codeup.aliyun.com:sample/cart.git".into(),
        )],
        ..Default::default()
    }]);
    let c = api
        .comments(&mr, true)
        .unwrap()
        .into_iter()
        .find(|c| c.path.as_deref() == Some(PRICE))
        .unwrap();
    let editor = Editor::new(api, mr, "test-inline".into(), [0; 4], 9);
    enable(true);
    (host, editor, r, c, index)
}

fn tab(path: &str) -> OpenEditor {
    OpenEditor {
        path: path.into(),
        language: "text".into(),
        dirty: false,
        active: false,
    }
}

fn pair() -> (MockHost, Session) {
    let (host, editor, mut r, c, first) = fixture();
    let changes = &mut r.files.as_mut().unwrap().changes;
    let second = changes.iter().position(|c| c.name() == TEST).unwrap();
    changes[second].new_object_id = Some(OID.into());
    host.add_file(TEST, TEXT);
    {
        let mut e = editor.borrow_mut();
        for (name, file) in [(PRICE, first), (TEST, second)] {
            assert!(e.inline.add(name, &c, file, ReviewSide::Right, 1, &r));
        }
        e.review = Some(r);
    }
    (host, editor)
}

#[test]
fn open_files_keep_separate_actions_and_invalidate_independently() {
    let (host, editor) = pair();
    let project = host.invocation().project().unwrap();
    editor
        .borrow_mut()
        .batch(
            &project,
            vec![tab(PRICE), tab(TEST), tab(&format!("/demo/{PRICE}"))],
        )
        .unwrap();
    assert_eq!(host.path_subscriptions()["document-changed"], [PRICE, TEST]);
    assert_eq!(host.actionable_decorations().len(), 2);
    let notices = host.editor_notices();
    assert_eq!(notices.len(), 2);
    for path in [PRICE, TEST] {
        assert_eq!(
            notices[&(set(9), format!("/demo/{path}"))].actions[0].argument,
            Some(
                json!([
                    "9",
                    editor
                        .borrow()
                        .inline
                        .displayed
                        .iter()
                        .find(|d| d.relative == path)
                        .unwrap()
                        .token,
                    path
                ])
                .to_string()
            )
        );
    }
    EDITORS.with_borrow_mut(|tabs| tabs.insert("test-inline".into(), Some(editor.clone())));
    events(
        &[Event::DocumentChanged(openidea_plugin::DocumentChanged {
            project: Some("/demo".into()),
            path: PRICE.into(),
            ..Default::default()
        })],
        &host.invocation(),
    );
    assert_eq!(host.path_subscriptions()["document-changed"], [TEST]);
    assert_eq!(host.actionable_decorations().len(), 1);
    assert_eq!(host.editor_notices().len(), 1);
    assert!(
        host.editor_notices()
            .contains_key(&(set(9), format!("/demo/{TEST}")))
    );
    events(&[Event::VcsChanged("/demo".into())], &host.invocation());
    assert!(host.actionable_decorations().is_empty());
    assert!(host.editor_notices().is_empty());
    EDITORS.with_borrow_mut(|tabs| tabs.remove("test-inline"));
    enable(false);
}

#[test]
fn batch_skips_dirty_outside_and_unrelated_tabs_and_rejects_changed_buffers() {
    let (host, editor) = pair();
    let project = host.invocation().project().unwrap();
    let e = &mut *editor.borrow_mut();
    e.batch(
        &project,
        vec![
            tab(PRICE),
            tab("README.md"),
            tab(&format!("/other/{TEST}")),
            OpenEditor {
                dirty: true,
                ..tab(TEST)
            },
        ],
    )
    .unwrap();
    assert_eq!(host.editor_notices().len(), 1);
    assert_eq!(host.path_subscriptions()["document-changed"], [PRICE]);
    assert!(
        host.editor_notices()
            .contains_key(&(set(9), format!("/demo/{PRICE}")))
    );
    // An edit can land after open_editors reports the tab as clean.
    host.type_in_editor("unsaved");
    e.batch(&project, vec![tab(PRICE), tab(TEST)]).unwrap();
    assert_eq!(host.path_subscriptions()["document-changed"], [TEST]);
    assert_eq!(host.editor_notices().len(), 1);
    e.inline.reset(9);
    enable(false);
}

#[test]
fn oversized_batch_keeps_valid_sibling() {
    let (host, editor) = pair();
    let project = host.invocation().project().unwrap();
    host.add_file(TEST, &"x".repeat(16 << 20));
    assert!(matches!(
        project.read_files(&[TEST, PRICE]),
        Err(Error::Invalid(_))
    ));
    let mut e = editor.borrow_mut();
    e.batch(&project, vec![tab(TEST), tab(PRICE)]).unwrap();
    assert_eq!(host.path_subscriptions()["document-changed"], [PRICE]);
    assert_eq!(host.editor_notices().len(), 1);
    e.inline.reset(9);
    enable(false);
}

#[test]
fn exact_blob_and_utf16_coordinates_guard_editor_actions() {
    assert!(blob_matches(TEXT, Some(OID)));
    assert!(!blob_matches("a\nb\n", Some(OID)));
    assert!(!blob_matches(TEXT, None));
    assert_eq!(line_range(TEXT, 1).unwrap().end.character, 3);
    assert!(line_range(TEXT, 2).is_none());
    let (host, editor, r, mut c, index) = fixture();
    let path = PRICE;
    let mut e = editor.borrow_mut();
    assert!(!e.inline.add("left", &c, index, ReviewSide::Left, 1, &r));
    assert!(e.inline.add("right", &c, index, ReviewSide::Right, 1, &r));
    assert!(e.inline.add("outside", &c, index, ReviewSide::Right, 5, &r));
    assert!(
        e.inline
            .add("other", &c, index + 1, ReviewSide::Right, 0, &r)
    );
    c.state = Some("DRAFT".into());
    assert!(!e.inline.add("draft", &c, index, ReviewSide::Right, 0, &r));
    c.state = Some("OPENED".into());
    c.resolved = Some(true);
    assert!(!e.inline.add("closed", &c, index, ReviewSide::Right, 1, &r));
    e.review = Some(r);
    let project = host.invocation().project().unwrap();
    e.verify(&project, path, index).unwrap();
    e.decorate(&project, path).unwrap();
    let first_token = e.inline.displayed[0].token;
    let items = host.actionable_decorations();
    let mark = &items.values().next().unwrap()[0];
    assert_eq!(mark.range.start.line, 1);
    assert_eq!(mark.actions[0].command, "open-thread");
    let notices = host.editor_notices();
    assert_eq!(notices.len(), 1);
    let notice = notices.values().next().unwrap();
    assert!(notice.text.contains("1 unresolved discussion in this file"));
    assert_eq!(notice.actions[0].command, "open-thread");
    assert_eq!(notice.actions[0].argument, mark.actions[0].argument);
    drop(e);
    EDITORS.with_borrow_mut(|tabs| tabs.insert("test-inline".into(), Some(editor.clone())));
    let changed = |root: &str| {
        events(
            &[Event::DocumentChanged(openidea_plugin::DocumentChanged {
                project: Some(root.into()),
                path: path.into(),
                ..Default::default()
            })],
            &host.invocation(),
        );
    };
    changed("/other");
    assert_eq!(host.editor_notices(), notices);
    changed("/demo");
    assert!(host.editor_notices().is_empty());
    assert!(host.actionable_decorations().is_empty());
    EDITORS.with_borrow_mut(|tabs| tabs.remove("test-inline"));
    let e = &mut *editor.borrow_mut();
    c.resolved = Some(false);
    assert!(e.inline.add(
        "first",
        &c,
        index,
        ReviewSide::Right,
        0,
        e.review.as_ref().unwrap()
    ));
    e.decorate(&project, path).unwrap();
    let notices = host.editor_notices();
    let notice = notices.values().next().unwrap();
    assert!(
        notice
            .text
            .contains("2 unresolved discussions in this file")
    );
    assert_eq!(
        notice.actions[0].argument,
        Some(json!(["9", e.inline.displayed[0].token, "first"]).to_string())
    );
    e.inline.clear(9);
    host.set_locale("zh-CN");
    e.decorate(&project, path).unwrap();
    let notices = host.editor_notices();
    let notice = notices.values().next().unwrap();
    assert!(notice.text.contains("本文件有 2 个待解决讨论"));
    assert_eq!(notice.actions[0].label, "跳转到首条讨论");
    e.inline.clear(9);
    host.set_declared_commands(&[]);
    e.decorate(&project, path).unwrap();
    assert!(host.editor_notices().is_empty());
    assert_eq!(
        host.actionable_decorations().values().next().unwrap().len(),
        2
    );
    host.type_in_editor("local edit");
    assert!(e.verify(&project, path, index).is_err());
    e.inline.reset(9);
    assert!(host.actionable_decorations().is_empty());
    assert!(host.editor_notices().is_empty());
    // Simulate a hidden editor restoring its pre-resolution snapshot.
    host::set_actionable_decorations(path, &lines(9, first_token), std::slice::from_ref(mark))
        .unwrap();
    events(
        &[Event::EditorFocused(Some(
            "/other/src/cart/price.ts".into(),
        ))],
        &host.invocation(),
    );
    assert!(!host.actionable_decorations().is_empty());
    events(
        &[Event::EditorFocused(Some(format!("/demo/{path}")))],
        &host.invocation(),
    );
    assert!(host.actionable_decorations().is_empty());
    enable(false);
}

#[test]
fn split_tab_actions_follow_navigation_but_expire_on_republication() {
    let (host, editor) = pair();
    let ctx = host.invocation();
    host.set_vcs_remotes(&[("origin", "git@codeup.aliyun.com:sample/cart.git")]);
    crate::tests::web_views::inbox_command(&host, json!({"id":1,"action":"load"}));
    let pane = inbox::PaneId::new(&ctx, [1, 2, 3, 4]).unwrap();
    let state = pane.state().unwrap();
    let project = ctx.project().unwrap();
    let mut e = editor.borrow_mut();
    e.api = state
        .borrow()
        .as_ref()
        .unwrap()
        .as_ref()
        .unwrap()
        .api
        .clone();
    e.window = pane.window;
    e.list = Rc::downgrade(&state);
    e.tab_key = tab_key(&pane.session(&e.api), e.api.repo, e.request.local_id);
    EDITORS.with_borrow_mut(|tabs| tabs.insert(e.tab_key.clone(), Some(editor.clone())));
    let rows = e.api.comments(&e.request, true).unwrap();
    e.review.as_mut().unwrap().set_discussion(rows, true);
    // Serve the same blob as the local UTF-16 fixture for the Diff's right side.
    let source = e.review.as_ref().unwrap().pair.right.commit_id.clone();
    host.on_fetch(move |req| {
        let path = req
            .url
            .strip_prefix("https://openapi-rdc.aliyuncs.com/oapi/v1")
            .unwrap();
        let data = if path.contains("/files/") && path.ends_with(&format!("?ref={source}")) {
            json!({"blobId": OID, "encoding": "text", "content": TEXT})
        } else {
            let body = req.body.as_deref().map(|b| std::str::from_utf8(b).unwrap());
            crate::sample::response(path, body).unwrap()
        };
        Ok(openidea_plugin::HttpResponse {
            status: 200,
            headers: vec![],
            body: serde_json::to_vec(&data).unwrap(),
        })
    });
    e.batch(&project, vec![tab(PRICE), tab(TEST)]).unwrap();
    let notices = host.editor_notices();
    let action = notices[&(set(9), format!("/demo/{PRICE}"))].actions[0]
        .argument
        .as_deref()
        .unwrap();
    drop(e);
    for mut req in [
        json!({"action":"stepThread","unresolved":true,"backward":false}),
        json!({"action":"files"}),
    ] {
        let mut e = editor.borrow_mut();
        req["id"] = json!(1);
        req["revision"] = json!(e.revision);
        e.run(serde_json::from_value(req).unwrap(), None).unwrap();
        let revision = e.revision;
        drop(e);
        jump(&ctx, Some(action)).unwrap();
        assert!(
            host.opened_review_diffs()
                .last()
                .unwrap()
                .1
                .starts_with(&diff_prefix(9, revision))
        );
        assert_eq!(host.editor_notices(), notices);
    }
    {
        let mut e = editor.borrow_mut();
        let api = e.api.clone();
        let review = e.review.as_mut().unwrap();
        let commit = api.commits(&review.mr, &review.pair).unwrap().remove(0);
        let sha = commit.id.clone();
        let changes = crate::reads::immediate(api.read_exact_changes(
            &crate::reads::Read::Inline,
            &review.mr,
            commit.range().unwrap(),
        ))
        .unwrap();
        review.install_commit(&api, commit, changes).unwrap();
        let request = json!({"action":"commit","sha":sha,"id":2,"revision":e.revision});
        e.run(serde_json::from_value(request).unwrap(), None)
            .unwrap();
        e.decorate(&project, PRICE).unwrap();
        assert!(host.editor_notices().is_empty());
        let request = json!({"action":"files","id":3,"revision":e.revision});
        e.run(serde_json::from_value(request).unwrap(), None)
            .unwrap();
    }
    assert!(matches!(jump(&ctx, Some(action)), Err(Error::Stale)));
    let current = host.editor_notices();
    let fresh = current[&(set(9), format!("/demo/{PRICE}"))].actions[0]
        .argument
        .as_deref()
        .unwrap();
    jump(&ctx, Some(fresh)).unwrap();
    host.type_in_editor("modified before delivery");
    assert!(jump(&ctx, Some(fresh)).is_err());
    editor.borrow_mut().inline.reset(9);
    EDITORS.with_borrow_mut(|tabs| tabs.remove(&editor.borrow().tab_key));
}

#[test]
fn subscriptions_precede_reads_and_rollback_on_error() {
    let (host, editor) = pair();
    let project = host.invocation().project().unwrap();
    let mut e = editor.borrow_mut();
    let file = e.inline.pending[PRICE].file;
    let source = e.candidate(&project, "/demo", PRICE, file).unwrap();
    let attempt = e.with_watches(vec![source.clone()], |_, _| {
        assert_eq!(host.path_subscriptions()["document-changed"], [PRICE]);
        Err(Error::Stale)
    });
    assert!(matches!(attempt, Err(Error::Stale)));
    assert!(host.path_subscriptions()["document-changed"].is_empty());
    e.with_watches(vec![source], |editor, sources| {
        assert_eq!(host.path_subscriptions()["document-changed"], [PRICE]);
        let text = project.read_files(&[PRICE])?.remove(0).unwrap();
        host.type_in_editor("edit while publishing");
        editor.display(&sources[0], &text)
    })
    .unwrap();
    assert_eq!(host.path_subscriptions()["document-changed"], [PRICE]);
    assert_eq!(host.editor_notices().len(), 1);
    drop(e);
    EDITORS.with_borrow_mut(|tabs| tabs.insert("test-inline".into(), Some(editor)));
    events(
        &[Event::DocumentChanged(openidea_plugin::DocumentChanged {
            project: Some("/demo".into()),
            path: PRICE.into(),
            ..Default::default()
        })],
        &host.invocation(),
    );
    assert!(host.editor_notices().is_empty());
    assert!(host.actionable_decorations().is_empty());
    EDITORS.with_borrow_mut(|tabs| tabs.remove("test-inline"));
}

#[test]
fn rejected_filter_preserves_sibling_in_batch_and_background_focus() {
    let (host, editor) = pair();
    let project = host.invocation().project().unwrap();
    let bad = "tests/a:b.ts";
    let mut e = editor.borrow_mut();
    let other = e.inline.pending[TEST].file;
    e.review.as_mut().unwrap().files.as_mut().unwrap().changes[other].new_path = Some(bad.into());
    host.add_file(bad, TEXT);
    assert!(e.batch(&project, vec![tab(bad), tab(PRICE)]).is_err());
    assert_eq!(host.path_subscriptions()["document-changed"], [PRICE]);
    assert_eq!(host.editor_notices().len(), 1);
    e.inline.clear(9);
    e.background = true;
    drop(e);
    register_background(editor, Some(bad));
    assert!(
        host.editor_notices()
            .contains_key(&(set(9), format!("/demo/{PRICE}")))
    );
    assert_eq!(host.path_subscriptions()["document-changed"], [PRICE]);
    retire([0; 4]);
    assert!(host.actionable_decorations().is_empty());
    assert!(host.editor_notices().is_empty());
    assert!(host.path_subscriptions()["document-changed"].is_empty());
}

#[test]
fn decoration_limit_preserves_only_published_paths() {
    let (host, editor) = pair();
    let project = host.invocation().project().unwrap();
    for i in 0..49 {
        host::set_decorations(TEST, &format!("existing-{i}"), &[]).unwrap();
    }
    let mut e = editor.borrow_mut();
    assert!(e.batch(&project, vec![tab(TEST), tab(PRICE)]).is_err());
    assert!(e.decorate(&project, PRICE).is_err());
    assert_eq!(host.path_subscriptions()["document-changed"], [TEST]);
    assert_eq!(host.editor_notices().len(), 1);
    assert!(
        host.editor_notices()
            .contains_key(&(set(9), format!("/demo/{TEST}")))
    );
    e.inline.reset(9);
    assert!(host.editor_notices().is_empty());
    assert!(host.path_subscriptions()["document-changed"].is_empty());
}

#[test]
fn nested_project_edit_clears_only_the_absolute_file() {
    let (host, editor) = pair();
    host.add_project("/demo/src");
    let project = host.invocation().project().unwrap();
    editor
        .borrow_mut()
        .batch(&project, vec![tab(PRICE), tab(TEST)])
        .unwrap();
    assert!(host.path_subscriptions()["document-changed"].contains(&"cart/price.ts".to_string()));
    EDITORS.with_borrow_mut(|tabs| tabs.insert("test-inline".into(), Some(editor.clone())));
    host.set_project_root(Some("/demo/src"));
    events(
        &[Event::DocumentChanged(openidea_plugin::DocumentChanged {
            project: Some("/demo/src".into()),
            path: "cart/price.ts".into(),
            ..Default::default()
        })],
        &host.invocation(),
    );
    assert_eq!(host.editor_notices().len(), 1);
    assert!(
        host.editor_notices()
            .contains_key(&(set(9), format!("/demo/{TEST}")))
    );
    assert_eq!(host.path_subscriptions()["document-changed"], [TEST]);
    editor.borrow_mut().inline.reset(9);
    EDITORS.with_borrow_mut(|tabs| tabs.remove("test-inline"));
}

#[test]
fn single_file_refresh_and_refocus_keep_one_live_publication() {
    let (host, editor) = pair();
    let project = host.invocation().project().unwrap();
    let mut e = editor.borrow_mut();
    e.inline.pending.retain(|key, _| key == PRICE);
    e.decorate_open();
    let notices = host.editor_notices();
    assert_eq!(notices.len(), 1);
    e.decorate(&project, PRICE).unwrap();
    assert_eq!(host.editor_notices(), notices);
    e.inline.clear(9);
    e.decorate_open();
    assert_eq!(host.editor_notices().len(), 1);
    assert_ne!(host.editor_notices(), notices);
    e.inline.reset(9);
}

#[test]
fn restored_hidden_tab_cannot_clear_a_reused_file_slot() {
    let (host, editor) = pair();
    let project = host.invocation().project().unwrap();
    let mut e = editor.borrow_mut();
    e.batch(&project, vec![tab(PRICE), tab(TEST)]).unwrap();
    let index = e.inline.pending[PRICE].file;
    let id = lines(9, e.inline.displayed[0].token);
    let before = host.actionable_decorations();
    let old = &before[&(id.clone(), format!("/demo/{PRICE}"))];
    e.inline.clear(9);
    let new_path = "src/cart/changed.ts";
    e.review.as_mut().unwrap().files.as_mut().unwrap().changes[index].new_path =
        Some(new_path.into());
    host.add_file(new_path, TEXT);
    e.batch(&project, vec![tab(new_path), tab(TEST)]).unwrap();
    let live = host.actionable_decorations();
    assert_eq!(live.len(), 2);
    host::set_actionable_decorations(PRICE, &id, old).unwrap();
    events(
        &[Event::EditorFocused(Some(format!("/demo/{PRICE}")))],
        &host.invocation(),
    );
    assert_eq!(host.actionable_decorations(), live);
    e.inline.reset(9);
}
