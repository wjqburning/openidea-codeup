//! Web inbox toolbar and pickers. Only a confirmed selection creates a new query.
use crate::{
    ResultOf,
    api::{Api, PAGE},
    inbox::RequestList,
    model::{Choice, Filter, ListQuery, ListState},
    tr,
};
use openidea_plugin::host;
use std::collections::{HashMap, HashSet};

fn kinds() -> [(&'static str, &'static str); 2] {
    [
        ("UNDER_DEV", tr("Draft (WIP)", "开发中（WIP）")),
        ("UNDER_REVIEW", tr("In review", "评审中")),
    ]
}

pub(crate) fn caption(id: &str) -> &'static str {
    match id {
        "opened" => tr("Open", "已开启"),
        "merged" => tr("Merged", "已合并"),
        "closed" => tr("Closed", "已关闭"),
        "all" => tr("All", "全部"),
        "author" => tr("Author", "发起人"),
        "reviewer" => tr("Reviewer", "评审人"),
        "kinds" => tr("Type", "类型"),
        "target" => tr("Target", "目标分支"),
        "label" => tr("Label", "类标"),
        _ => unreachable!(),
    }
}

fn field_label(id: &str, value: Option<&str>) -> String {
    let mut label = format!("{}{}", caption(id), tr(": ", "："));
    let mut chars = value
        .unwrap_or_else(|| caption("all"))
        .chars()
        .filter(|c| !c.is_control());
    label.extend(chars.by_ref().take(24));
    if chars.next().is_some() {
        label.push('…');
    }
    label
}

#[derive(serde::Serialize)]
pub(crate) struct StateTab {
    pub id: String,
    pub label: &'static str,
    pub count: Option<usize>,
    pub selected: bool,
    pub enabled: bool,
}

impl RequestList {
    fn state_id(&self, state: ListState) -> String {
        let mode = if self.query.state == state {
            "on"
        } else {
            "off"
        };
        format!("openidea.choice.{mode}.{}", state.key())
    }

    pub(crate) fn fields(&self) -> Vec<(&'static str, Option<String>)> {
        self.query.fields()
    }
}

impl ListQuery {
    pub(crate) fn fields(&self) -> Vec<(&'static str, Option<String>)> {
        let q = self;
        let names = |choices: &[Choice]| {
            (!choices.is_empty()).then(|| {
                choices
                    .iter()
                    .map(|c| c.name.as_str())
                    .collect::<Vec<_>>()
                    .join(tr(", ", "、"))
            })
        };
        let mut fields = vec![];
        if q.scope != Filter::Mine {
            fields.push(("author", names(&q.authors)));
        }
        if q.scope != Filter::Pending {
            fields.push(("reviewer", names(&q.reviewers)));
        }
        if q.state == ListState::Opened {
            let selected = kinds()
                .into_iter()
                .filter(|(key, _)| q.kinds.iter().any(|k| k == key))
                .map(|(_, name)| name)
                .collect::<Vec<_>>()
                .join(tr(", ", "、"));
            fields.push(("kinds", (!selected.is_empty()).then_some(selected)));
        }
        fields.push(("target", q.target.clone()));
        fields.push(("label", names(&q.labels)));
        fields
    }
}
impl RequestList {
    pub fn state_tabs(&self) -> Vec<StateTab> {
        let enabled = self.query.scope != Filter::Pending;
        ListState::OPTIONS
            .into_iter()
            .filter(|&state| enabled || state == ListState::Opened)
            .map(|state| StateTab {
                id: self.state_id(state),
                label: caption(state.key()),
                count: self.counts[state as usize],
                selected: self.query.state == state,
                enabled,
            })
            .collect()
    }

    pub fn filter_controls(&self) -> Vec<(String, String)> {
        let mut buttons = self
            .fields()
            .into_iter()
            .map(|(id, value)| {
                (
                    format!("openidea.filter.{id}"),
                    field_label(id, value.as_deref()),
                )
            })
            .collect::<Vec<_>>();
        if self.query != ListQuery::opened(self.query.scope) {
            buttons.push(("reset".into(), tr("Reset filters", "重置筛选").into()));
        }
        buttons
    }

