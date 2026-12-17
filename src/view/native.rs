//! Adapter from the editor's revision-bound comparison to OpenIDEA API 1.24.
use super::{NATIVE, Navigation, detail, inbox};
use crate::{Codeup, ResultOf, creation, tr};
use openidea_plugin::{change_review::*, host};
use std::{cell::RefCell, collections::HashMap, rc::Rc};

openidea_plugin::change_review::export!(Codeup with_types_in openidea_plugin::change_review);

thread_local! {
    static WINDOWS: RefCell<HashMap<String, inbox::InboxLink>> = RefCell::default();
}

pub struct Mounted(String);

impl Drop for Mounted {
    fn drop(&mut self) {
        WINDOWS.with(|windows| windows.borrow_mut().remove(&self.0));
    }
}

// The host routes post_view_message to the invoking window. Neither a project
// root nor an MR number uniquely identifies a window with a split workspace.
pub(super) fn bind(token: &str, state: &inbox::InboxState) -> Result<(), openidea_plugin::Error> {
    WINDOWS.with(|windows| {
        let mut windows = windows.borrow_mut();
        let link = windows
            .get_mut(token)
            .ok_or(openidea_plugin::Error::Stale)?;
        if let Some(previous) = link.upgrade() {
            if !Rc::ptr_eq(&previous, state) {
                return Err(openidea_plugin::Error::Stale);
            }
        } else {
            *link = Rc::downgrade(state);
            host::refresh_view(NATIVE);
        }
        Ok(())
    })
}

impl Guest for Codeup {
    type ReviewView = Mounted;
    fn open(view: String, _: &Invocation) -> Result<Option<ReviewView>, Error> {
        if view != NATIVE {
            return Ok(None);
        }
        let mut bytes = [0; 16];
        getrandom::fill(&mut bytes).map_err(|e| Error::Failed(e.to_string()))?;
        let token = format!("{:032x}", u128::from_le_bytes(bytes));
        WINDOWS.with(|windows| {
            windows
                .borrow_mut()
                .insert(token.clone(), Default::default())
        });
        Ok(Some(ReviewView::new(Mounted(token))))
    }
}

impl Mounted {
    fn inbox(&self) -> Option<inbox::InboxState> {
        WINDOWS.with(|w| w.borrow().get(&self.0)?.upgrade())
    }

    fn active(&self) -> Result<super::Target, Error> {
        self.inbox()
            .and_then(|state| state.borrow().as_ref().ok()?.as_ref()?.active.clone())
            .ok_or(Error::Stale)
    }
}

pub(super) enum DiscussionEvent {
    Select(String),
    Button(String),
}

impl super::Target {
    fn discussion(&self, event: DiscussionEvent) -> Result<(), Error> {
        match self {
            Self::Draft(_, _) => Ok(()),
            Self::Detail(key, rev) => detail::discussion_event(key, *rev, event)
                .ok_or(Error::Stale)?
                .map_err(Error::Failed),
        }
    }

    fn model(&self) -> Option<super::Review> {
        match self {
            Self::Draft(key, rev) => creation::with_draft(key, *rev, |draft| draft.model()),
            Self::Detail(key, rev) => detail::with_review(key, *rev, |review, _| {
                let mut model = super::Review::default();
                review.render(&mut model);
                model
            }),
        }
    }

    fn navigate(&self, event: Navigation) -> Result<(), Error> {
        match self {
            Self::Draft(key, rev) => creation::with_draft(key, *rev, |draft| {
                super::file_event(&mut draft.files, event)
            }),
            Self::Detail(key, rev) => {
                detail::with_review(key, *rev, |review, _| review.navigate(event))
            }
        }
        .ok_or(Error::Stale)?
        .map_err(Error::Failed)
    }

    fn diff(&self, row: &str) -> Result<ResultOf<(FileDiff, String)>, Error> {
        let snapshot = |comparison: super::comparison::Comparison<'_>| {
            let (d, path) = comparison.into_diff();
            (
                FileDiff {
                    left: d.left,
                    right: d.right,
                    left_label: d.left_label,
                    right_label: d.right_label,
                    title: d.title,
                },
                path.to_owned(),
            )
        };
        match self {
            Self::Draft(key, rev) => creation::with_draft(key, *rev, |draft| {
                draft
                    .files
                    .keys
                    .iter()
                    .any(|k| k == row)
                    .then(|| draft.comparison(row).map(snapshot))
            }),
            Self::Detail(key, rev) => detail::with_review(key, *rev, |review, api| {
                review
                    .index(row)
                    .map(|_| review.comparison(api, row).map(snapshot))
            }),
        }
        .flatten()
        .ok_or(Error::Stale)
    }
}

