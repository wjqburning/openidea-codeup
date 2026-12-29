use super::*;
use crate::{
    actions,
    api::{CommentAnchor, Publication},
    model::{Change, Patch, Side},
    workspace,
};

pub(super) async fn branch(api: &Api, io: &Read) -> ResultOf<Value> {
    let checkout = workspace::branch(api)?;
    let (path, name, _) = &checkout;
    if api.checkout.is_none() && api.read_repository_path(io).await? != *path {
        return Err(workspace::stale());
    }
    let result = crate::inbox::RequestList::branch_matches(api, io, name, None).await?;
    if workspace::branch(api)? != checkout
        || result
            .rows
            .iter()
            .any(|m| m.target_project_id != api.repo || m.local_id == 0)
    {
        return Err(workspace::stale());
    }
    let items: Vec<_> = result.rows.iter().map(summary).collect();
    Ok(
        json!({"repositoryId":api.repo,"branch":name,"complete":!result.more,"items":items,
        "number":match items.as_slice(){[only] if !result.more=>only["number"].clone(),_=>Value::Null}}),
    )
}

pub(super) fn validate_ids(from: Option<&str>, to: Option<&str>) -> ResultOf<()> {
    match (from, to) {
        (None, None) => Ok(()),
        (Some(a), Some(b)) if a != b && crate::api::valid_id(a) && crate::api::valid_id(b) => {
            Ok(())
        }
        _ => Err("Provide two different patch set IDs from mr_version_list".into()),
    }
}

pub(super) fn comparison(
    patches: &[Patch],
    from: Option<&str>,
    to: Option<&str>,
) -> ResultOf<Pair> {
    match (from, to) {
        (None, None) => Pair::latest(patches),
        (Some(a), Some(b)) => Pair::select(patches, a, b),
        _ => Err("Incomplete patch set pair".into()),
    }
}

pub(super) fn version(p: &Patch) -> Value {
    json!({"patchSetId":p.patch_set_biz_id,"version":p.version_no,"commit":p.commit_id,"createdAt":p.create_time,
        "side":match p.related_merge_item_type{Side::MergeTarget=>"target",Side::MergeSource=>"source"}})
}

pub(super) fn describe(data: &mut Value, pair: &Pair) {
    data["version"] = json!(pair.right.version_no);
    data["commit"] = json!(pair.right.commit_id);
    data["fromPatchSetId"] = json!(pair.left.patch_set_biz_id);
    data["toPatchSetId"] = json!(pair.right.patch_set_biz_id);
    data["fromCommit"] = json!(pair.left.commit_id);
    if pair.left.related_merge_item_type == Side::MergeTarget {
        data["targetCommit"] = json!(pair.left.commit_id);
    }
}

pub(super) fn file(f: &Change) -> Value {
    json!({"path":f.name(),"oldPath":f.old_path,"status":f.status(),
        "binary":f.is_binary,"added":f.add_lines,"deleted":f.del_lines})
}

pub(super) async fn changed_file(
    api: &Api,
    io: &Read,
    mr: &Mr,
    pair: &Pair,
    path: &str,
) -> ResultOf<Change> {
    let mut matches = api
        .read_tree(io, mr, pair)
        .await?
        .into_iter()
        .filter(|c| c.name() == path);
    let change = matches
        .next()
        .ok_or("Choose a file returned by mr_file_list")?;
    if matches.next().is_some() {
        return Err("Ambiguous file path".into());
    }
    change.validate()?;
    Ok(change)
}

fn side(id: Option<&str>, left: Option<&str>, right: Option<&str>) -> Option<ReviewSide> {
    let id = Some(id.filter(|id| !id.is_empty())?);
    match (id == left, id == right) {
        (true, false) => Some(ReviewSide::Left),
        (false, true) => Some(ReviewSide::Right),
        _ => None,
    }
}

pub(super) fn comment(c: &Comment, parent: Option<&str>, pair: Option<&Pair>) -> Value {
    let patch = c.patch.as_ref().map(|p| p.patch_set_biz_id.as_str());
    let location = pair.and_then(|p| {
        let a = c.display_anchor(p)?;
        Some(
            json!({"path":a.path,"line":a.line,"relocated":a.relocated,"patchSetId":a.patch,
            "side":side(a.patch,Some(&p.left.patch_set_biz_id),Some(&p.right.patch_set_biz_id))}),
        )
    });
    json!({"key":c.key(),"id":c.comment_biz_id,"parentId":parent,"author":c.author.name,
        "content":c.content,"createdAt":c.comment_time,"resolved":c.resolved,
        "path":c.path,"line":c.line_number,"outdated":c.out_dated,
        "version":c.patch.as_ref().map(|p|p.version_no),"patchSetId":patch,
        "fromPatchSetId":c.from_patchset_biz_id,"toPatchSetId":c.to_patchset_biz_id,
        "side":side(patch,c.from_patchset_biz_id.as_deref(),c.to_patchset_biz_id.as_deref()),"location":location})
}