    pub fn choose(&self, action: &str) -> Option<ListQuery> {
        let mut q = self.query.clone();
        if let Some(state) = ListState::OPTIONS
            .into_iter()
            .find(|s| self.state_id(*s) == action)
        {
            if q.scope == Filter::Pending || q.state == state {
                return None;
            }
            q.state = state;
            if state != ListState::Opened {
                q.kinds.clear();
            }
            return Some(q);
        }
        match action {
            "clear-author" => q.authors.clear(),
            "clear-reviewer" => q.reviewers.clear(),
            "clear-kinds" => q.kinds.clear(),
            "clear-target" => q.target = None,
            "clear-label" => q.labels.clear(),
            "clear-source" => q.source = None,
            "reset" => q = ListQuery::opened(q.scope),
            _ => {}
        }
        (q != self.query).then_some(q)
    }

    pub fn search(&self, text: &str) -> Option<ListQuery> {
        let search = text.trim();
        (search != self.query.search).then(|| ListQuery {
            search: search.to_owned(),
            ..self.query.clone()
        })
    }
}

// Only identifiers returned by this picker may become query values. Names and
// repository identities never come from the webview.
#[derive(Default, Clone)]
pub(crate) struct Picker {
    field: String,
    known: HashMap<String, Choice>,
}

impl Picker {
    pub fn start(list: &RequestList, field: &str) -> ResultOf<Self> {
        if !list.fields().iter().any(|(name, _)| *name == field) {
            return Err("Filter unavailable".into());
        }
        let mut picker = Self {
            field: field.to_owned(),
            ..Self::default()
        };
        let q = &list.query;
        let selected = match field {
            "author" => q.authors.clone(),
            "reviewer" => q.reviewers.clone(),
            "label" => q.labels.clone(),
            "target" => q
                .target
                .iter()
                .map(|name| Choice {
                    id: name.clone(),
                    name: name.clone(),
                })
                .collect(),
            "kinds" => kinds()
                .into_iter()
                .filter(|(id, _)| q.kinds.iter().any(|k| k == id))
                .map(|(id, name)| Choice {
                    id: id.into(),
                    name: name.into(),
                })
                .collect(),
            _ => return Err("Unknown filter".into()),
        };
        for c in selected {
            picker.known.insert(c.id.clone(), c);
        }
        Ok(picker)
    }

    #[cfg(test)]
    pub fn page(&mut self, api: &Api, query: &str, page: usize) -> ResultOf<serde_json::Value> {
        crate::reads::immediate(self.read_page(api, &crate::reads::Read::Inline, query, page))
    }
    pub async fn read_page(
        &mut self,
        api: &Api,
        io: &crate::reads::Read,
        query: &str,
        page: usize,
    ) -> ResultOf<serde_json::Value> {
        use serde_json::json;
        if !(1..=1000).contains(&page) || query.len() > 1024 {
            return Err("Invalid filter page".into());
        }
        let field = self.field.as_str();
        let query = query.trim();
        if field == "target" {
            let branches = api.read_branches(io, page, query).await?;
            let more = branches.len() == PAGE;
            let mut rows = Vec::with_capacity(branches.len());
            for branch in branches {
                let name = branch.name;
                if !name.is_empty() {
                    rows.push(json!({"name":name,"defaultBranch":branch.default_branch}));
                    self.known.insert(
                        name.clone(),
                        Choice {
                            id: name.clone(),
                            name,
                        },
                    );
                }
            }
            return Ok(json!({"rows":rows,"more":more}));
        }
        let mut rows = vec![];
        let mut seen = HashSet::new();
        let mut error = None;
        let mut more = false;
        let mut append =
            |id: String, name: String, detail: Option<String>, color: Option<String>| {
                if !id.is_empty() && !name.is_empty() && seen.insert(id.clone()) {
                    rows.push(json!({"id":id,"name":name,"detail":detail,"color":color}));
                    self.known.insert(id.clone(), Choice { id, name });
                }
            };
        match field {
            "author" | "reviewer" => return self.member_page(api, io, query, page).await,
            "kinds" => {
                for (id, name) in kinds() {
                    append(id.into(), name.into(), None, None);
                }
            }
            "label" => match api.read_repository_labels(io, page, query).await {
                Ok(items) => {
                    more = items.len() == PAGE;
                    for tag in items {
                        append(tag.id, tag.name, tag.description, tag.color);
                    }
                }
                Err(e) => error = Some(e),
            },
            _ => return Err("Unknown filter".into()),
        }
        Ok(json!({"rows":rows,"more":more,"error":error}))
    }

