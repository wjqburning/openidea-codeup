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
mod reads;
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
    fn handle_events(&mut self, events: &[openidea_plugin::Event], _: &Invocation) {
        for event in events {
            match event {
                openidea_plugin::Event::Timer(id) => view::wake(id, false),
                openidea_plugin::Event::Other { kind, data } if kind == "task-cancelled" => {
                    if let Ok(id) = serde_json::from_str::<String>(data) {
                        view::wake(&id, true);
                    }
                }
                _ => {}
            }
        }
        for action in events
            .iter()
            .filter_map(openidea_plugin::Event::diff_review_action)
        {
            view::diff_action(action);
        }
    }

    fn run_command(
        &mut self,
        id: &str,
        ctx: &Invocation<'_>,
        _: Option<&str>,
    ) -> Result<Option<String>, Error> {
        view::inbox::run_command(id, ctx)?;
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
