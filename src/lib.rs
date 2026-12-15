//! Codeup API and embedded review views.
#![cfg(any(target_arch = "wasm32", test))]
mod actions;
mod api;
mod auth;
mod conflict;
mod creation;
mod detail;
mod diff;
mod discussion;
mod filters;
mod inbox;
mod markdown;
mod model;
mod report;
#[cfg(any(test, feature = "preview"))]
mod sample;
#[cfg(test)]
mod tests;
mod tree;
mod view;

use openidea_plugin::{Error, Invocation, Plugin, host, register_plugin};

#[derive(Default)]
pub struct Codeup;

impl Plugin for Codeup {
    fn run_command(
        &mut self,
        id: &str,
        _: &Invocation<'_>,
        _: Option<&str>,
    ) -> Result<Option<String>, Error> {
        if id != "open" {
            return Err(Error::NotFound(id.to_owned()));
        }
        host::reveal_view("codeup")?;
        Ok(None)
    }
}
register_plugin!(Codeup, views);

fn tr(en: &'static str, zh: &'static str) -> &'static str {
    if host::locale().starts_with("zh") {
        zh
    } else {
        en
    }
}
type ResultOf<T> = Result<T, String>;