    async fn member_page(
        &mut self,
        api: &Api,
        io: &crate::reads::Read,
        query: &str,
        page: usize,
    ) -> ResultOf<serde_json::Value> {
        // Keep repository order and account names when organization results
        // supply extra contact details for the same user.
        let mut members = if query.is_empty() && page == 1 {
            api.read_repository_members(io).await?
        } else {
            Vec::new()
        };
        let mut positions: HashMap<_, _> = members
            .iter()
            .enumerate()
            .map(|(index, m)| (m.user_id.clone(), index))
            .collect();
        let mut more = false;
        let mut error = None;
        match api.read_members(io, page, query).await {
            Ok(results) => {
                more = results.len() == PAGE;
                for member in results {
                    if member.user_id.is_empty() || member.name.is_empty() {
                        continue;
                    }
                    if let Some(&index) = positions.get(&member.user_id) {
                        let existing = &mut members[index];
                        if existing.email.is_none() {
                            existing.email = member.email;
                        }
                        if existing.username.is_none() {
                            existing.username = member.username;
                        }
                    } else {
                        positions.insert(member.user_id.clone(), members.len());
                        members.push(member);
                    }
                }
            }
            Err(e) => error = Some(e),
        }
        let rows: Vec<_> = members
            .into_iter()
            .map(|member| {
                let row = member.picker_row();
                self.known.insert(
                    member.user_id.clone(),
                    Choice {
                        id: member.user_id,
                        name: member.name,
                    },
                );
                row
            })
            .collect();
        Ok(serde_json::json!({"rows":rows,"more":more,"error":error,"viewer":api.uid}))
    }

    #[cfg(test)]
    pub fn initial(&mut self, api: &Api) -> ResultOf<serde_json::Value> {
        crate::reads::immediate(self.read_initial(api, &crate::reads::Read::Inline))
    }
    pub async fn read_initial(
        &mut self,
        api: &Api,
        io: &crate::reads::Read,
    ) -> ResultOf<serde_json::Value> {
        let selected: Vec<_> = self
            .known
            .values()
            .map(|c| serde_json::json!({"id":c.id,"name":c.name}))
            .collect();
        let mut page = self.read_page(api, io, "", 1).await?;
        page["selected"] = serde_json::json!(selected);
        if self.field == "label" && !api.demo() {
            page["colors"] = serde_json::json!(crate::api::LABEL_COLORS);
        }
        Ok(page)
    }

    pub fn apply(&self, list: &RequestList, ids: &[String]) -> ResultOf<Option<ListQuery>> {
        let mut q = list.query.clone();
        let mut seen = HashSet::new();
        let values = ids
            .iter()
            .filter(|id| seen.insert(*id))
            .map(|id| {
                self.known
                    .get(id)
                    .cloned()
                    .ok_or("Invalid filter selection")
            })
            .collect::<Result<Vec<_>, _>>()?;
        match self.field.as_str() {
            "author" => q.authors = values,
            "reviewer" => q.reviewers = values,
            "label" => q.labels = values,
            "target" if ids.len() <= 1 => q.target = values.into_iter().next().map(|v| v.name),
            "kinds" => {
                q.kinds = if values.len() == kinds().len() {
                    vec![]
                } else {
                    values.into_iter().map(|v| v.id).collect()
                }
            }
            _ => return Err("Invalid filter".into()),
        }
        Ok((q != list.query).then_some(q))
    }

    pub fn manage_labels(&self, api: &Api) -> ResultOf<()> {
        if self.field != "label" || api.demo() {
            return Err("Action unavailable".into());
        }
        let url = format!(
            "https://codeup.aliyun.com/{}/settings/labels",
            api.repository_path()?
        );
        host::open_url(&url).map_err(|e| e.to_string())
    }

    pub fn create_label(
        &mut self,
        api: &Api,
        name: &str,
        description: &str,
        color: &str,
    ) -> ResultOf<serde_json::Value> {
        if self.field != "label" || api.demo() || !crate::api::LABEL_COLORS.contains(&color) {
            return Err("Action unavailable".into());
        }
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 50 {
            return Err(tr(
                "Enter a label name of 1–50 characters.",
                "请输入 1 至 50 个字符的类标名称。",
            )
            .into());
        }
        if !host::confirm(
            tr("Create repository label", "新建仓库类标"),
            &format!("{name} · {color}\n{description}"),
        )
        .map_err(|e| e.to_string())?
        {
            return Ok(serde_json::Value::Null);
        }
        let tag = api.save_label(None, name, description, color)?;
        self.known.insert(
            tag.id.clone(),
            Choice {
                id: tag.id.clone(),
                name: tag.name.clone(),
            },
        );
        Ok(serde_json::json!(tag))
    }
}
