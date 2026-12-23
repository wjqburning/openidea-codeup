//! Each navigable thread maps to one file in the active comparison.
//! Global, ambiguous and outdated discussions remain visible without a misleading Diff.
use crate::{
    model::{Comment, Pair},
    tree::Files,
};
use std::collections::{BTreeMap, HashMap, HashSet};

// Navigation may move across patches. Replies must still use the original anchor.
pub(crate) struct Anchor<'a> {
    pub path: &'a str,
    pub patch: Option<&'a str>,
    pub line: Option<i64>,
    pub relocated: bool,
}

impl Comment {
    pub(crate) fn display_anchor(&self, pair: &Pair) -> Option<Anchor<'_>> {
        let left = pair.left.patch_set_biz_id.as_str();
        let right = pair.right.patch_set_biz_id.as_str();
        let matches_side = |id: &str| !id.is_empty() && (id == left || id == right);
        let patch = self.patch.as_ref().map(|p| p.patch_set_biz_id.as_str());
        let original = self.path.as_deref()?.trim_start_matches('/');
        if original.is_empty() {
            return None;
        }
        if patch.is_none_or(matches_side)
            && self
                .from_patchset_biz_id
                .as_deref()
                .is_none_or(|id| id == left)
            && self
                .to_patchset_biz_id
                .as_deref()
                .is_none_or(|id| id == right)
            && (self.out_dated != Some(true) || patch.is_some())
        {
            return Some(Anchor {
                path: original,
                patch,
                line: self.line_number,
                relocated: false,
            });
        }
        let location = self.location.as_ref()?;
        let path = location
            .located_file_path
            .as_deref()?
            .trim_start_matches('/');
        let id = location.located_patch_set_biz_id.as_deref()?;
        let line = location.located_line_number?;
        if location.can_located != Some(true)
            || path.is_empty()
            || !matches_side(id)
            || u32::try_from(line).ok()? == 0
        {
            return None;
        }
        Some(Anchor {
            path,
            patch: Some(id),
            line: Some(line),
            relocated: true,
        })
    }
}

pub struct Discussion {
    pub comments: Vec<Comment>,
    pub groups: BTreeMap<Option<String>, Vec<Thread>>,
    pub collapsed: HashSet<String>,
    pub unresolved: bool,
    pub focused: Option<String>,
}
pub struct Thread {
    pub index: usize,
    pub key: String,
    pub file: Option<usize>,
    pub line: Option<i64>,
    pub relocated: bool,
}
impl Discussion {
    pub fn new(
        comments: Vec<Comment>,
        unresolved: bool,
        files: Option<&Files>,
        pair: &Pair,
    ) -> Self {
        let mut paths = HashMap::new();
        for (i, c) in files.into_iter().flat_map(|f| &f.changes).enumerate() {
            for path in [c.old_path.as_deref(), c.new_path.as_deref()]
                .into_iter()
                .flatten()
                .filter(|p| !p.is_empty())
            {
                let entry = paths.entry(path).or_insert(Some(i));
                if *entry != Some(i) {
                    *entry = None;
                }
            }
        }
        let mut groups = BTreeMap::<_, Vec<_>>::new();
        for (index, c) in comments.iter().enumerate() {
            let anchor = c.display_anchor(pair);
            let path = anchor.as_ref().map(|a| a.path).or_else(|| {
                c.path
                    .as_deref()
                    .map(|p| p.trim_start_matches('/'))
                    .filter(|p| !p.is_empty())
            });
            let file = anchor
                .as_ref()
                .and_then(|a| paths.get(a.path).copied().flatten());
            let relocated = anchor.as_ref().is_some_and(|a| a.relocated);
            let line = anchor.and_then(|a| a.line).or(c.line_number);
            // A reply draft must follow the actual comment across list reordering.
            let key = c.key().map_or_else(
                || format!("thread:local:{index}"),
                |key| format!("thread:{key}"),
            );
            groups
                .entry(path.map(str::to_owned))
                .or_default()
                .push(Thread {
                    index,
                    key,
                    file,
                    line,
                    relocated,
                });
        }
        Self {
            comments,
            groups,
            collapsed: HashSet::new(),
            unresolved,
            focused: None,
        }
    }
    // Row keys guard writes against stale content. Follow the server identity
    // across revisions, then use the new key for subsequent actions.
    pub fn restore_selection(&mut self, previous: &Self, selected: Option<&str>) -> Option<String> {
        let selected = selected?;
        let rows: Vec<_> = previous.groups.values().flatten().collect();
        let index = rows.iter().position(|row| row.key == selected)?;
        let current: HashMap<_, _> = self
            .groups
            .values()
            .flatten()
            .filter_map(|row| {
                let id = self.comments[row.index]
                    .comment_biz_id
                    .as_deref()
                    .filter(|id| !id.is_empty())?;
                Some((id, &row.key))
            })
            .collect();
        // Resolving a filtered thread removes it. Continue forward in the old
        // reading order, or move back if no following thread remains.
        let key = rows[index..]
            .iter()
            .chain(rows[..index].iter().rev())
            .find_map(|row| {
                let id = previous.comments[row.index].comment_biz_id.as_deref()?;
                current.get(id).copied().cloned()
            })?;
        if previous.focused.is_some() {
            self.focused = Some(key.clone());
        }
        Some(key)
    }

    // The embedded review selects the first file on mount. Show just the
    // requested thread when stepping, including discussions without a Diff.
    pub fn step(&mut self, selected: Option<&str>, backward: bool) -> Option<String> {
        let threads: Vec<_> = self.groups.values().flatten().collect();
        if threads.is_empty() {
            return None;
        }
        let count = threads.len();
        let index = match threads
            .iter()
            .position(|thread| Some(thread.key.as_str()) == selected)
        {
            Some(i) if backward => (i + count - 1) % count,
            Some(i) => (i + 1) % count,
            None if backward => count - 1,
            None => 0,
        };
        self.collapsed.clear();
        self.focused = Some(threads[index].key.clone());
        self.focused.clone()
    }
    // A global or outdated thread still belongs to a group even without a file.
    pub fn thread(&self, key: &str) -> Option<(usize, &Thread)> {
        self.groups
            .values()
            .enumerate()
            .find_map(|(group, threads)| threads.iter().find(|t| t.key == key).map(|t| (group, t)))
    }
}
