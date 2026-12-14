//! Native inbox toolbar and pickers. Only a confirmed selection creates a new query.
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

    pub fn choose(&self, api: &Api, action: &str) -> ResultOf<Option<ListQuery>> {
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
        } else {
            let Some(id) = action.strip_prefix("openidea.filter.") else {
                return Ok(None);
            };
            let Some((_, value)) = self.fields().into_iter().find(|(field, _)| *field == id) else {
                return Ok(None);
            };
            // The host anchors a quick pick only when its title matches the button exactly.
            let title = field_label(id, value.as_deref());
            match id {
                "kinds" => {
                    let was_all = q.kinds.is_empty();
                    let mut items = vec![PickItem::new(
                        &pick_key(was_all, "openidea.option.all"),
                        caption("all"),
                    )];
                    items.extend(kinds().map(|(key, name)| {
                        let checked = q.kinds.iter().any(|k| k == key);
                        PickItem::new(&pick_key(checked, &format!("openidea.option.{key}")), name)
                    }));
                    let Some(keys) = host::pick_many(&title, &items).map_err(|e| e.to_string())?
                    else {
                        return Ok(None);
                    };
                    // The picker returns the final checked set. A newly checked All clears
                    // a specific type, while a prechecked All yields to a new type.
                    let clear = !was_all && keys.contains(&items[0].key);
                    q.kinds = kinds()
                        .into_iter()
                        .zip(&items[1..])
                        .filter(|(_, i)| keys.contains(&i.key))
                        .map(|((key, _), _)| key.to_string())
                        .collect();
                    if clear || q.kinds.len() == kinds().len() {
                        q.kinds.clear();
                    }
                }
                "target" => {
                    if let Some(choices) = pick_field(api, id, &title, &[])? {
                        q.target = choices.into_iter().next().map(|c| c.name);
                    }
                }
                _ => {
                    let selected = match id {
                        "author" => &mut q.authors,
                        "reviewer" => &mut q.reviewers,
                        "label" => &mut q.labels,
                        _ => return Err("Unknown list filter".into()),
                    };
                    if let Some(choices) = pick_field(api, id, &title, selected)? {
                        *selected = choices;
                    }
                }
            }
        }
        Ok((q != self.query).then_some(q))
    }
}

fn pick_key(checked: bool, key: &str) -> String {
    if checked {
        format!("openidea.checked.{key}")
    } else {
        key.to_owned()
    }
}

struct Candidate {
    choice: Choice,
    key: String,
    detail: Option<String>,
}

