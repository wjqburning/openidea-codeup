//! Read one Codeup comment category per call. Only a complete snapshot is
//! published. The tab owns the continuation and the host progress handle.
use super::*;

#[derive(Clone, Copy)]
pub(super) enum Destination {
    Activity,
    Threads {
        unresolved: bool,
        step: Option<bool>,
    },
}

pub(super) struct DiscussionLoad {
    ticket: String,
    task: host::Task,
    destination: Destination,
    pages: std::vec::IntoIter<(&'static str, bool)>,
    total: u32,
    comments: Vec<Comment>,
}

impl Drop for DiscussionLoad {
    fn drop(&mut self) {
        host::cancel_schedule(&self.ticket);
    }
}

pub(crate) fn end_task(ticket: &str) {
    EDITORS.with(|editors| {
        for editor in editors.borrow().values().flatten() {
            let mut editor = editor.borrow_mut();
            if editor
                .loading
                .as_ref()
                .is_some_and(|job| job.ticket == ticket)
            {
                editor.loading = None;
                break;
            }
        }
    });
}

impl Editor {
    pub(super) fn start_discussion(&mut self, destination: Destination) -> ResultOf<Value> {
        self.loading = None;
        let unresolved = matches!(
            destination,
            Destination::Threads {
                unresolved: true,
                ..
            }
        );
        let mr = &self.review.as_ref().ok_or("Review is not loaded")?.mr;
        if !self.api.demo() {
            let ticket = format!(
                "comments-{:016x}",
                getrandom::u64().map_err(|e| e.to_string())?
            );
            match host::begin_detached_task(&ticket, tr("Load Codeup discussions", "加载云效讨论"))
            {
                Ok(task) => {
                    let pages: Vec<_> = Api::published_pages(unresolved).collect();
                    self.loading = Some(DiscussionLoad {
                        ticket: ticket.clone(),
                        task,
                        destination,
                        total: pages.len() as u32,
                        pages: pages.into_iter(),
                        comments: vec![],
                    });
                    return self.read_discussion(&ticket);
                }
                // A host allows at most four detached jobs per plugin. Other
                // tabs can still read discussions with a scoped task.
                Err(openidea_plugin::Error::Invalid(message)) => {
                    host::log(openidea_plugin::LogLevel::Warn, &message)
                }
                Err(error) => return Err(error.to_string()),
            }
        }
        let rows = self.api.comments(mr, unresolved)?;
        self.show_discussion(destination, rows)
    }

    pub(super) fn read_discussion(&mut self, ticket: &str) -> ResultOf<Value> {
        let cancelled = || tr("Discussion loading cancelled", "已取消加载讨论").to_string();
        if self.loading.as_ref().is_none_or(|job| job.ticket != ticket) {
            return Err(cancelled());
        }
        // Taking ownership here releases progress on every early return.
        let mut job = self.loading.take().ok_or_else(cancelled)?;
        if job.task.is_cancelled() {
            return Err(cancelled());
        }
        let mr = &self.review.as_ref().ok_or("Review is not loaded")?.mr;
        let (kind, resolved) = job.pages.next().ok_or_else(cancelled)?;
        job.comments
            .extend(self.api.published_page(mr, kind, resolved)?);
        if job.task.is_cancelled() {
            return Err(cancelled());
        }
        job.task
            .report(job.total - job.pages.len() as u32, Some(job.total), None);
        if job.pages.len() > 0 {
            // A lost bridge reply must not leave a live task pinning the plugin.
            host::schedule(ticket, 90_000).map_err(|e| e.to_string())?;
            self.loading = Some(job);
            return Ok(json!({"discussionTicket":ticket}));
        }
        self.show_discussion(job.destination, std::mem::take(&mut job.comments))
    }

    fn show_discussion(&mut self, destination: Destination, rows: Vec<Comment>) -> ResultOf<Value> {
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
                            self.anchors.insert(key, (i, side, line));
                            row["jump"] = json!(true);
                        }
                    }
                }
                Ok(Value::Array(entries))
            }
            Destination::Threads { unresolved, step } => {
                let review = self.review.as_mut().ok_or("Review is not loaded")?;
                review.set_discussion(rows, unresolved);
                if let (Some(backward), Mode::Comments(d)) = (step, &mut review.mode) {
                    review.selected_thread = d.step(None, backward);
                }
                self.revision += 1;
                Ok(json!({"revision":self.revision,"overview":null}))
            }
        }
    }
}
