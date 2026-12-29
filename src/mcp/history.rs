//! Snapshots from public APIs and the current account's local review history.
use super::*;

pub(super) async fn since_review(
    data: &mut Value,
    api: &Api,
    mr: &Mr,
    io: &Read,
    page: usize,
) -> ResultOf<()> {
    let patches = api.read_patches(io, mr).await?;
    let latest = Pair::latest(&patches)?.right;
    let baseline = crate::view::review_baseline(api,mr,&patches)?
        .ok_or("No valid IDE review checkpoint for this account and MR. Use mr_file_list for a full review.")?;
    data["baseline"] = review::version(baseline);
    data["latest"] = review::version(&latest);
    if baseline.patch_set_biz_id == latest.patch_set_biz_id {
        data["upToDate"] = json!(true);
        paginate(data, page, &[], review::file);
    } else {
        if baseline.version_no >= latest.version_no {
            return Err(crate::actions::stale());
        }
        let pair = Pair::select(
            &patches,
            &baseline.patch_set_biz_id,
            &latest.patch_set_biz_id,
        )?;
        data["upToDate"] = json!(false);
        review::describe(data, &pair);
        let files = api.read_tree(io, mr, &pair).await?;
        paginate(data, page, &files, review::file);
    }
    Ok(())
}

pub(super) async fn work_items(
    data: &mut Value,
    api: &Api,
    mr: &Mr,
    io: &Read,
    page: usize,
    candidates: Vec<String>,
) -> ResultOf<()> {
    // Projex can only look up a relation from the work item's side.
    let mut ids = api.known_items(mr)?;
    for id in candidates {
        if !ids.contains(&id) {
            ids.push(id)
        }
    }
    const BATCH: usize = 5;
    let mut rows = Vec::new();
    for id in ids.iter().skip((page - 1) * BATCH).take(BATCH) {
        if let Some(relation) = api.read_relation(io, mr, id).await? {
            let item = api.read_work_item(io, id).await?;
            rows.push(json!({"id":item.id,"subject":item.subject,"serialNumber":item.serial_number,"relationId":relation}));
        }
    }
    data["scope"] = json!("knownAndSuppliedIds");
    data["complete"] = json!(false);
    data["items"] = json!(rows);
    data["page"] = json!(page);
    data["nextPage"] = json!((page * BATCH < ids.len()).then_some(page + 1));
    Ok(())
}

pub(super) async fn activity(
    data: &mut Value,
    api: &Api,
    mr: &Mr,
    io: &Read,
    page: usize,
) -> ResultOf<()> {
    let (patches, comments) =
        crate::reads::join(api.read_patches(io, mr), api.read_discussion(io, mr, false)).await?;
    let mut events = Vec::new();
    let mut push = |kind: &str, time: &Option<String>, author: Option<&str>, details: Value| {
        let at = time
            .as_deref()
            .and_then(|v| chrono::DateTime::parse_from_rfc3339(v).ok());
        events.push((
            at,
            json!({"kind":kind,"at":time,"author":author,"details":details}),
        ));
    };
    push(
        "created",
        &mr.create_time,
        Some(&mr.author.name),
        Value::Null,
    );
    for p in &patches {
        push("version", &p.create_time, None, review::version(p));
    }
    for person in mr.reviewers.iter().flatten() {
        if person.has_reviewed != Some(false)
            && matches!(
                person.review_opinion_status.as_deref(),
                Some("PASS" | "NOT_PASS")
            )
        {
            push(
                "review",
                &person.review_time,
                Some(&person.name),
                json!({"opinion":person.review_opinion_status}),
            );
        }
    }
    for (c, parent) in comment_rows(&comments) {
        push(
            if parent.is_some() { "reply" } else { "comment" },
            &c.comment_time,
            Some(&c.author.name),
            review::comment(c, parent, None),
        );
        if c.last_edit_time.is_some() {
            push(
                "commentEdited",
                &c.last_edit_time,
                c.last_edit_user.as_ref().map(|u| u.name.as_str()),
                json!({"commentId":c.comment_biz_id}),
            );
        }
        if let Some(resolved) = c.resolved
            && c.last_resolved_status_change_time.is_some()
        {
            push(
                if resolved { "resolved" } else { "reopened" },
                &c.last_resolved_status_change_time,
                c.last_resolved_status_change_user
                    .as_ref()
                    .map(|u| u.name.as_str()),
                json!({"commentId":c.comment_biz_id}),
            );
        }
    }
    // updateTime is not necessarily the time of a close or merge.
    data["state"] = json!(mr.state());
    data["mergeCommit"] = json!(mr.merged_revision);
    data["snapshotOnly"] = json!(true);
    events.sort_by_key(|(at, _)| (at.is_none(), *at));
    paginate(data, page, &events, |(_, v)| v.clone());
    Ok(())
}
