//! Stable comparison identities are independent of grouping and sort order.
use crate::ResultOf;
use crate::model::{Change, Mr, Range};
use std::collections::{BTreeMap, HashSet};

pub struct Entry {
    pub key: String,
    pub parent: Option<String>,
    pub label: String,
    pub index: Option<usize>,
}

pub struct Files {
    pub changes: Vec<Change>,
    pub keys: Vec<String>,
    pub collapsed: HashSet<String>,
    pub flat: bool,
}
#[derive(Default)]
struct Directory<'a> {
    folders: BTreeMap<&'a str, Directory<'a>>,
    files: Vec<(&'a str, usize)>,
}
impl Directory<'_> {
    fn append(&self, path: &str, parent: Option<&str>, rows: &mut Vec<Entry>, keys: &[String]) {
        for (name, folder) in &self.folders {
            let mut label = name.to_string();
            let mut folder = folder;
            while folder.files.is_empty() && folder.folders.len() == 1 {
                let (sub, next) = folder.folders.first_key_value().unwrap();
                label.push('/');
                label.push_str(sub);
                folder = next;
            }
            let full = format!("{path}{label}");
            let key = format!("d:{full}");
            rows.push(Entry {
                key: key.clone(),
                label,
                parent: parent.map(str::to_owned),
                index: None,
            });
            folder.append(&format!("{full}/"), Some(&key), rows, keys);
        }
        for (name, i) in &self.files {
            rows.push(Entry {
                key: keys[*i].clone(),
                label: name.to_string(),
                parent: parent.map(str::to_owned),
                index: Some(*i),
            })
        }
    }
}
impl Files {
    pub fn new(org: &str, mr: &Mr, p: Range<'_>, changes: Vec<Change>) -> ResultOf<Self> {
        Self::build(changes, |c| c.key(org, mr, p))
    }
    pub fn build(mut changes: Vec<Change>, key: impl Fn(&Change) -> String) -> ResultOf<Self> {
        changes.sort_by(|a, b| a.name().cmp(b.name()));
        let keys: Vec<_> = changes.iter().map(key).collect();
        if keys.iter().collect::<HashSet<_>>().len() != keys.len() {
            return Err("Duplicate Codeup file comparison".into());
        }
        Ok(Self {
            changes,
            keys,
            collapsed: HashSet::new(),
            flat: false,
        })
    }
    pub fn rows(&self) -> Vec<Entry> {
        let mut root = Directory::default();
        for (i, c) in self.changes.iter().enumerate() {
            let mut dir = &mut root;
            let mut name = c.name();
            if !self.flat {
                while let Some((sub, rest)) = name.split_once('/') {
                    dir = dir.folders.entry(sub).or_default();
                    name = rest;
                }
            }
            dir.files.push((name, i));
        }
        let mut rows = vec![];
        root.append("", None, &mut rows, &self.keys);
        rows
    }
    pub fn locate(&mut self, key: &str) -> ResultOf<()> {
        let i = self
            .keys
            .iter()
            .position(|k| k == key)
            .ok_or("Comparison no longer available")?;
        let name = self.changes[i].name();
        for (j, _) in name.match_indices('/') {
            self.collapsed.remove(&format!("d:{}", &name[..j]));
        }
        Ok(())
    }
    pub fn collapse_all(&mut self) {
        self.collapsed = self
            .rows()
            .into_iter()
            .filter(|e| e.index.is_none())
            .map(|r| r.key)
            .collect();
    }
}
