//! The tab and the native tool window operate on the same revision and file cache.
use super::*;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "camelCase")]
enum Request {
    Review {
        id: u32,
        revision: u32,
        command: Command,
    },
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum Command {
    Tree,
    Native,
    Preview { key: String },
    Open { key: String },
    Select { key: String },
    Line { target: LineComment },
    Button { id: String, key: String },
    Navigate { event: Navigation },
}

#[derive(Deserialize)]
#[serde(tag = "kind", content = "key", rename_all = "camelCase")]
enum Navigation {
    Expand(String),
    Collapse(String),
    ExpandAll,
    CollapseAll,
    Locate(String),
    SetGrouping(bool),
}

pub(super) fn dispatch(
    tab: &str,
    key: &str,
    text: &str,
) -> Result<Option<String>, openidea_plugin::Error> {
    let Request::Review {
        id,
        revision,
        command,
    } = serde_json::from_str(text)
        .map_err(|e| openidea_plugin::Error::Invalid(format!("Invalid tab message: {e}")))?
    else {
        return Ok(None);
    };
    let reply = match run(tab, key, revision, command) {
        Ok(data) => json!({"id":id,"data":data}),
        Err(Error::Failed(message)) => json!({"id":id,"error":message}),
        Err(Error::Stale) => json!({"id":id,"error":crate::actions::stale()}),
        Err(e) => json!({"id":id,"error":e.to_string()}),
    }
    .to_string();
    if reply.len() > 8 << 20 {
        let error = tr(
            "Preview too large. Open the file in the IDE.",
            "预览过大，请在 IDE 中打开文件。",
        );
        return Ok(Some(json!({"id":id,"error":error}).to_string()));
    }
    Ok(Some(reply))
}

fn run(tab: &str, key: &str, revision: u32, command: Command) -> Result<Value, Error> {
    let (review, link) = match tab {
        detail::TAB => {
            let (mount, link) = detail::mount(key, revision)?;
            (ReviewKind::Detail(mount), link)
        }
        creation::TAB => {
            let (draft, link) = creation::tab_review(key, revision)?;
            (ReviewKind::Draft(draft), link)
        }
        _ => return Err(Error::Stale),
    };
    match command {
        Command::Native => {
            link.show(review).map_err(Error::Failed)?;
            return Ok(Value::Null);
        }
        Command::Tree => {}
        Command::Preview { key } => {
            let (diff, path) = review.diff(&key)?.map_err(Error::Failed)?;
            let hunks = crate::diff::hunks(
                diff.left.as_deref().unwrap_or_default(),
                diff.right.as_deref().unwrap_or_default(),
            );
            return Ok(
                json!({"path":path,"hunks":hunks,"left":diff.left,"right":diff.right,"leftLabel":diff.left_label,"rightLabel":diff.right_label}),
            );
        }
        Command::Open { key } => {
            let (diff, path) = review.diff(&key)?.map_err(Error::Failed)?;
            let snapshot = openidea_plugin::FileDiff {
                left: diff.left,
                right: diff.right,
                left_label: diff.left_label,
                right_label: diff.right_label,
                title: diff.title,
            };
            host::open_file_diff(&snapshot, Some(&path))
                .map_err(|e| Error::Failed(e.to_string()))?;
            return Ok(Value::Null);
        }
        Command::Navigate { event } => review.handle(match event {
            Navigation::Expand(k) => Event::Tree(ViewEvent::Expand(k)),
            Navigation::Collapse(k) => Event::Tree(ViewEvent::Collapse(k)),
            Navigation::ExpandAll => Event::ExpandAll,
            Navigation::CollapseAll => Event::CollapseAll,
            Navigation::Locate(k) => Event::Locate(k),
            Navigation::SetGrouping(flat) => {
                Event::SetGrouping(if flat { "flat" } else { "directory" }.into())
            }
        })?,
        Command::Select { key } => review.handle(Event::Tree(ViewEvent::Select(key)))?,
        Command::Button { id, key } => {
            let ReviewKind::Detail(mount) = &review else {
                return Err(Error::Stale);
            };
            mount.with_review(|r, _| {
                if r.selected_thread.as_ref() == Some(&key) {
                    Ok(())
                } else {
                    Err(Error::Stale)
                }
            })?;
            review.handle(Event::Tree(ViewEvent::Button(id)))?;
        }
        Command::Line { target } => {
            let ReviewKind::Detail(mount) = &review else {
                return Err(Error::Stale);
            };
            mount.line_comment(target)?;
            return Ok(Value::Null);
        }
    }
    let model = review.render()?;
    let rows:Vec<_>=model.rows.into_iter().map(|row|{
        let (item,path,status)=match row{
            Row::Group(item)=>(item,None,None),
            Row::File(file)=>(file.item,Some(file.file_name),Some(file.status)),
        };
        json!({"key":item.key,"parent":item.parent,"label":item.label,"icon":item.icon,"detail":item.detail,
               "expanded":item.expanded,"expandable":item.expandable,"path":path,"status":status})
    }).collect();
    let toolbar: Vec<_> = model
        .toolbar
        .iter()
        .filter(|b| b.enabled)
        .map(|b| json!({"id":b.id,"label":b.label}))
        .collect();
    let mut data =
        json!({"rows":rows,"status":model.status,"toolbar":toolbar,"flat":model.grouping=="flat"});
    if let ReviewKind::Detail(mount) = &review {
        mount.with_review(|r, _| {
            if let Mode::Comments(d) = &r.mode {
                data["discussion"] = json!(true);
                data["selected"] = json!(r.selected_thread);
                if let Some(thread) = d
                    .groups
                    .values()
                    .flatten()
                    .find(|t| Some(&t.key) == r.selected_thread.as_ref())
                {
                    let comment = &d.comments[thread.index];
                    data["line"] = json!(comment.line_number);
                    data["side"] = json!(if comment
                        .patch
                        .as_ref()
                        .is_some_and(|p| p.patch_set_biz_id == r.pair.left.patch_set_biz_id)
                    {
                        "left"
                    } else {
                        "right"
                    });
                    data["transcript"] =
                        json!(crate::report::comments(std::slice::from_ref(comment)));
                }
            }
            Ok(())
        })?;
    }
    Ok(data)
}
