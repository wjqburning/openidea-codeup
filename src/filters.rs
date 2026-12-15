//! Web inbox toolbar and pickers. Only a confirmed selection creates a new query.
use crate::{
    ResultOf,
    api::{Api, Member, PAGE},
    inbox::RequestList,
    model::{Choice, Filter, ListQuery, ListState},
    tr,
};
use openidea_plugin::{PickItem, host};

fn kinds() -> [(&'static str, &'static str); 2] {
    [
        ("UNDER_DEV", tr("Draft (WIP)", "开发中（WIP）")),
        ("UNDER_REVIEW", tr("In review", "评审中")),
    ]
}

fn caption(id: &str) -> &'static str {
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

impl RequestList {
    fn state_label(&self, state: ListState) -> String {
        let label = caption(state.key());
        match self.counts[state as usize] {
            Some(n) if n > 99 => format!("{label} 99+"),
            Some(n) => format!("{label} {n}"),
            None => label.to_owned(),
        }
    }

    fn state_id(&self, state: ListState) -> String {
        let mode = if self.query.state == state {
            "on"
        } else {
            "off"
        };
        format!("openidea.choice.{mode}.{}", state.key())
    }

    pub(crate) fn fields(&self) -> Vec<(&'static str, Option<String>)> {
        let q = &self.query;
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

    pub fn controls(&self) -> Vec<(String, String, bool)> {
        let q = &self.query;
        let mut buttons = vec![];
        for state in ListState::OPTIONS {
            if q.scope != Filter::Pending || state == ListState::Opened {
                buttons.push((
                    self.state_id(state),
                    self.state_label(state),
                    q.scope != Filter::Pending,
                ));
            }
        }
        for (id, value) in self.fields() {
            buttons.push((
                format!("openidea.filter.{id}"),
                field_label(id, value.as_deref()),
                true,
            ));
        }
        if *q != ListQuery::opened(q.scope) {
            buttons.push(("reset".into(), tr("Reset", "重置").into(), true));
        }
        buttons
    }

    pub fn choose(&self, action: &str) -> ResultOf<Option<ListQuery>> {
        let mut q = self.query.clone();
        if let Some(state) = ListState::OPTIONS
            .into_iter()
            .find(|s| self.state_id(*s) == action)
        {
            if q.scope == Filter::Pending || q.state == state {
                return Ok(None);
            }
            q.state = state;
            if state != ListState::Opened {
                q.kinds.clear();
            }
            return Ok(Some(q));
        }
        if action == "reset" {
            q = ListQuery::opened(q.scope);
        } else if action == "search" {
            let Some(value) = host::input(
                tr(
                    "Title, MR link, !number or id:business-id",
                    "输入标题、MR 链接、!编号或 id:业务ID",
                ),
                Some(&q.search),
            )
            .map_err(|e| e.to_string())?
            else {
                return Ok(None);
            };
            q.search = value.trim().into();
        }
        Ok((q != self.query).then_some(q))
    }
}

// Only identifiers returned by this picker may become query values. Names and
// repository identities never come from the webview.
#[derive(Default)]
pub(crate) struct Picker {
    field: String,
    known: std::collections::HashMap<String, Choice>,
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

    pub fn page(&mut self, api: &Api, query: &str, page: usize) -> ResultOf<serde_json::Value> {
        use serde_json::json;
        if !(1..=1000).contains(&page) || query.len() > 1024 {
            return Err("Invalid filter page".into());
        }
        let field = self.field.as_str();
        let query = query.trim();
        let mut rows = vec![];
        let mut seen = std::collections::HashSet::new();
        let mut error = None;
        let mut more = false;
        let mut append = |c: Candidate| {
            let choice = c.choice;
            if !choice.id.is_empty() && !choice.name.is_empty() && seen.insert(choice.id.clone()) {
                rows.push(
                    json!({"id":choice.id,"name":choice.name,"detail":c.detail,"color":c.color}),
                );
                self.known.insert(choice.id.clone(), choice);
            }
        };
        if field == "kinds" {
            for (id, name) in kinds() {
                append(Candidate {
                    choice: Choice {
                        id: id.into(),
                        name: name.into(),
                    },
                    detail: None,
                    color: None,
                });
            }
        } else {
            if query.is_empty() && page == 1 && matches!(field, "author" | "reviewer") {
                for member in member_candidates(api.repository_members()?) {
                    append(member);
                }
            }
            match candidates(api, field, page, query) {
                Ok(items) => {
                    more = items.len() == PAGE;
                    for item in items {
                        append(item);
                    }
                }
                Err(e) => error = Some(e),
            }
        }
        Ok(json!({"rows":rows,"more":more,"error":error,"manage":field=="label" && !api.demo()}))
    }