fn member_candidates(members: Vec<Member>) -> Vec<Candidate> {
    members
        .into_iter()
        .map(|member| Candidate {
            key: format!("member:{}", member.user_id),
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
                key: format!(
                    "tag:{}:{}",
                    tag.color.as_deref().unwrap_or_default(),
                    tag.id
                ),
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
                key: format!("branch:{}", b.name),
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

// Base candidates stay selectable during a search. Keep checked remote rows in
// subsequent prompts even when another query no longer matches them.
fn pick_field(
    api: &Api,
    field: &str,
    title: &str,
    initial: &[Choice],
) -> ResultOf<Option<Vec<Choice>>> {
    let (layout, heading) = match field {
        "author" => ("members", tr("Select author", "选择发起人")),
        "reviewer" => ("members", tr("Select reviewer", "选择评审人")),
        "label" => ("tags", tr("Labels", "类标")),
        "target" => ("lookup", caption(field)),
        _ => unreachable!(),
    };
    let multiple = field != "target";
    let loading = api.task(tr("Load Codeup filters", "加载云效筛选项"));
    // Repository members remain available if the organization lookup fails.
    let (mut base, has_more, mut error) = if layout == "members" {
        let repository = member_candidates(api.repository_members()?);
        match candidates(api, field, 1, "") {
            Ok(mut members) => {
                let more = members.len() == PAGE;
                members.extend(repository);
                (members, more, None)
            }
            Err(e) => (repository, false, Some(e)),
        }
    } else {
        let rows = candidates(api, field, 1, "")?;
        let more = rows.len() == PAGE;
        (rows, more, None)
    };
    drop(loading);
    for c in initial {
        if !base.iter().any(|v| v.choice.id == c.id) {
            let key = if field == "label" {
                format!("tag::{}", c.id)
            } else {
                format!("member:{}", c.id)
            };
            base.push(Candidate {
                choice: c.clone(),
                key,
                detail: None,
            });
        }
    }
    let mut matches: Vec<Candidate> = Vec::new();
    let mut retained: Vec<Candidate> = Vec::new();
    let mut more = has_more;
    let mut page = 1;
    let mut query = String::new();
    loop {
        let mut items = Vec::new();
        let mut choices = std::collections::HashMap::new();
        let mut ids = std::collections::HashSet::new();
        if !multiple {
            items.push(PickItem::new("all", caption("all")));
        }
        if field == "label" && !api.demo() {
            items.push(PickItem::new("openidea.new", tr("New", "新建")));
            items.push(PickItem::new("openidea.manage", tr("Manage", "管理")));
        }
        let mut found = Vec::new();
        for (group, remote) in [(&matches, true), (&base, false), (&retained, false)] {
            let output = if remote { &mut found } else { &mut items };
            for row in group {
                let id = &row.choice.id;
                if id.is_empty() || row.choice.name.is_empty() || !ids.insert(id) {
                    continue;
                }
                let key = pick_key(initial.iter().any(|c| c.id == *id), &row.key);
                let mut item = PickItem::new(&key, &row.choice.name);
                item.description = row.detail.clone();
                choices.insert(key, row);
                output.push(item);
            }
        }
        let mut marker = PickItem::new("openidea.search", heading);
        marker.description = Some(layout.into());
        items.push(marker);
        items.extend(found);
        if more {
            items.push(PickItem::new("openidea.more", tr("Next page", "下一页")));
        }
        if let Some(e) = &error {
            items.push(PickItem::new("openidea.error", e));
        }
        let answer = if multiple {
            host::pick_many(title, &items)
        } else {
            host::pick(title, &items).map(|v| v.map(|key| vec![key]))
        };
        let Some(keys) = answer.map_err(|e| e.to_string())? else {
            return Ok(None);
        };
        let mut selected = Vec::new();
        let mut action = None;
        for key in &keys {
            if let Some(row) = choices.get(key) {
                selected.push(row.choice.clone());
            } else if items.iter().any(|i| i.key == *key) && action.is_none() {
                action = Some(key.as_str());
            } else {
                return Err("Invalid filter selection".into());
            }
        }
        match action {
            None => return Ok(Some(selected)),
            Some("all") => return Ok(Some(vec![])),
            Some("openidea.manage") => {
                let url = format!(
                    "https://codeup.aliyun.com/{}/settings/labels",
                    api.repository_path()?
                );
                host::open_url(&url).map_err(|e| e.to_string())?;
                return Ok(None);
            }
            Some("openidea.new") => {
                let Some(label) = new_label(api)? else {
                    return Ok(None);
                };
                selected.push(label);
                return Ok(Some(selected));
            }
            Some("openidea.search") => {
                let Some(text) = host::input(title, Some(&query)).map_err(|e| e.to_string())?
                else {
                    return Ok(None);
                };
                query = text.trim().to_owned();
                retained.append(&mut matches);
                retained.retain(|v| {
                    selected.iter().any(|c| c.id == v.choice.id)
                        && !base.iter().any(|c| c.choice.id == v.choice.id)
                });
                page = 1;
                error = None;
                if query.is_empty() {
                    more = has_more;
                    continue;
                }
            }
            Some("openidea.more") => page += 1,
            Some("openidea.error") => {}
            _ => return Err("Unknown filter action".into()),
        }
        match candidates(api, field, page, &query) {
            Ok(rows) => {
                more = rows.len() == PAGE;
                matches.extend(rows);
                error = None;
            }
            Err(e) => {
                more = false;
                error = Some(e);
            }
        }
    }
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
