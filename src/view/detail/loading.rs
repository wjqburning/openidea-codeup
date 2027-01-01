//! Reads complete only while their owning tab and comparison are current.
use super::*;
use crate::reads::{Lane, Read};

#[derive(Clone, Copy)]
pub(super) enum Destination {
    Activity,
    Threads {
        unresolved: bool,
        step: Option<bool>,
    },
}

impl Editor {
    pub(super) fn show_discussion(
        &mut self,
        destination: Destination,
        rows: Vec<Comment>,
    ) -> ResultOf<Value> {
        match destination {
            Destination::Activity => {
                let review = self.review.as_ref().ok_or("Review is not loaded")?;
                let files = review.files.as_ref();
                let grouped = Discussion::new(rows, false, files, &review.pair);
                let mut entries: Vec<_> = grouped
                    .comments
                    .iter()
                    .map(|c| crate::detail::comment_row(c, &self.api.uid))
                    .collect();
                self.inline.reset(self.diff_session);
                self.anchors.clear();
                for thread in grouped.groups.values().flatten() {
                    let c = &grouped.comments[thread.index];
                    let row = &mut entries[thread.index];
                    if let Some(anchor) = c.display_anchor(&review.pair) {
                        row["currentVersion"] = json!(
                            anchor.patch == Some(review.pair.right.patch_set_biz_id.as_str())
                        );
                        if anchor.relocated {
                            row["relocated"] = json!({"path":anchor.path,"line":anchor.line});
                        }
                    }
                    if let (Some(files), Some(i)) = (files, thread.file) {
                        row["fileKey"] = json!(files.keys[i]);
                        row["currentFile"] = json!(files.selected.as_ref() == Some(&files.keys[i]));
                        if let Some((side, line)) =
                            diff::position(c, &review.pair, &files.changes[i])
                            && let Some(key) = c.key()
                        {
                            if self.inline.add(&key, c, i, side, line, review) {
                                row["editor"] = json!(true);
                            }
                            self.anchors.insert(key, (i, side, line));
                            row["jump"] = json!(true);
                        }
                    }
                }
                Ok(Value::Array(entries))
            }
            Destination::Threads { unresolved, step } => {
                let review = self.review.as_mut().ok_or("Review is not loaded")?;
                self.inline.reset(self.diff_session);
                review.set_discussion(rows, unresolved);
                if let Mode::Comments(d) = &review.mode
                    && let Some(files) = &review.files
                {
                    for thread in d.groups.values().flatten() {
                        let c = &d.comments[thread.index];
                        if let Some(i) = thread.file
                            && let Some(key) = c.key()
                            && let Some((side, line)) =
                                diff::position(c, &review.pair, &files.changes[i])
                        {
                            self.inline.add(&key, c, i, side, line, review);
                        }
                    }
                }
                if let (Some(backward), Mode::Comments(d)) = (step, &mut review.mode) {
                    review.selected_thread = d.step(None, backward);
                }
                self.revision += 1;
                Ok(json!({"revision":self.revision,"overview":null}))
            }
        }
    }
}

pub(super) fn lane(action: &Action) -> Option<Lane> {
    match action {
        Action::Load | Action::Compare { .. } => Some(Lane::Detail),
        Action::Probe => Some(Lane::Probe),
        Action::FileTree => Some(Lane::Tree),
        Action::Commits => Some(Lane::CommitHistory),
        Action::Commit { .. } => Some(Lane::CommitPreview),
        Action::AttachedLabels => Some(Lane::AttachedLabels),
        Action::LinkedItem { item_id } => Some(Lane::LinkedItem(item_id.clone())),
        Action::WorkItemRelation { item_id } => Some(Lane::Relation(item_id.clone())),
        Action::Drafts => Some(Lane::Drafts),
        Action::Checks => Some(Lane::Checks),
        Action::Activity | Action::Comments { .. } | Action::StepThread { .. } => {
            Some(Lane::Discussion)
        }
        Action::Picker { picker } => creation::OptionsPage::lane(picker),
        _ => None,
    }
}

