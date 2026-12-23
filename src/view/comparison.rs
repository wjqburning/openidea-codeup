//! Drafts and existing requests share the same preview and native Diff payload.
use super::{Mode, ReviewState};
use crate::{
    ResultOf,
    api::Api,
    creation,
    model::{Change, TextPair},
    tr,
};
use openidea_plugin::{FileDiff, host};
use serde_json::{Value, json};

pub(crate) struct Comparison<'a> {
    pub(super) change: &'a Change,
    pub(super) text: &'a TextPair,
    left_label: String,
    right_label: String,
    request: Option<u64>,
}

impl<'a> Comparison<'a> {
    pub(crate) fn preview(&self) -> Value {
        let hunks = crate::diff::hunks(
            self.text.left.as_deref().unwrap_or_default(),
            self.text.right.as_deref().unwrap_or_default(),
        );
        json!({
            "path": self.change.name(), "hunks": hunks,
            "left": self.text.left, "right": self.text.right,
            "leftLabel": self.left_label, "rightLabel": self.right_label,
        })
    }

    pub(super) fn into_diff(self) -> (FileDiff, &'a str) {
        let path = self.change.name();
        let name = path.rsplit('/').next().unwrap_or(path);
        let title = match self.request {
            Some(id) => format!("!{id} · {name}"),
            None => name.to_owned(),
        };
        let diff = FileDiff {
            left: self.text.left.clone(),
            right: self.text.right.clone(),
            left_label: Some(self.left_label),
            right_label: Some(self.right_label),
            title: Some(title),
        };
        (diff, path)
    }

    pub(crate) fn open(self) -> ResultOf<Value> {
        let (diff, path) = self.into_diff();
        host::open_file_diff(&diff, Some(path)).map_err(|e| e.to_string())?;
        Ok(Value::Null)
    }
}

impl creation::DraftReview {
    pub(crate) fn comparison(&mut self, key: &str) -> ResultOf<Comparison<'_>> {
        let left_label = format!("{} · {}", tr("Review base", "评审基准"), self.target);
        let right_label = self.source.clone();
        let (change, text) = self.preview(key)?;
        Ok(Comparison {
            change,
            text,
            left_label,
            right_label,
            request: None,
        })
    }
}

impl ReviewState {
    pub(super) fn comparison(&mut self, api: &Api, key: &str) -> ResultOf<Comparison<'_>> {
        let i = self.index(key).ok_or("Outdated comparison")?;
        self.comparison_at(api, i)
    }

    pub(super) fn comparison_at(&mut self, api: &Api, i: usize) -> ResultOf<Comparison<'_>> {
        let (mut left, right) = self.labels();
        let (files, range) = match &mut self.mode {
            Mode::Commit(c, files) => (files, c.range()?),
            _ => (
                self.files.as_mut().ok_or_else(crate::actions::stale)?,
                self.pair.range(),
            ),
        };
        let (file, text) = files.preview(i, |change| api.diff(&self.mr, range, change))?;
        // A target patch identifies the selected comparison, not necessarily
        // the commit that contains the reviewed file.
        if range.review_bases.is_some()
            && !file.new_file
            && let Some(id) = &file.old_object_id
        {
            left = format!("{} · blob {:.8}", tr("Review base", "评审基准"), id);
        }
        Ok(Comparison {
            change: file,
            text,
            left_label: left,
            right_label: right,
            request: Some(self.mr.local_id),
        })
    }
}
