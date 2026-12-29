//! Resolve pasted Codeup references via the configured API origin and repository.
use super::{Api, Mr, ResultOf, codeup_web_repo, enc, tr};
use openidea_plugin::{LogLevel, host};
use serde::Deserialize;
use sha2::{Digest, Sha256};

pub(crate) fn request_number(value: &str) -> Option<u64> {
    value
        .parse::<u64>()
        .ok()
        .filter(|n| *n > 0 && n.to_string() == value)
}

#[derive(Clone, Copy, Default, Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum MrView {
    #[default]
    Overview,
    Files,
}

pub(crate) struct RequestLink<'a> {
    pub repo: &'a str,
    pub number: u64,
    pub view: MrView,
}

impl<'a> RequestLink<'a> {
    pub fn parse(input: &'a str) -> Option<Self> {
        let clean = input.split(['?', '#']).next()?.trim_end_matches('/');
        let (repo, tail) = clean.rsplit_once("/change/")?;
        let (number, view) = match tail.strip_suffix("/diffs") {
            Some(number) => (number, MrView::Files),
            None => (tail, MrView::Overview),
        };
        Some(Self {
            repo: codeup_web_repo(repo)?,
            number: request_number(number)?,
            view,
        })
    }

    pub fn url(&self) -> String {
        let suffix = match self.view {
            MrView::Overview => "",
            MrView::Files => "/diffs",
        };
        format!(
            "https://codeup.aliyun.com/{}/change/{}{suffix}",
            self.repo, self.number
        )
    }
}

fn invalid_reference() -> String {
    tr(
        "Enter an MR link for this repository, !number or id:business-id.",
        "请输入当前仓库的合并请求链接、!编号或 id:业务ID。",
    )
    .into()
}

impl Api {
    pub(crate) fn request_key(&self, mr: &Mr) -> String {
        let account = Sha256::digest(serde_json::to_vec(&(&self.org, &self.uid)).unwrap());
        format!("{account:x}:{}:{}", mr.target_project_id, mr.local_id)
    }

