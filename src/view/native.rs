//! Each embedded file tree is bound to one editor revision.
use super::{Navigation, detail};
use crate::{Codeup, ResultOf, creation};
use openidea_plugin::change_review::*;

openidea_plugin::change_review::export!(Codeup with_types_in openidea_plugin::change_review);

pub struct Mounted {
    source: super::Target,
    // The host can auto-preview a file without sending a selection event.
    preview: std::cell::RefCell<Option<String>>,
}

impl Guest for Codeup {
    type ReviewView = Mounted;

    fn open(view: String, _: &Invocation) -> Result<Option<ReviewView>, Error> {
        Ok(super::Target::from_tab(&view).map(|target| {
            ReviewView::new(Mounted {
                source: target,
                preview: Default::default(),
            })
        }))
    }
}

impl super::Target {
    // A refreshed MR must not reopen a Diff with an expired discussion.
    fn comparison_prefix(&self) -> Option<String> {
        match self {
            Self::Draft(..) => Some(String::new()),
            Self::Detail(key, rev) => detail::comparison_prefix(key, *rev),
        }
    }

    fn model(&self) -> Option<(super::Review, String)> {
        let prefix = self.comparison_prefix()?;
        let model = match self {
            Self::Draft(key, rev) => creation::with_draft(key, *rev, |draft| draft.model()),
            Self::Detail(key, rev) => detail::with_review(key, *rev, |review, api| {
                let mut model = super::Review::default();
                review.render(api, &mut model);
                model
            }),
        }?;
        Some((model, prefix))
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

fn row(r: super::Row, prefix: &str) -> Row {
    match r {
        super::Row::Group(t) | super::Row::Request { item: t, .. } => Row::Group(item(t)),
        super::Row::File(f) => Row::File(File {
            comparison_key: format!("{prefix}{}", f.item.key),
            item: item(f.item),
            file_name: f.path,
            status: f.status.as_str().into(),
        }),
    }
}

impl GuestReviewView for Mounted {
    fn render(&self, _: &Invocation) -> Result<Review, Error> {
        let (model, prefix) = self.source.model().ok_or(Error::Stale)?;
        Ok(Review {
            rows: model.rows.into_iter().map(|r| row(r, &prefix)).collect(),
            toolbar: model
                .toolbar
                .into_iter()
                .filter(|button| button.id == super::ADD_LINE)
                .map(|button| Button {
                    id: button.id,
                    label: button.label,
                    icon: button.icon,
                    enabled: button.enabled,
                })
                .collect(),
            status: model.status,
            grouping: if model.flat { "flat" } else { "directory" }.into(),
        })
    }

    fn handle(&self, event: Event, _: &Invocation) -> Result<(), Error> {
        let navigation = match event {
            Event::Other(_) => return Ok(()),
            Event::Tree(ViewEvent::Button(id)) if id == super::ADD_LINE => {
                let super::Target::Detail(tab, rev) = &self.source else {
                    return Err(Error::Stale);
                };
                let preview = self.preview.borrow();
                let row = preview.as_deref().ok_or_else(|| {
                    Error::Failed(
                        crate::tr(
                            "Preview a file before adding a comment.",
                            "请先预览需要评论的文件。",
                        )
                        .into(),
                    )
                })?;
                return detail::comment_preview(tab, *rev, row)
                    .ok_or(Error::Stale)?
                    .map_err(Error::Failed);
            }
            Event::Tree(ViewEvent::Select(key)) => {
                self.preview.take();
                if let super::Target::Detail(tab, rev) = &self.source {
                    detail::with_review(tab, *rev, |review, api| {
                        if matches!(review.mode, super::Mode::Files)
                            && let Some(files) = &mut review.files
                        {
                            // Directory selection must not replace the last draft target.
                            if files.selected.as_ref()!=Some(&key) && files.select_file(&key).is_some() {
                                review.save_selection(api).unwrap_or_else(detail::reading::warn);
                                let event=serde_json::json!({"event":"selectedFile","revision":rev,"key":key});
                                if let Err(e)=openidea_plugin::host::post_tab_message(detail::TAB,tab,&event.to_string()) {
                                    openidea_plugin::host::log(openidea_plugin::LogLevel::Warn,&e.to_string());
                                }
                            }
                        }
                    })
                    .ok_or(Error::Stale)?;
                }
                return Ok(());
            }
            Event::Tree(ViewEvent::Activate(key)) => {
                let target = &self.source;
                if let super::Target::Detail(tab, rev) = target
                    && detail::open_review(tab, *rev, &key)
                        .ok_or(Error::Stale)?
                        .map_err(Error::Failed)?
                {
                    return Ok(());
                }
                let (diff, path) = target.diff(&key)?.map_err(Error::Failed)?;
                return open_diff(
                    &Target {
                        comparison_key: format!(
                            "{}{key}",
                            target.comparison_prefix().ok_or(Error::Stale)?
                        ),
                        row_key: key,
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
            Event::Locate(key) => {
                let prefix = self.source.comparison_prefix().ok_or(Error::Stale)?;
                Navigation::Locate(key.strip_prefix(&prefix).ok_or(Error::Stale)?.to_owned())
            }
        };
        self.preview.take();
        self.source.navigate(navigation)
    }

    fn read_preview(&self, target: Target, _: &Invocation) -> Result<Preview, Error> {
        self.preview.take();
        let source = &self.source;
        let prefix = source.comparison_prefix().ok_or(Error::Stale)?;
        if target.comparison_key.strip_prefix(&prefix) != Some(target.row_key.as_str()) {
            return Err(Error::Stale);
        }
        let body = match source.diff(&target.row_key)? {
            Ok((diff, _)) => {
                self.preview.replace(Some(target.row_key.clone()));
                PreviewBody::Diff(diff)
            }
            Err(message) => PreviewBody::Message(message),
        };
        Ok(Preview { target, body })
    }
}
