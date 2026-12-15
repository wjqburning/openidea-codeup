//! Each navigable thread maps to one file in the active comparison.
//! Global, ambiguous and outdated discussions remain visible without a misleading Diff.
use crate::{
    model::{Comment, Pair},
    tree::Files,
};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet};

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
}
impl Discussion {
    pub fn new(comments: Vec<Comment>, unresolved: bool, files: &Files, pair: &Pair) -> Self {
        let mut paths = HashMap::new();
        for (i, c) in files.changes.iter().enumerate() {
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
            let path = c
                .path
                .as_deref()
                .map(|p| p.strip_prefix('/').unwrap_or(p))
                .filter(|p| !p.is_empty());
            let file = path
                .and_then(|p| paths.get(p).copied().flatten())
                .filter(|_| {
                    c.patch.as_ref().is_none_or(|patch| {
                        let p = &patch.patch_set_biz_id;
                        p == &pair.left.patch_set_biz_id || p == &pair.right.patch_set_biz_id
                    })
                });
            let identity = file.map(|i| files.keys[i].as_str()).unwrap_or_default();
            let key = format!(
                "thread:{:x}",
                Sha256::digest(format!(
                    "{identity}\0{index}\0{:?}\0{}",
                    c.line_number, c.content
                ))
            );
            groups
                .entry(path.map(str::to_owned))
                .or_default()
                .push(Thread { index, key, file });
        }
        Self {
            comments,
            groups,
            collapsed: HashSet::new(),
            unresolved,
            focused: None,
        }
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
