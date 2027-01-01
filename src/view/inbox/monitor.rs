//! Window-local badges. Codeup's reviewer total includes reviews already done.
use super::*;
use openidea_plugin::{
    Event, LogLevel, NotificationAction, NotificationLevel, StatusItem, StatusMenuEntry,
};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Serialize, Deserialize)]
pub(super) struct Snapshot {
    session: String,
    counts: BTreeMap<String, activity::Stamp>,
    complete: bool,
}

fn report(result: Result<(), Error>) {
    if let Err(e) = result {
        host::log(LogLevel::Warn, &e.to_string())
    }
}

pub(super) fn status(label: Option<&str>, associated: Option<&Mr>) {
    if cfg!(feature = "preview") {
        return;
    }
    report(host::set_view_badge(VIEW, label));
    let mut item = StatusItem {
        text: label.map_or_else(|| "Codeup".into(), |n| format!("Codeup · {n}")),
        tooltip: Some(scope_label(Filter::Pending).into()),
        command: None,
    };
    let mut menu = vec![];
    if let Some(mr) = associated {
        let number = mr.local_id;
        let state = crate::report::state_label(mr);
        let mut text = format!("!{number} · {state}");
        if let Some(count) = mr.un_resolved_comment_count.filter(|n| *n > 0) {
            text.push_str(&format!(" · {} {count}", tr("Unresolved", "待解决")));
        }
        item.text = format!("{} · {text}", item.text);
        item.tooltip = Some(format!(
            "{} → {} · {}",
            mr.source_branch, mr.target_branch, mr.title
        ));
        menu.extend([
            StatusMenuEntry::action(
                format!("!{number} · {}", tr("Overview", "概览")),
                "current-branch",
            ),
            StatusMenuEntry::action(tr("Changed files", "文件改动"), "current-files"),
            StatusMenuEntry::action(
                tr("Unresolved discussions", "待解决讨论"),
                "current-unresolved",
            ),
            StatusMenuEntry::Separator,
        ]);
    }
    menu.extend([
        StatusMenuEntry::action(scope_label(Filter::Pending), "pending"),
        StatusMenuEntry::action(scope_label(Filter::Mine), "mine"),
        StatusMenuEntry::action(scope_label(Filter::All), "all"),
        StatusMenuEntry::Separator,
        StatusMenuEntry::action(tr("New merge request", "新建合并请求"), "new-mr"),
        StatusMenuEntry::action(tr("Plugin permissions", "插件权限"), "permissions"),
    ]);
    report(host::set_window_status_item_menu("reviews", &item, &menu));
}

impl Snapshot {
    fn label(&self) -> String {
        match (self.counts.len(), self.complete) {
            (n, _) if n > 99 => "99+".into(),
            (n, true) => n.to_string(),
            (0, false) => "…".into(),
            (n, false) => format!("{n}+"),
        }
    }
    fn changes(&self, previous: &Self) -> (usize, usize, usize) {
        if previous.session != self.session {
            return (0, 0, 0);
        }
        let mut added = 0;
        let mut comments = 0;
        let mut updated = 0;
        for (number, now) in &self.counts {
            match previous.counts.get(number) {
                None if previous.complete => added += 1,
                Some(old) if now.comments.zip(old.comments).is_some_and(|(n, o)| n > o) => {
                    comments += 1
                }
                Some(old) if now.differs(old) => updated += 1,
                _ => {}
            }
        }
        (added, comments, updated)
    }
    fn publish(&self, previous: Option<&Self>, api: &Api) {
        let Some(old) = previous else { return };
        if !automatic() || host::setting_bool("reviewNotifications") != Some(true) {
            return;
        }
        let (added, comments, updated) = self.changes(old);
        if added + comments + updated == 0 {
            return;
        }
        let body = if host::locale().starts_with("zh") {
            format!(
                "新增待评审 {added} 项，{comments} 个待评审请求有新评论，另有 {updated} 项更新。"
            )
        } else {
            format!(
                "New review requests: {added}. Requests with new comments: {comments}. Other updates: {updated}."
            )
        };
        let name = api.checkout.as_ref().map_or_else(
            || {
                api.remote
                    .split_once('/')
                    .map_or(&api.remote[..], |(_, path)| path)
                    .to_owned()
            },
            |entry| entry.caption(),
        );
        let target = json!([api.remote, api.checkout_id()]).to_string();
        report(host::notify_with_actions(
            NotificationLevel::Info,
            &format!("Codeup · {name}"),
            &body,
            &[NotificationAction::new(scope_label(Filter::Pending), "pending").argument(target)],
        ));
    }
}
pub(super) fn automatic() -> bool {
    !cfg!(feature = "preview") && host::setting_bool("autoRefresh") == Some(true)
}

const TIMER: &str = "reviews:";

fn timer(window: [u32; 4]) -> String {
    format!("{TIMER}{}", json!(window))
}

pub(super) fn cancel(window: [u32; 4]) {
    host::cancel_schedule(&timer(window));
}

// Native timers retain the invoking window even when the idle Wasm is
// reclaimed. The mounted inbox still decides when it is safe to refresh.
pub(super) fn arm(window: [u32; 4]) -> Result<(), Error> {
    if automatic() {
        host::schedule(&timer(window), 300_000)
    } else {
        cancel(window);
        Ok(())
    }
}

