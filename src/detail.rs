//! Public display data for a single request. API credentials and diff bodies stay in Rust.
use crate::{
    api::{Api, ChangedLines},
    creation,
    model::{Comment, Commit, Mr, Pair, Patch, Side},
    report,
    tree::Files,
};
use serde_json::{Value, json};

pub fn overview(api: &Api, mr: &Mr, patches: &[Patch], pair: &Pair, files: &Files) -> Value {
    let latest = Pair::latest(patches).is_ok_and(|last| crate::actions::same_pair(pair, &last));
    let mut totals = ChangedLines::default();
    for change in &files.changes {
        totals.include(change);
    }
    let entries = files.rows().into_iter().map(|e| {
        let mut row = json!({"key": e.key, "parent": e.parent, "label": e.label});
        if let Some(i) = e.index {
            let c = &files.changes[i];
            row["file"] = json!({"path": c.name(), "added": c.add_lines, "deleted": c.del_lines,
                "status": if c.new_file {"added"} else if c.deleted_file {"deleted"} else if c.renamed_file {"renamed"} else {"modified"}});
        }
        row
    }).collect::<Vec<_>>();
    let versions = patches.iter().map(|p| json!({
        "id": p.patch_set_biz_id, "label": p.label(), "source": p.related_merge_item_type == Side::MergeSource,
        "version": p.version_no, "sha": p.commit_id, "date":p.create_time
    })).collect::<Vec<_>>();
    let reviewers = mr
        .reviewers
        .iter()
        .flatten()
        .map(|p| json!({"userId":p.user_id,"name":p.name,"status":p.review_opinion_status,"reviewedAt":p.review_time,"reviewed":p.has_reviewed}))
        .collect::<Vec<_>>();
    let labels = mr
        .labels
        .iter()
        .flatten()
        .map(|l| &l.id)
        .collect::<Vec<_>>();
    let text = mr.description.as_deref().unwrap_or("");
    let description = match crate::markdown::render(text) {
        Ok(html) => json!({"html":html}),
        Err(_) => json!({"text":text}),
    };
    json!({
        "title":mr.title, "number":mr.local_id.to_string(), "author":mr.author.name,"createdAt":mr.create_time,
        "state":mr.state(),"stateLabel":report::state_label(mr), "source":mr.source_branch,"target":mr.target_branch,
        "ahead":mr.ahead, "behind":mr.behind, "conflicts":mr.conflict_check_status, "requirements":mr.all_requirements_pass,
        "comments":mr.total_comment_count, "unresolved":mr.un_resolved_comment_count,
        "reviewers":reviewers, "labels":labels,
        "description": description,
        "base":pair.range().review_bases.is_some(), "sameRepo":mr.source_project_id == mr.target_project_id, "active":mr.active(), "wip":mr.wip(), "latest":latest,
        "canApprove":!api.demo() && latest && mr.can_approve(&api.uid),
        "canReject":!api.demo() && latest && mr.can_review(&api.uid,"NOT_PASS"),
        "canMerge":!api.demo() && latest && mr.can_merge(),
        "fastForward":mr.support_merge_fast_forward_only==Some(true),
        "aiLimit":latest.then(||creation::ai_review_limit(files.changes.len(), &totals, mr.ahead.unwrap_or(0))),
        "versions":versions,"left":pair.left.patch_set_biz_id,"right":pair.right.patch_set_biz_id,
        "files":entries,"count":files.changes.len(),
        "totals":(!totals.incomplete).then(||json!({"added":totals.added,"deleted":totals.deleted}))
    })
}

pub fn commit_row(c: &Commit) -> Value {
    json!({
        "id": c.id, "title": c.title, "authorName": c.author_name,
        "committedDate": c.committed_date, "canOpen": true,
        "hasMessage": !crate::api::commit_body(Some(&c.title), c.message.as_deref()).is_empty()
    })
}

pub fn comment_row(c: &Comment, uid: &str) -> Value {
    let replies: Vec<_> = c
        .child_comments_list
        .iter()
        .flatten()
        .filter(|reply| !reply.is_deleted)
        .map(|reply| comment_row(reply, uid))
        .collect();
    json!({
        "key":c.key(),"mine":c.owned_by(uid),"patch":c.patch.as_ref().map(|p|p.version_no),"date":c.comment_time,"resolved":c.resolved,"author":c.author.name,
        "content":c.content,"html":crate::markdown::render(&c.content).ok(),
        "editedAt":c.last_edit_time,"editedBy":c.last_edit_user.as_ref().map(|u|&u.name),
        "resolutionAt":c.last_resolved_status_change_time,
        "resolutionBy":c.last_resolved_status_change_user.as_ref().map(|u|&u.name),
        "path":c.path,"line":c.line_number, "replies":replies
    })
}