    #[cfg(test)]
    pub(crate) fn request_reference(&self, input: &str) -> ResultOf<Option<Mr>> {
        crate::reads::immediate(self.read_reference(&crate::reads::Read::Inline, input))
            .map(|r| r.map(|(mr, _)| mr))
    }
    pub(crate) async fn read_reference(
        &self,
        io: &crate::reads::Read,
        input: &str,
    ) -> ResultOf<Option<(Mr, Option<&'static str>)>> {
        let input = input.trim();
        if let Some(id) = input.strip_prefix("id:") {
            let value = id.trim();
            if !valid_id(value) {
                return Err(invalid_reference());
            }
            let path = format!("changeRequests/{}", enc(value));
            let mr: Mr = self.current_read(|| self.read_get(io, &path)).await?;
            if mr.local_id == 0 || mr.target_project_id != self.repo {
                return Err(invalid_reference());
            }
            return Ok(Some((mr, None)));
        }
        let (number, destination) = if input.starts_with("https://codeup.aliyun.com/") {
            let link = RequestLink::parse(input).ok_or_else(invalid_reference)?;
            if link.repo != self.read_repository_path(io).await? {
                return Err(invalid_reference());
            }
            let page = match link.view {
                MrView::Files => "files",
                MrView::Overview => "overview",
            };
            (link.number, Some(page))
        } else if let Some(number) = input
            .strip_prefix(['!', '#'])
            .filter(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()))
        {
            (request_number(number).ok_or_else(invalid_reference)?, None)
        } else {
            return Ok(None);
        };
        let mr = self
            .current_read(|| self.read_mr_number(io, number))
            .await?;
        self.remember_review(&mr, None);
        Ok(Some((mr, destination)))
    }

    pub(crate) async fn read_mr_number(
        &self,
        io: &crate::reads::Read,
        number: u64,
    ) -> ResultOf<Mr> {
        if number == 0 {
            return Err(invalid_reference());
        }
        let mr: Mr = self
            .read_get(
                io,
                &format!("repositories/{}/changeRequests/{number}", self.repo),
            )
            .await?;
        if mr.local_id != number || mr.target_project_id != self.repo {
            return Err(invalid_reference());
        }
        Ok(mr)
    }

    // Projex lists relations per work item. Remember only IDs and recheck each
    // association before showing it, including IDs submitted during creation.
    fn item_key(&self, mr: &Mr) -> String {
        format!("mr.items.{}", self.request_key(mr))
    }

    pub(crate) fn known_items(&self, mr: &Mr) -> ResultOf<Vec<String>> {
        if mr.target_project_id != self.repo {
            return Err(crate::actions::stale());
        }
        let Some(value) = host::storage::get(&self.item_key(mr)).map_err(|e| e.to_string())? else {
            return Ok(Vec::new());
        };
        let ids: Vec<String> = serde_json::from_str(&value).map_err(|e| e.to_string())?;
        if ids.iter().any(|id| !valid_id(id)) {
            return Err(crate::actions::stale());
        }
        Ok(ids)
    }

    pub(crate) fn remember_items(&self, mr: &Mr, add: &[String], remove: Option<&str>) {
        if add.is_empty() && remove.is_none() {
            return;
        }
        // A local storage failure must not turn a confirmed write into a retry.
        let save = || -> ResultOf<()> {
            let mut ids = self.known_items(mr)?;
            let previous = ids.clone();
            ids.retain(|id| Some(id.as_str()) != remove);
            for id in add {
                if !valid_id(id) {
                    return Err(crate::actions::stale());
                }
                if !ids.contains(id) {
                    ids.push(id.clone())
                }
            }
            if ids != previous {
                let value = serde_json::to_string(&ids).map_err(|e| e.to_string())?;
                host::storage::set(&self.item_key(mr), &value).map_err(|e| e.to_string())?;
            }
            Ok(())
        };
        if let Err(error) = save() {
            host::log(
                LogLevel::Warn,
                &format!("Cannot save MR work item IDs: {error}"),
            )
        }
    }

    #[cfg(test)]
    pub(crate) fn linked_item(
        &self,
        mr: &Mr,
        id: &str,
    ) -> ResultOf<Option<(super::WorkItem, String)>> {
        crate::reads::immediate(self.read_linked_item(&crate::reads::Read::Inline, mr, id))
    }
    pub(crate) async fn read_linked_item(
        &self,
        io: &crate::reads::Read,
        mr: &Mr,
        id: &str,
    ) -> ResultOf<Option<(super::WorkItem, String)>> {
        if !self.known_items(mr)?.iter().any(|v| v == id) {
            return Err(crate::actions::stale());
        }
        let Some(relation) = self.read_relation(io, mr, id).await? else {
            self.remember_items(mr, &[], Some(id));
            return Ok(None);
        };
        Ok(Some((self.read_work_item(io, id).await?, relation)))
    }

    pub(crate) fn relation(&self, mr: &Mr, item: &str) -> ResultOf<Option<String>> {
        crate::reads::immediate(self.read_relation(&crate::reads::Read::Inline, mr, item))
    }
    pub(crate) async fn read_relation(
        &self,
        io: &crate::reads::Read,
        mr: &Mr,
        item: &str,
    ) -> ResultOf<Option<String>> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Relation {
            business_id: String,
            project_id: String,
            category: String,
            relation_record_id: String,
        }
        if self.repo != mr.target_project_id || !valid_id(item) {
            return Err(crate::actions::stale());
        }
        let path = self.relations_path(item);
        let records: Vec<Relation> = self
            .read(io, &format!("{path}?category=codeupMergeRequest"), None)
            .await?;
        let repo = self.repo.to_string();
        let number = mr.local_id.to_string();
        let mut matching = records.into_iter().filter(|r| {
            r.category == "codeupMergeRequest" && r.project_id == repo && r.business_id == number
        });
        let Some(record) = matching.next() else {
            return Ok(None);
        };
        if matching.next().is_some() || !valid_id(&record.relation_record_id) {
            return Err(crate::actions::stale());
        }
        Ok(Some(record.relation_record_id))
    }

    pub(super) fn relations_path(&self, item: &str) -> String {
        format!(
            "/projex/organizations/{}/workitems/{}/extRelationRecords",
            enc(&self.org),
            enc(item)
        )
    }
}

pub(crate) fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}