    pub fn initial(&mut self, api: &Api) -> ResultOf<serde_json::Value> {
        let selected: Vec<_> = self
            .known
            .values()
            .map(|c| serde_json::json!({"id":c.id,"name":c.name}))
            .collect();
        let mut page = self.page(api, "", 1)?;
        page["selected"] = serde_json::json!(selected);
        Ok(page)
    }

    pub fn apply(&self, list: &RequestList, ids: &[String]) -> ResultOf<Option<ListQuery>> {
        let mut q = list.query.clone();
        let mut seen = std::collections::HashSet::new();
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
            "target" if values.len() <= 1 => q.target = values.into_iter().next().map(|v| v.name),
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

    pub fn label_action(&mut self, api: &Api, create: bool) -> ResultOf<serde_json::Value> {
        if self.field != "label" {
            return Err("Action unavailable".into());
        }
        if create {
            if let Some(c) = new_label(api)? {
                let row = serde_json::json!({"id":c.id,"name":c.name});
                self.known.insert(c.id.clone(), c);
                return Ok(row);
            }
        } else {
            let url = format!(
                "https://codeup.aliyun.com/{}/settings/labels",
                api.repository_path()?
            );
            host::open_url(&url).map_err(|e| e.to_string())?;
        }
        Ok(serde_json::Value::Null)
    }
}

struct Candidate {
    choice: Choice,
    color: Option<String>,
    detail: Option<String>,
}

fn member_candidates(members: Vec<Member>) -> Vec<Candidate> {
    members
        .into_iter()
        .map(|member| Candidate {
            color: None,
            choice: Choice {
                id: member.user_id,
                name: member.name,
            },
            detail: member.username,
        })
        .collect()
}

fn candidates(api: &Api, field: &str, page: usize, text: &str) -> ResultOf<Vec<Candidate>> {
    Ok(match field {
        "author" | "reviewer" => member_candidates(api.members(page, text)?),
        "label" => api
            .repository_labels(page, text)?
            .into_iter()
            .map(|tag| Candidate {
                color: tag.color,
                choice: Choice {
                    id: tag.id,
                    name: tag.name,
                },
                detail: tag.description,
            })
            .collect(),
        "target" => api
            .branches(page, text)?
            .into_iter()
            .map(|b| Candidate {
                color: None,
                choice: Choice {
                    id: b.name.clone(),
                    name: b.name,
                },
                detail: None,
            })
            .collect(),
        _ => unreachable!(),
    })
}

fn new_label(api: &Api) -> ResultOf<Option<Choice>> {
    let Some(name) = host::input(tr("Label name", "类标名称"), None).map_err(|e| e.to_string())?
    else {
        return Ok(None);
    };
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 50 {
        return Err(tr(
            "Enter a label name of 1–50 characters.",
            "请输入 1 至 50 个字符的类标名称。",
        )
        .into());
    }
    let Some(description) =
        host::input(tr("Label description", "类标描述"), None).map_err(|e| e.to_string())?
    else {
        return Ok(None);
    };
    let colors = crate::api::LABEL_COLORS.map(|color| PickItem::new(color, color));
    let Some(color) =
        host::pick(tr("Label color", "类标颜色"), &colors).map_err(|e| e.to_string())?
    else {
        return Ok(None);
    };
    if !host::confirm(
        tr("Create repository label", "新建仓库类标"),
        &format!("{name} · {color}\n{description}"),
    )
    .map_err(|e| e.to_string())?
    {
        return Ok(None);
    }
    let tag = api.save_label(None, name, &description, &color)?;
    Ok(Some(Choice {
        id: tag.id,
        name: tag.name,
    }))
}
