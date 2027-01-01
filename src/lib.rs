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
mod git;
mod inbox;
mod markdown;
#[cfg(not(feature = "preview"))]
mod mcp;
mod model;
mod reads;
mod report;
#[cfg(any(test, feature = "preview"))]
mod sample;
#[cfg(test)]
mod tests;
mod tree;
mod view;
mod workspace;

use openidea_plugin::{Error, Invocation, Plugin, host, register_plugin};

#[derive(Default)]
pub struct Codeup;

impl Plugin for Codeup {
    fn activate(&mut self, ctx: &openidea_plugin::Context) -> Result<(), Error> {
        use openidea_plugin::EventKind;
        let inline = ctx.has("events") && ctx.has("editor.read");
        view::inline::enable(
            inline
                && host::subscribe_paths("document-changed", &[])
                    .inspect_err(|e| host::log(openidea_plugin::LogLevel::Warn, &e.to_string()))
                    .is_ok(),
        );
        if ctx.has("events") {
            for kind in [
                EventKind::SettingsChanged,
                EventKind::VcsChanged,
                EventKind::ProjectClosed,
                EventKind::EditorFocused,
                EventKind::WindowFocused,
            ] {
                if let Err(e) = host::subscribe(kind) {
                    host::log(openidea_plugin::LogLevel::Warn, &e.to_string())
                }
            }
        }
        Ok(())
    }

    fn handle_events(&mut self, events: &[openidea_plugin::Event], ctx: &Invocation) {
        view::inbox::monitor::events(events, ctx);
        view::inline::events(events, ctx);
        for event in events {
            match event {
                openidea_plugin::Event::Timer(id) => reads::wake(id, false),
                openidea_plugin::Event::Other { kind, data } if kind == "task-cancelled" => {
                    if let Ok(id) = serde_json::from_str::<String>(data) {
                        reads::wake(&id, true);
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
        arg: Option<&str>,
    ) -> Result<Option<String>, Error> {
        if id == "open-thread" {
            return view::inline::jump(ctx, arg).map(|()| None);
        }
        view::inbox::commands::run(id, ctx, arg)
    }
}
#[cfg(feature = "preview")]
register_plugin!(Codeup, views, search);
#[cfg(not(feature = "preview"))]
register_plugin!(Codeup, views, search, mcp);

fn tr(en: &'static str, zh: &'static str) -> &'static str {
    if host::locale().starts_with("zh") {
        zh
    } else {
        en
    }
}
fn permission_hint(error: &Error) {
    if let Error::Denied(capability) = error {
        let body = format!("{} · {capability}", tr("Permission required", "需要权限"));
        if let Err(e) = host::notify_with_actions(
            openidea_plugin::NotificationLevel::Warning,
            "Codeup",
            &body,
            &[openidea_plugin::NotificationAction::new(
                tr("Plugin permissions", "插件权限"),
                "permissions",
            )],
        ) {
            host::log(openidea_plugin::LogLevel::Warn, &e.to_string())
        }
    }
}
type ResultOf<T> = Result<T, String>;