pub(super) fn check(key: PaneId, id: u32, previous: Option<Snapshot>) {
    let owner = Owner::Inbox(key.clone());
    if key.state().is_none() {
        owner.reply(id, Ok(json!({"cold":true})));
        return;
    }
    owner.start(Lane::Monitor, id, |io| async move {
        let epoch = Api::review_epoch();
        let query = ListQuery::opened(Filter::Pending);
        let (api, mut next, mut page) = navigation::edit(&key, |i| {
            let mut next = Snapshot {
                session: i.session.clone(),
                counts: BTreeMap::new(),
                complete: false,
            };
            let mut page = 1;
            if i.list.query == query {
                next.counts.extend(
                    i.list
                        .rows
                        .iter()
                        .map(|m| (m.local_id.to_string(), activity::Stamp::new(m))),
                );
                next.complete = !i.list.more;
                page = i.list.next_page();
            }
            Ok((i.api.clone(), next, page))
        })?;
        // Bound the cost on large repositories. Never present a lower bound as exact.
        while !next.complete && page <= 5 {
            let result = api.read_list(&io, &query, page).await?;
            if epoch != Api::review_epoch() {
                return Ok(Value::Null);
            }
            next.counts.extend(
                result
                    .rows
                    .iter()
                    .map(|m| (m.local_id.to_string(), activity::Stamp::new(m))),
            );
            next.complete = !result.more;
            page += 1;
        }
        navigation::edit(&key, |i| {
            if !i.active || next.session != i.session {
                return Ok(Value::Null);
            }
            i.pending_label = Some(next.label());
            status(
                i.pending_label.as_deref(),
                i.association.as_ref().and_then(|m| m.mr.as_ref()),
            );
            next.publish(previous.as_ref(), &api);
            Ok(json!({"snapshot":next}))
        })
    })
}

pub(crate) fn events(events: &[Event], ctx: &Invocation) {
    let mut refresh = false;
    let mut focused = false;
    for event in events {
        match event {
            Event::Timer(id) if id.starts_with(TIMER) => {
                if let Ok(window) = serde_json::from_str::<[u32; 4]>(&id[TIMER.len()..])
                    && automatic()
                {
                    notify(json!({"event":"reviewDue", "window":window}));
                }
            }
            Event::ProjectClosed(root) => {
                let project = format!("{:x}", Sha256::digest(root));
                // A second window can still own the same checkout.
                if host::projects().is_ok_and(|projects| {
                    projects.iter().all(|p| p.root().is_ok_and(|r| r != *root))
                }) {
                    PANES.with_borrow_mut(|panes| {
                        panes.retain(|key, _| {
                            if key.project != project {
                                return true;
                            }
                            detail::inline::retire(key.window);
                            cancel(key.window);
                            Owner::Inbox(key.clone()).cancel(&[]);
                            false
                        })
                    });
                }
            }
            Event::EditorFocused(path) => {
                let mapped = PANES.with_borrow(|panes| {
                    panes.is_empty() || panes.values().any(|p| p.workspace.entries.len() > 1)
                });
                if mapped {
                    let checkout = path
                        .as_ref()
                        .and_then(|path| ctx.project()?.vcs_repository_at(path).ok().flatten())
                        .and_then(crate::workspace::Checkout::from)
                        .map(|entry| entry.id);
                    notify(json!({"event":"editorRepository","checkout":checkout}));
                }
            }
            Event::VcsChanged(root) => {
                refresh |= ctx
                    .project()
                    .and_then(|p| p.vcs_roots().ok())
                    .is_some_and(|roots| roots.contains(root));
            }
            Event::Other { kind, .. } if kind == "settings-changed" => refresh = true,
            Event::Other { kind, .. } if kind == "window-focused" => focused = true,
            _ => {}
        }
    }
    if (refresh || focused) && ctx.project().is_some() {
        if refresh {
            notify(json!({"event":"contextChanged"}));
        } else {
            notify(json!({"event":"windowFocused"}));
        }
        // Context refresh replaces the sidebar event, but a visible MR may
        // be the only mounted view when the window regains focus.
        if focused {
            detail::window_focused(ctx);
        }
    }
}

#[test]
fn partial_snapshots_report_only_proven_changes() {
    let mut previous = Snapshot {
        session: "a".into(),
        counts: BTreeMap::new(),
        complete: false,
    };
    assert_eq!(previous.label(), "…");
    let stamp = |comments| {
        let mr: Mr = serde_json::from_value(
            crate::sample::response("/repositories/7/changeRequests/41", None).unwrap(),
        )
        .unwrap();
        let mut stamp = activity::Stamp::new(&mr);
        stamp.comments = comments;
        stamp
    };
    previous.counts.insert("1".into(), stamp(Some(2)));
    assert_eq!(previous.label(), "1+");
    let mut current = Snapshot {
        session: "a".into(),
        counts: BTreeMap::from([("1".into(), stamp(Some(3))), ("2".into(), stamp(None))]),
        complete: true,
    };
    assert_eq!(current.changes(&previous), (0, 1, 0));
    previous.complete = true;
    assert_eq!(current.changes(&previous), (1, 1, 0));
    current.session = "b".into();
    assert_eq!(current.changes(&previous), (0, 0, 0));
}
