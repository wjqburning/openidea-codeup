//! One local creation form per account, repository and launch branch.
//! A second window must not replace a newer form when it closes.
use super::*;
use openidea_plugin::host;
use serde::Serialize;
use sha2::{Digest, Sha256};

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Form {
    source: Option<String>,
    target: Option<String>,
    title: String,
    description: String,
    reviewers: Vec<Choice>,
    labels: Vec<Choice>,
    items: Vec<Choice>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    unconfirmed: bool,
}

#[derive(Deserialize, Serialize)]
pub(super) struct Choice {
    id: String,
    name: String,
    color: Option<String>,
}

pub(super) struct Local {
    key: String,
    last: Option<[u8; 32]>,
    loaded: bool,
}

impl Local {
    pub(super) fn new(api: &Api, branch: Option<&str>) -> Self {
        let mut account = json!([api.org, api.uid, api.repo, branch]);
        if let (Some(id), Value::Array(parts)) = (api.checkout_id(), &mut account) {
            parts.push(json!(id));
        }
        Self {
            key: format!("creation.{:x}", Sha256::digest(account.to_string())),
            last: None,
            loaded: false,
        }
    }

    fn get(&self) -> ResultOf<Option<String>> {
        host::storage::get(&self.key).map_err(|e| e.to_string())
    }

    fn fingerprint(raw: &str) -> [u8; 32] {
        Sha256::digest(raw).into()
    }

    pub(super) fn restore(&mut self, session: &mut Session) -> ResultOf<Value> {
        let raw = self.get()?;
        let form: Option<Form> = raw
            .as_deref()
            .map(serde_json::from_str)
            .transpose()
            .map_err(|e| e.to_string())?;
        if let Some(data) = &form {
            // Only choices previously offered by the host could have been saved.
            for (rows, offered) in [
                (&data.reviewers, &mut session.reviewers),
                (&data.labels, &mut session.labels),
                (&data.items, &mut session.work_items),
            ] {
                offered.extend(rows.iter().map(|row| row.id.clone()));
            }
        }
        self.last = raw.as_deref().map(Self::fingerprint);
        self.loaded = true;
        Ok(json!(form))
    }

    pub(super) fn save(&mut self, session: &Session, form: Option<Form>) -> ResultOf<Value> {
        if let Some(data) = &form {
            if session.created.is_some() || session.unconfirmed || data.unconfirmed {
                return Err(stale_comparison());
            }
            for (rows, offered) in [
                (&data.reviewers, &session.reviewers),
                (&data.labels, &session.labels),
                (&data.items, &session.work_items),
            ] {
                if rows
                    .iter()
                    .any(|row| row.id.is_empty() || !offered.contains(&row.id))
                {
                    return Err(stale_comparison());
                }
            }
        }
        self.store(form)
    }

    fn store(&mut self, form: Option<Form>) -> ResultOf<Value> {
        if !self.loaded || self.get()?.as_deref().map(Self::fingerprint) != self.last {
            return Err(tr(
                "Draft changed in another tab. Reopen before editing.",
                "另一标签页已修改草稿，请重新打开后编辑。",
            )
            .into());
        }
        if let Some(data) = form {
            let raw = serde_json::to_string(&data).map_err(|e| e.to_string())?;
            host::storage::set(&self.key, &raw).map_err(|e| e.to_string())?;
            self.last = Some(Self::fingerprint(&raw));
        } else if self.last.is_some() {
            host::storage::delete(&self.key).map_err(|e| e.to_string())?;
            self.last = None;
        }
        Ok(Value::Null)
    }

    pub(super) fn finish(&mut self, session: &Session) {
        if self.last.is_none() {
            return;
        }
        let result = if session.unconfirmed {
            self.get().and_then(|raw| {
                let mut form: Form = serde_json::from_str(&raw.ok_or_else(stale_comparison)?)
                    .map_err(|e| e.to_string())?;
                form.unconfirmed = true;
                self.store(Some(form))
            })
        } else {
            self.store(None)
        };
        if let Err(e) = result {
            host::notify(
                openidea_plugin::NotificationLevel::Warning,
                "Codeup",
                &format!(
                    "{} · {e}",
                    tr("Could not update local draft", "未能更新本地草稿")
                ),
            );
        }
    }
}

#[test]
fn uncertain_creation_preserves_form_and_stale_tabs_cannot_discard_it() {
    let (_host, api) = crate::tests::wire();
    let mut local = Local::new(&api, None);
    let mut other = Local::new(&api, None);
    let mut session = Session::new(api);
    local.restore(&mut session).unwrap();
    let data = json!({"title":"Work","description":"Notes","reviewers":[],"items":[],"labels":[]});
    local
        .save(&session, Some(serde_json::from_value(data).unwrap()))
        .unwrap();
    other.restore(&mut session).unwrap();
    session.unconfirmed = true;
    local.finish(&session);
    assert!(other.save(&session, None).is_err());
    let restored = other.restore(&mut session).unwrap();
    assert_eq!(restored["unconfirmed"], true);
    assert_eq!(restored["description"], "Notes");
}
