//! MCP exports cannot call host::confirm. Keep the typed intent in Rust and
//! give the invoking inbox only a single-use handle for its interactive event.
use super::write::Write;
use super::*;
use crate::{actions::stale, view::inbox::PaneId};
use std::{cell::RefCell, collections::VecDeque, time::Instant};

struct Request {
    id: String,
    scope: String,
    api: Api,
    number: Option<u64>,
    started: Instant,
    state: State,
}
enum State {
    Pending(Box<Write>),
    Finished(Value),
}
thread_local! {
    static REQUESTS: RefCell<VecDeque<Request>> = const { RefCell::new(VecDeque::new()) };
}

fn scope(ctx: &Invocation, api: &Api) -> ResultOf<String> {
    Ok(PaneId::new(ctx, [0; 4])
        .map_err(|e| e.to_string())?
        .session(api))
}

fn prune(rows: &mut VecDeque<Request>) {
    rows.retain(|r| {
        r.started.elapsed().as_secs()
            < match r.state {
                State::Pending(_) => 120,
                State::Finished(_) => 600,
            }
    });
}

pub(crate) fn status(ctx: &Invocation, project: Project, id: &str) -> ResultOf<Value> {
    let Project::Connected { repo, checkout } = project;
    REQUESTS.with_borrow_mut(|rows| {
        prune(rows);
        let row = rows
            .iter()
            .find(|r| r.id == id && r.api.remote == repo && r.api.checkout == checkout)
            .ok_or("Unknown or expired request. Verify Codeup before retrying.")?;
        let api = &row.api;
        if row.scope != scope(ctx, api)? {
            return Err(stale());
        }
        // Receipts belong to the original repository. Recheck the account on
        // every poll without looking up the same repository path again.
        immediate(api.verify_account(&Read::Inline))?;
        Ok(match &row.state {
            State::Pending(_) => {
                json!({"status":"pending_confirmation","repositoryId":api.repo,"requestId":id})
            }
            State::Finished(result) => result.clone(),
        })
    })
}

pub(crate) fn request(ctx: &Invocation, project: Project, write: Write) -> ResultOf<Value> {
    let number = write.target()?;
    let api = immediate(connect(project))?;
    let scope = scope(ctx, &api)?;
    let id = format!(
        "{:016x}{:016x}",
        getrandom::u64().map_err(|e| e.to_string())?,
        getrandom::u64().map_err(|e| e.to_string())?
    );
    REQUESTS.with_borrow_mut(|rows| -> ResultOf<()> {
        prune(rows);
        if rows
            .iter()
            .any(|r| r.scope == scope && matches!(r.state, State::Pending(_)))
        {
            return Err("Another request is waiting for confirmation".into());
        }
        if rows.len() >= 32 {
            let i = rows
                .iter()
                .position(|r| matches!(r.state, State::Finished(_)))
                .ok_or("Too many pending requests")?;
            rows.remove(i);
        }
        rows.push_back(Request {
            id: id.clone(),
            scope,
            api: api.clone(),
            number,
            started: Instant::now(),
            state: State::Pending(Box::new(write)),
        });
        Ok(())
    })?;
    if let Err(e) = crate::view::inbox::send_to("confirmMcp", json!(id), None) {
        REQUESTS.with_borrow_mut(|rows| rows.retain(|r| r.id != id));
        return Err(e.to_string());
    }
    Ok(
        json!({"repositoryId":api.repo,"number":number,"requestId":id,"status":"pending_confirmation"}),
    )
}

// The WebView cannot supply a payload or an approval. Consume the handle
// before any network work, including failures and cancelled dialogs.
pub(crate) fn confirm(ctx: &Invocation, pane: &PaneId, id: &str) -> ResultOf<Value> {
    let mut request = REQUESTS
        .with_borrow_mut(|rows| {
            prune(rows);
            rows.iter()
                .position(|r| r.id == id && matches!(r.state, State::Pending(_)))
                .and_then(|i| rows.remove(i))
        })
        .ok_or_else(stale)?;
    let State::Pending(write) = request.state else {
        unreachable!()
    };
    let result = (|| {
        let mut ws = Workspace::discover(ctx)?;
        if let Some(checkout) = request.api.checkout_id() {
            ws.select(checkout)?
        }
        let project = ws.project(ctx)?.ok_or_else(stale)?;
        let api = immediate(connect(project))?;
        if scope(ctx, &api)? != request.scope {
            return Err(stale());
        }
        let epoch = Api::review_epoch();
        let result = write.execute(ctx, &api, request.started, request.number);
        // A timeout after sending can still mean Codeup applied the change.
        if Api::review_epoch() != epoch {
            pane.refresh_after_write(&api);
            if let Some(number) = request.number {
                crate::view::mr_changed(&api, number);
            }
        }
        let mut out = result?;
        out["repositoryId"] = json!(api.repo);
        out["requestId"] = json!(id);
        Ok(out)
    })();
    request.started = Instant::now();
    request.state = State::Finished(match &result {
        Ok(value) => value.clone(),
        Err(e) => json!({"status":"error","requestId":id,"error":e,"verifyBeforeRetry":true}),
    });
    REQUESTS.with_borrow_mut(|rows| rows.push_back(request));
    result
}
