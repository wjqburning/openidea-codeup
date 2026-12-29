//! Private to this account and MR. Keep fingerprints, never the file contents.
use super::*;
use sha2::{Digest, Sha256};

#[derive(Default, Serialize, Deserialize)]
struct Progress {
    read: HashMap<String, String>,
    baseline: Option<(String, String)>,
    selected: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Layout {
    width: u16,
    tree: bool,
    info: bool,
    filter: String,
    activity: String,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(super) enum Update {
    Mark { key: String, read: bool },
    Checkpoint,
    Layout { layout: Layout },
}

fn load<T: serde::de::DeserializeOwned>(key: &str) -> ResultOf<Option<T>> {
    host::storage::get(key)
        .map_err(|e| e.to_string())?
        .map(|raw| serde_json::from_str(&raw).map_err(|e| e.to_string()))
        .transpose()
}

fn save(key: &str, value: &impl Serialize) -> ResultOf<()> {
    let raw = serde_json::to_string(value).map_err(|e| e.to_string())?;
    host::storage::set(key, &raw).map_err(|e| e.to_string())
}

fn path_key(c: &Change) -> String {
    format!("{:x}", Sha256::digest(c.name()))
}

fn fingerprint(c: &Change, pair: &Pair) -> String {
    // If Codeup omits either blob identity, do not carry the mark to a different comparison.
    let complete = (c.new_file
        || c.old_object_id
            .as_deref()
            .is_some_and(crate::api::has_blob_identity))
        && (c.deleted_file
            || c.new_object_id
                .as_deref()
                .is_some_and(crate::api::has_blob_identity));
    if complete {
        c.snapshot_key(&[c.status().as_str()])
    } else {
        c.snapshot_key(&[
            c.status().as_str(),
            &pair.left.commit_id,
            &pair.right.commit_id,
        ])
    }
}

fn progress_key(api: &Api, mr: &Mr) -> String {
    format!("reading.{}", api.request_key(mr))
}

pub(crate) fn review_baseline<'a>(
    api: &Api,
    mr: &Mr,
    patches: &'a [Patch],
) -> ResultOf<Option<&'a Patch>> {
    let progress: Progress = load(&progress_key(api, mr))?.unwrap_or_default();
    Ok(progress.baseline.and_then(|(id, sha)| {
        patches.iter().find(|p| {
            p.related_merge_item_type == Side::MergeSource
                && !sha.is_empty()
                && p.patch_set_biz_id == id
                && p.commit_id == sha
        })
    }))
}

pub(crate) fn save_checkpoint(api: &Api, mr: &Mr, patch: &Patch) -> ResultOf<()> {
    let key = progress_key(api, mr);
    let mut progress = load::<Progress>(&key)?.unwrap_or_default();
    progress.baseline = Some((patch.patch_set_biz_id.clone(), patch.commit_id.clone()));
    save(&key, &progress)
}

impl ReviewState {
    pub(super) fn reading(&self, api: &Api) -> ResultOf<Value> {
        let layout: Option<Layout> = load(&layout_key(api))?;
        let baseline = review_baseline(api, &self.mr, &self.patches)?.map(|p| &p.patch_set_biz_id);
        Ok(json!({"baseline":baseline,"layout":layout}))
    }

    pub(super) fn reading_tree(&mut self, api: &Api, tree: &mut Value) -> ResultOf<()> {
        let Some(progress) = load::<Progress>(&progress_key(api, &self.mr))? else {
            return Ok(());
        };
        let Some(files) = self.files.as_mut() else {
            return Ok(());
        };
        let mut marked = Vec::new();
        for (change, key) in files.changes.iter().zip(&files.keys) {
            let path = path_key(change);
            if progress
                .read
                .get(&path)
                .is_some_and(|hash| *hash == fingerprint(change, &self.pair))
            {
                marked.push(key);
            }
            if progress.selected.as_ref() == Some(&path) && files.selected.is_none() {
                files.selected = Some(key.clone());
            }
        }
        tree["read"] = json!(marked);
        tree["selected"] = json!(files.selected);
        Ok(())
    }

    pub(in crate::view) fn save_selection(&self, api: &Api) -> ResultOf<()> {
        let Some(files) = &self.files else {
            return Ok(());
        };
        let Some(index) = files
            .keys
            .iter()
            .position(|k| Some(k) == files.selected.as_ref())
        else {
            return Ok(());
        };
        let key = progress_key(api, &self.mr);
        let mut progress = load::<Progress>(&key)?.unwrap_or_default();
        let path = path_key(&files.changes[index]);
        if progress.selected.as_ref() != Some(&path) {
            progress.selected = Some(path);
            save(&key, &progress)?;
        }
        Ok(())
    }

    pub(super) fn update_reading(&self, api: &Api, update: Update) -> ResultOf<()> {
        match update {
            Update::Layout { layout } => {
                if !(215..=540).contains(&layout.width)
                    || layout.filter.len() > 32
                    || layout.activity.len() > 32
                {
                    return Err(crate::actions::stale());
                }
                save(&layout_key(api), &layout)
            }
            Update::Checkpoint => save_checkpoint(api, &self.mr, &self.pair.right),
            Update::Mark { key, read } => {
                let storage = progress_key(api, &self.mr);
                let mut progress = load::<Progress>(&storage)?.unwrap_or_default();
                let files = self.files.as_ref().ok_or_else(crate::actions::stale)?;
                let i = files
                    .keys
                    .iter()
                    .position(|k| *k == key)
                    .ok_or_else(crate::actions::stale)?;
                let c = &files.changes[i];
                let path = path_key(c);
                if read {
                    progress.read.insert(path, fingerprint(c, &self.pair));
                } else {
                    progress.read.remove(&path);
                }
                save(&storage, &progress)
            }
        }
    }
}

fn layout_key(api: &Api) -> String {
    format!(
        "layout.{:x}",
        Sha256::digest(json!([api.org, api.uid, api.repo]).to_string())
    )
}

pub(in crate::view) fn warn(error: String) {
    host::notify(
        NotificationLevel::Warning,
        "Codeup",
        &format!(
            "{} · {error}",
            tr("Local reading state unavailable", "无法读写本地阅读进度")
        ),
    );
}

#[test]
fn marks_follow_verified_blobs_and_expire_when_content_changes() {
    let (_host, api) = crate::tests::wire();
    let m = api.list(&ListQuery::default(), 1).unwrap().rows.remove(1);
    let patches = api.patches(&m).unwrap();
    let first = Pair::select(&patches, "s1", "s3").unwrap();
    let mut later = first.clone();
    later.right.commit_id = "f".repeat(40);
    let mut file:Change=serde_json::from_value(json!({"newFile":false,"deletedFile":false,"renamedFile":false,"isBinary":false,"oldPath":"a","newPath":"a","oldId":"a".repeat(40),"newId":"b".repeat(40)})).unwrap();
    let mark = fingerprint(&file, &first);
    assert_eq!(mark, fingerprint(&file, &later));
    file.new_object_id = Some("c".repeat(40));
    assert_ne!(mark, fingerprint(&file, &later));
    file.new_object_id = Some("0".repeat(40));
    assert_ne!(fingerprint(&file, &first), fingerprint(&file, &later));
    file.new_object_id = None;
    assert_ne!(fingerprint(&file, &first), fingerprint(&file, &later));
}
