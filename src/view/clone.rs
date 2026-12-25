//! The native clone dialog owns confirmation, credentials and Git operations.
use crate::{
    api::catalog,
    auth,
    reads::{Lane, Owner},
};
use openidea_plugin::{Error, host, views::ViewEvent};
use serde::Deserialize;
use serde_json::json;

pub(crate) const VIEW: &str = "cloneSources/codeup";

#[derive(Deserialize)]
struct Request {
    id: u32,
    window: [u32; 4],
    #[serde(flatten)]
    command: Action,
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "camelCase")]
enum Action {
    Status,
    Login,
    Organizations,
    Repositories {
        org: String,
        query: String,
        page: usize,
    },
    Release,
}

pub(super) fn handle(event: ViewEvent) -> Result<(), Error> {
    let ViewEvent::Message(text) = event else {
        return Ok(());
    };
    let Request {
        id,
        window,
        command,
    } = serde_json::from_str(&text).map_err(|e| Error::Invalid(e.to_string()))?;
    let owner = Owner::Clone(window);
    match command {
        Action::Status => owner.reply(
            id,
            Ok(json!({"locale":host::locale(), "signedIn":catalog::signed_in()})),
        ),
        Action::Login => owner.reply(id, auth::login().map(|()| json!(null))),
        Action::Organizations => owner.start(Lane::List, id, |io| async move {
            Ok(json!(catalog::organizations(&io).await?))
        }),
        Action::Repositories { org, query, page } => owner.start(Lane::List, id, |io| async move {
            Ok(json!(catalog::repositories(&io, &org, &query, page).await?))
        }),
        Action::Release => owner.cancel(&[]),
    }
    Ok(())
}