pub(super) async fn execute(session: &Session, req: Request, io: &Read) -> ResultOf<Value> {
    let (api, revision, mr) = {
        let e = session.borrow();
        if !matches!(req.action, Action::Load) && e.revision != req.revision {
            return Err(crate::actions::stale());
        }
        (
            e.api.clone(),
            e.revision,
            e.review
                .as_ref()
                .map(|r| &r.mr)
                .unwrap_or(&e.request)
                .clone(),
        )
    };
    let current = || {
        let editor = session.borrow_mut();
        if editor.revision != revision {
            return Err(crate::actions::stale());
        }
        Ok(editor)
    };
    let mut loaded = None;
    match &req.action {
        Action::Probe => {
            // The page may start an edit or switch comparisons during this
            // request. Do not install a revision until it confirms a reload.
            if let Some(state) = session.borrow().list.upgrade()
                && let Ok(Some(inbox)) = &*state.borrow()
            {
                inbox.revisit();
            }
            let mut fresh = api.fetch_detail(io, &mr).await?;
            drop(current()?);
            fresh.retain_missing_fields(&mr);
            return Ok(json!(fresh != mr));
        }
        Action::Load => {
            let reuse = session.borrow().review.is_none() && revision == req.revision;
            loaded = Some(ReviewState::read(&api, io, &mr, reuse).await?);
        }
        Action::Compare { .. } | Action::FileTree => {
            let compare = matches!(req.action, Action::Compare { .. });
            let pair = {
                let editor = current()?;
                let r = editor.review.as_ref().ok_or_else(crate::actions::stale)?;
                if let Action::Compare { left, right } = &req.action {
                    Some(Pair::select(&r.patches, left, right)?)
                } else if r.files.is_none() {
                    Some(r.pair.clone())
                } else {
                    None
                }
            };
            if let Some(pair) = pair {
                let changes = api.read_tree(io, &mr, &pair).await?;
                current()?
                    .review
                    .as_mut()
                    .ok_or_else(crate::actions::stale)?
                    .install_tree(&api, pair, changes, compare)?;
            }
        }
        // These reads belong to the MR across comparison changes. A refresh
        // or metadata write invalidates them before installing its snapshot.
        Action::Commits => {
            if session.borrow().commits.is_none() {
                let pair = Pair::latest(
                    &session
                        .borrow()
                        .review
                        .as_ref()
                        .ok_or_else(crate::actions::stale)?
                        .patches,
                )?;
                let _task = io.task(tr("Load merge request commits", "加载合并请求提交记录"))?;
                let rows = api.read_commits(io, &mr, &pair).await?;
                let mut e = session.borrow_mut();
                let r = e.review.as_ref().ok_or_else(crate::actions::stale)?;
                if crate::actions::same_pair(&pair, &r.pair)
                    && let (Some(src), Some(dst)) = (
                        pair.range().review_bases.and_then(|b| b.get()),
                        r.pair.range().review_bases,
                    )
                {
                    dst.get_or_init(|| src.clone());
                }
                e.commits = Some(rows);
            }
            return Ok(Value::Array(
                session
                    .borrow()
                    .commits
                    .iter()
                    .flatten()
                    .map(crate::detail::commit_row)
                    .collect(),
            ));
        }
        Action::Commit { sha } => {
            let c = current()?
                .commits
                .iter()
                .flatten()
                .find(|c| &c.id == sha)
                .cloned()
                .ok_or("Unknown commit")?;
            let changes = api.read_exact_changes(io, &mr, c.range()?).await?;
            current()?
                .review
                .as_mut()
                .ok_or_else(crate::actions::stale)?
                .install_commit(&api, c, changes)?;
        }
        Action::LinkedItem { item_id } => {
            let Some((row, relation)) = api.read_linked_item(io, &mr, item_id).await? else {
                return Ok(Value::Null);
            };
            session
                .borrow_mut()
                .choices
                .work_items
                .insert(item_id.clone());
            return Ok(json!({"row":row,"relation":relation}));
        }
        Action::WorkItemRelation { item_id }
            if mr.can_edit_metadata() && session.borrow().choices.work_items.contains(item_id) =>
        {
            let relation = api.read_relation(io, &mr, item_id).await?;
            if relation.is_some() {
                api.remember_items(&mr, std::slice::from_ref(item_id), None);
            }
            return Ok(json!({"relation":relation}));
        }
        Action::AttachedLabels => {
            let labels = api.read_attached_labels(io, &mr).await?;
            let mut e = session.borrow_mut();
            let r = e.review.as_mut().ok_or_else(crate::actions::stale)?;
            if !r
                .mr
                .labels
                .iter()
                .flatten()
                .map(|l| &l.id)
                .eq(labels.iter().map(|l| &l.id))
            {
                r.mr.labels = Some(
                    labels
                        .iter()
                        .map(|l| LabelRef { id: l.id.clone() })
                        .collect(),
                );
                let updated = r.mr.labels.clone();
                e.sync_summary();
                e.request.labels = updated;
            }
            return Ok(json!(labels));
        }
        Action::Drafts => {
            // The tab identifies one account, repository and MR. Reloads
            // and replacement reads cancel this lane, file navigation does not.
            let rows = api.read_drafts(io, &mr).await?;
            return Ok(Value::Array(
                rows.iter()
                    .map(|c| crate::detail::comment_row(c, &api.uid))
                    .collect(),
            ));
        }
        Action::Checks => {
            let pair = current()?
                .review
                .as_ref()
                .ok_or_else(crate::actions::stale)?
                .pair
                .clone();
            let result = if pair.right.related_merge_item_type == Side::MergeSource {
                Some(api.read_checks(io, &mr, &pair).await)
            } else {
                None
            };
            let report = crate::report::check_report(&mr, &pair, || result.expect("source patch"));
            return Ok(current()?.present_checks(report));
        }
        Action::Picker { .. } => {
            if !mr.can_edit_metadata() {
                return Err(crate::actions::stale());
            }
            let Action::Picker { picker } = req.action else {
                unreachable!()
            };
            if matches!(picker, creation::Action::Branches { .. }) {
                return Err("Unknown picker".into());
            }
            let page = creation::OptionsPage::load(&api, io, picker).await?;
            return current()?.choices.apply_options(page);
        }
        Action::Activity | Action::Comments { .. } | Action::StepThread { .. } => {
            let destination = match req.action {
                Action::Activity => Destination::Activity,
                Action::Comments { unresolved } => Destination::Threads {
                    unresolved,
                    step: None,
                },
                Action::StepThread {
                    unresolved,
                    backward,
                } => {
                    if matches!(session.borrow().review.as_ref().map(|r|&r.mode),Some(Mode::Comments(d)) if d.unresolved==unresolved)
                    {
                        return current()?.run(req, None);
                    }
                    Destination::Threads {
                        unresolved,
                        step: Some(backward),
                    }
                }
                _ => unreachable!(),
            };
            let unresolved = matches!(
                destination,
                Destination::Threads {
                    unresolved: true,
                    ..
                }
            );
            let rows = api.read_discussion(io, &mr, unresolved).await?;
            let mut editor = current()?;
            let result = editor.show_discussion(destination, rows)?;
            editor.decorate_open();
            return Ok(result);
        }
        _ => return Err(crate::actions::stale()),
    }
    current()?.run(req, loaded)
}
