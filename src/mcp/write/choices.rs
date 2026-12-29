//! Resolve user-supplied IDs to the choices shown in the confirmation dialog.
use super::*;

pub(super) fn people(
    summary: &mut String,
    choices: &mut Session,
    members: &[api::Member],
    previous: &[crate::model::Person],
    selected: &[String],
) -> ResultOf<()> {
    for old in previous {
        let id = old.user_id.as_ref().ok_or_else(stale)?;
        if !selected.contains(id) {
            summary.push_str(&format!("\n− {:?} ({id:?})", old.name));
        }
    }
    for id in selected {
        let name = if let Some(person) = members.iter().find(|m| &m.user_id == id) {
            choices.reviewers.insert(id.clone());
            &person.name
        } else {
            &previous
                .iter()
                .find(|m| m.user_id.as_ref() == Some(id))
                .ok_or_else(stale)?
                .name
        };
        summary.push_str(&format!("\n{name:?} ({id:?})"));
    }
    Ok(())
}

pub(super) fn labels(
    summary: &mut String,
    choices: &mut Session,
    api: &Api,
    ids: &[String],
    page: Option<usize>,
) -> ResultOf<()> {
    for label in immediate(api.read_repository_labels(&Read::Inline, page.unwrap_or(1), ""))? {
        if ids.contains(&label.id) {
            summary.push_str(&format!("\n{:?} ({:?})", label.name, label.id));
            choices.labels.insert(label.id);
        }
    }
    if choices.labels.len() != ids.len() {
        return Err(stale());
    }
    Ok(())
}

pub(super) fn item(
    summary: &mut String,
    choices: &mut Session,
    api: &Api,
    id: &str,
) -> ResultOf<()> {
    let row = api.work_item(id)?;
    summary.push_str(&format!(
        "\n{} {:?} ({id:?})",
        tr("Work item", "工作项"),
        row.subject
    ));
    choices.work_items.insert(row.id);
    Ok(())
}