pub(super) fn discussion(
    data: &mut Value,
    api: &Api,
    mr: &Mr,
    comments: &[Comment],
    page: usize,
    path: Option<&str>,
    group: bool,
) {
    let pair = if comments.iter().any(|c| c.path.is_some()) {
        match api.patches(mr).and_then(|p| Pair::latest(&p)) {
            Ok(p) => Some(p),
            Err(e) => {
                data["metadataErrors"]["location"] = json!(e);
                None
            }
        }
    } else {
        None
    };
    let roots: Vec<_> = comments
        .iter()
        .filter(|c| {
            path.is_none_or(|path| {
                c.path
                    .as_deref()
                    .is_some_and(|p| p.trim_start_matches('/') == path)
                    || pair
                        .as_ref()
                        .and_then(|p| c.display_anchor(p))
                        .is_some_and(|a| a.path == path)
            })
        })
        .collect();
    if group {
        paginate(data, page, &roots, |root| {
            let mut item = comment(root, None, pair.as_ref());
            let rows = comment_rows(std::slice::from_ref(*root));
            item["replies"] = Value::Array(
                rows.into_iter()
                    .skip(1)
                    .map(|(c, parent)| comment(c, parent, pair.as_ref()))
                    .collect(),
            );
            item
        });
    } else {
        let rows: Vec<_> = roots
            .into_iter()
            .flat_map(|root| comment_rows(std::slice::from_ref(root)))
            .collect();
        paginate(data, page, &rows, |(c, parent)| {
            comment(c, *parent, pair.as_ref())
        });
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Message {
    pub number: u64,
    content: String,
    from_patch_set_id: String,
    to_patch_set_id: String,
    path: Option<String>,
    line: Option<u32>,
    side: Option<ReviewSide>,
}

impl Message {
    pub(super) fn preview(&self) -> String {
        let mut text = format!("{} → {}", self.from_patch_set_id, self.to_patch_set_id);
        if let (Some(path), Some(line), Some(side)) = (&self.path, self.line, self.side) {
            text.push_str(&format!("\n{path:?} · {} · {line}", json!(side)));
        }
        format!("{text}\n{:?}", self.content)
    }

    pub fn validate(&self) -> ResultOf<()> {
        validate_ids(Some(&self.from_patch_set_id), Some(&self.to_patch_set_id))?;
        match (&self.path, self.line, self.side) {
            (None, None, None) => (),
            (Some(path), Some(1..), Some(_)) if valid_path(path) => (),
            _ => return Err("Inline comments require path, side and a one-based line".into()),
        }
        crate::api::comment_text(&self.content)?;
        Ok(())
    }

    pub async fn post(
        &self,
        data: &mut Value,
        api: &Api,
        mr: &Mr,
        io: &Read,
        publication: Publication,
    ) -> ResultOf<()> {
        if api.demo() || !mr.active() {
            return Err("Comments require an open MR".into());
        }
        let pair = Pair::latest(&api.read_patches(io, mr).await?)?;
        if pair.left.patch_set_biz_id != self.from_patch_set_id
            || pair.right.patch_set_biz_id != self.to_patch_set_id
        {
            return Err(actions::stale());
        }
        let change;
        let anchor = match (&self.path, self.side, self.line) {
            (Some(path), Some(side), Some(line)) => {
                change = changed_file(api, io, mr, &pair, path).await?;
                if change.is_binary {
                    return Err("Cannot annotate binary files".into());
                }
                let text = api.diff(mr, pair.range(), &change)?;
                CommentAnchor::inline(&pair, &change, &text, side, line - 1)?
            }
            (None, None, None) => CommentAnchor {
                patch: &pair.right.patch_set_biz_id,
                file: None,
                parent: None,
            },
            _ => return Err(actions::stale()),
        };
        let live = actions::current_request(api, mr)?;
        actions::require_latest(api, &live, &pair)?;
        api.post_comment(&live, anchor, &self.content, publication)?;
        if publication == Publication::Draft {
            data["status"] = json!("saved");
            data["private"] = json!(true);
        }
        Ok(())
    }
}