fn item(t: super::TreeItem) -> TreeItem {
    TreeItem {
        key: t.key,
        parent: t.parent,
        label: t.label,
        detail: t.detail,
        icon: t.icon,
        expandable: t.expandable,
        expanded: t.expanded,
    }
}

fn row(r: super::Row) -> Row {
    match r {
        super::Row::Group(t) => Row::Group(item(t)),
        super::Row::File(f) => Row::File(File {
            comparison_key: f.item.key.clone(),
            item: item(f.item),
            file_name: f.path,
            status: f.status.as_str().into(),
        }),
    }
}

impl GuestReviewView for Mounted {
    fn render(&self, _: &Invocation) -> Result<Review, Error> {
        if self.inbox().is_none() {
            host::post_view_message(
                inbox::VIEW,
                &serde_json::json!({"event":"reviewMounted","key":self.0}).to_string(),
            )
            .map_err(|e| Error::Failed(e.to_string()))?;
        }
        let model = self
            .active()
            .ok()
            .and_then(|a| a.model())
            .unwrap_or_else(|| super::Review {
                rows: vec![super::group(
                    "empty",
                    tr(
                        "Choose Native review in a Files tab",
                        "请在文件改动中选择「原生评审」",
                    ),
                    None,
                    None,
                )],
                ..Default::default()
            });
        let mut toolbar = vec![Button {
            id: "inbox".into(),
            label: tr("Back to merge requests", "返回列表").into(),
            icon: Some("arrow-left".into()),
            enabled: true,
        }];
        // Line comments require explicit left/right coordinates from the inline viewer.
        toolbar.extend(
            model
                .toolbar
                .into_iter()
                .filter(|b| b.id != "add-line-comment")
                .map(|b| Button {
                    id: b.id,
                    label: b.label,
                    icon: b.icon,
                    enabled: b.enabled,
                }),
        );
        Ok(Review {
            rows: model.rows.into_iter().map(row).collect(),
            toolbar,
            status: model.status,
            grouping: if model.flat { "flat" } else { "directory" }.into(),
        })
    }

    fn handle(&self, event: Event, _: &Invocation) -> Result<(), Error> {
        let navigation = match event {
            Event::Other(_) => return Ok(()),
            Event::Tree(ViewEvent::Select(row)) => {
                return self.active()?.discussion(DiscussionEvent::Select(row));
            }
            Event::Tree(ViewEvent::Button(id)) if id == "inbox" => {
                return host::reveal_view(inbox::VIEW).map_err(|e| Error::Failed(e.to_string()));
            }
            Event::Tree(ViewEvent::Button(id)) => {
                return self.active()?.discussion(DiscussionEvent::Button(id));
            }
            Event::Tree(ViewEvent::Activate(key)) => {
                let target = self.active()?;
                if let super::Target::Detail(tab, rev) = &target
                    && detail::open_review(tab, *rev, &key)
                        .ok_or(Error::Stale)?
                        .map_err(Error::Failed)?
                {
                    return Ok(());
                }
                let (diff, path) = target.diff(&key)?.map_err(Error::Failed)?;
                return open_diff(
                    &Target {
                        row_key: key.clone(),
                        comparison_key: key,
                    },
                    &diff,
                    Some(&path),
                );
            }
            Event::Tree(ViewEvent::Expand(key)) => Navigation::Expand(key),
            Event::Tree(ViewEvent::Collapse(key)) => Navigation::Collapse(key),
            Event::Tree(_) => return Err(Error::Stale),
            Event::ExpandAll => Navigation::ExpandAll,
            Event::CollapseAll => Navigation::CollapseAll,
            Event::SetGrouping(g) => Navigation::SetGrouping(g == "flat"),
            Event::Locate(k) => Navigation::Locate(k),
        };
        self.active()?.navigate(navigation)
    }

    fn read_preview(&self, target: Target, _: &Invocation) -> Result<Preview, Error> {
        if target.row_key != target.comparison_key {
            return Err(Error::Stale);
        }
        let body = match self.active()?.diff(&target.row_key)? {
            Ok((diff, _)) => PreviewBody::Diff(diff),
            Err(message) => PreviewBody::Message(message),
        };
        Ok(Preview { target, body })
    }
}
