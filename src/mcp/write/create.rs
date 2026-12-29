//! One confirmed creation. Codeup requires separate writes for labels and subscribers.
use super::*;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct NewRequest {
    source_branch: String,
    target_branch: String,
    title: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    reviewer_ids: Vec<String>,
    #[serde(default)]
    subscriber_ids: Vec<String>,
    #[serde(default)]
    label_ids: Vec<String>,
    label_page: Option<usize>,
    #[serde(default)]
    work_item_ids: Vec<String>,
    #[serde(default)]
    wip: bool,
    #[serde(default)]
    trigger_ai_review: bool,
}

impl NewRequest {
    pub(super) fn validate(&self) -> ResultOf<()> {
        if self.source_branch == self.target_branch
            || [&self.source_branch, &self.target_branch].iter().any(|s| {
                s.len() > 1024
                    || !valid_path(s)
                    || s.chars().any(|c| c.is_control() || c.is_whitespace())
            })
        {
            return Err("Choose distinct Codeup branches".into());
        }
        for selected in [
            &self.reviewer_ids,
            &self.subscriber_ids,
            &self.label_ids,
            &self.work_item_ids,
        ] {
            ids(selected)?;
        }
        if self
            .label_page
            .is_some_and(|page| self.label_ids.is_empty() || !(1..=1000).contains(&page))
        {
            return Err("Choose labels from one repository page".into());
        }
        api::validate_title(&self.title)?;
        api::validate_description(&self.description)
    }

    pub(super) fn submit(
        &self,
        write: &Write,
        api: &Api,
        ctx: &Invocation,
        started: Instant,
    ) -> ResultOf<Value> {
        let draft = creation::Draft {
            source: self.source_branch.clone(),
            target: self.target_branch.clone(),
            title: self.title.clone(),
            description: self.description.clone(),
            reviewers: self.reviewer_ids.clone(),
            wip: self.wip,
            ai_review: self.trigger_ai_review,
            labels: self.label_ids.clone(),
            work_items: self.work_item_ids.clone(),
        };
        let payload = draft.payload(api.repo);
        payload.validate(api.repo)?;
        let tips = || -> ResultOf<_> {
            let tip = |name: &str| {
                api.remote_branch(name)?
                    .commit
                    .map(|c| c.id)
                    .filter(|s| api::is_full_sha(s))
                    .ok_or_else(stale)
            };
            Ok((tip(&draft.source)?, tip(&draft.target)?))
        };
        let before = tips()?;
        let mut summary = format!(
            "{:?} → {:?}\n{} → {}\n{:?}\n{:?}",
            draft.source, draft.target, before.0, before.1, payload.title, draft.description
        );
        if draft.ai_review {
            if let Some(reason) = api
                .compare_branches(&draft.source, &draft.target)?
                .ai_review_limit()
            {
                return Err(reason);
            }
            summary.push_str(tr("\nStart Codeup AI review", "\n启动云效 AI 评审"));
        }
        let mut choices = Session::new(api.clone());
        if !draft.reviewers.is_empty() || !self.subscriber_ids.is_empty() {
            let members = immediate(api.read_repository_members(&Read::Inline))?;
            for (heading, selected) in [
                (tr("\nReviewers", "\n评审人"), &draft.reviewers),
                (
                    tr("\nAdd subscribers", "\n添加订阅人"),
                    &self.subscriber_ids,
                ),
            ] {
                if selected.is_empty() {
                    continue;
                }
                summary.push_str(heading);
                people(&mut summary, &mut choices, &members, &[], selected)?;
            }
        }
        if !draft.labels.is_empty() {
            summary.push_str(tr("\nLabels", "\n类标"));
            labels(
                &mut summary,
                &mut choices,
                api,
                &draft.labels,
                self.label_page,
            )?;
        }
        for id in &draft.work_items {
            item(&mut summary, &mut choices, api, id)?;
        }
        if !write.approve(ctx, api, &summary, started)? {
            return Ok(json!({"status":"cancelled"}));
        }
        let matches = immediate(crate::inbox::RequestList::branch_matches(
            api,
            &Read::Inline,
            &draft.source,
            Some(&draft.target),
        ))?;
        if !matches.rows.is_empty() || matches.more {
            return Err("Cannot rule out an existing open MR for these branches".into());
        }
        if tips()? != before {
            return Err(stale());
        }
        let created = match api.create(&payload) {
            Ok(mr) => mr,
            Err(CreateError::Rejected(error)) => return Err(error),
            Err(CreateError::Unconfirmed) => {
                return Err("Creation unconfirmed. Check mr_list before retrying.".into());
            }
        };
        api.remember_items(&created, &draft.work_items, None);
        // Never discard the new MR number or replay creation if a follow-up fails.
        let mut receipt = json!({"status":"applied","created":true,"number":created.local_id});
        let mut failed = serde_json::Map::new();
        if draft.wip && !created.wip() {
            failed.insert("wip".into(), json!("WIP not confirmed"));
        }
        if !draft.labels.is_empty()
            && let Err(e) = api.attach_labels(&created, &draft.labels, true)
        {
            failed.insert("labels".into(), json!(e));
        }
        if !self.subscriber_ids.is_empty()
            && let Err(e) = self.add_subscribers(api, &created, &choices)
        {
            failed.insert("subscribers".into(), json!(e));
        }
        if !failed.is_empty() {
            receipt["status"] = json!("partial");
            receipt["errors"] = Value::Object(failed);
            receipt["verifyBeforeRetry"] = json!(true);
        }
        Ok(receipt)
    }

    fn add_subscribers(&self, api: &Api, created: &Mr, choices: &Session) -> ResultOf<()> {
        // The endpoint replaces all subscribers, including those Codeup assigned.
        // Codeup can advance a new MR from review to merge-ready before
        // the first detail read. Use that read as the replacement snapshot.
        let shown = api.detail(created)?;
        if !created.active()
            || !shown.active()
            || !actions::same_branches(&shown, created)
            || shown.wip() != created.wip()
        {
            return Err(stale());
        }
        let mut ids = Vec::new();
        for p in shown.subscribers.as_deref().ok_or_else(stale)? {
            ids.push(
                p.user_id
                    .clone()
                    .filter(|id| api::valid_id(id))
                    .ok_or_else(stale)?,
            );
        }
        let previous = ids.len();
        for id in &self.subscriber_ids {
            if !ids.contains(id) {
                ids.push(id.clone());
            }
        }
        if ids.len() == previous {
            return Ok(());
        }
        let pair = Pair::latest(&api.patches(&shown)?)?;
        Change::Subscribers { ids }.apply(api, &shown, &pair, choices)
    }
}
