//! The background jobs for a page: a list, one of them with the end of its output, and stopping one. Carrying them on
//! is the work of the background service (`anyrig-watch`), also while no page is open.

use std::sync::Arc;

use anyrig_actions::Engine;
use anyrig_base::stop::Asked;
use anyrig_jobs::{JobList, JobShown, Jobs, Tail, Tending};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
};
use axum::{
    Json, Router, extract::State, extract::rejection::JsonRejection, response::Response,
    routing::post,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::{App, answer, sent};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct List {
    /// Also those that are over.
    all: bool,
    /// Ask the servers first. Otherwise it says what is known here.
    asks: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct One {
    id: RecordId,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Output {
    id: RecordId,
    errors: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Stop {
    id: RecordId,
    /// What the person typed: the last four letters of the ID. A click alone stops nothing.
    typed: String,
}

pub(crate) fn routes() -> Router<Arc<App>> {
    Router::new()
        .route("/api/background", post(|app, body| act(app, body, list)))
        .route(
            "/api/background/show",
            post(|app, body| act(app, body, show)),
        )
        .route(
            "/api/background/output",
            post(|app, body| act(app, body, output)),
        )
        .route(
            "/api/background/stop",
            post(|app, body| act(app, body, stop)),
        )
}

fn list(jobs: &Jobs<'_>, list: List) -> Result<JobList, Refusal> {
    if list.asks {
        anyrig_actions::run(jobs.tend_all(Tending::default(), &Asked::default()))?;
    }
    jobs.view(!list.all)
}

fn show(jobs: &Jobs<'_>, one: One) -> Result<JobShown, Refusal> {
    jobs.show(&one.id)
}

fn output(jobs: &Jobs<'_>, its: Output) -> Result<Tail, Refusal> {
    jobs.tail(&its.id, its.errors)
}

fn stop(jobs: &Jobs<'_>, stop: Stop) -> Result<JobShown, Refusal> {
    let id = stop.id.as_str();
    let last = id.get(id.len().saturating_sub(4)..).unwrap_or(id);
    if !stop.typed.trim().eq_ignore_ascii_case(last) {
        return Err(Refusal::new(
            Cause::Usage,
            format!("What was typed is not {last}, so the job goes on"),
            format!("Type {last} to stop it"),
        ));
    }
    anyrig_actions::run(jobs.stop(&stop.id, &Asked::default()))?;
    jobs.show(&stop.id)
}

/// Does it on a thread of its own, because a look waits for a server.
async fn act<T: DeserializeOwned + Send + 'static, R: Serialize + Send + 'static>(
    State(app): State<Arc<App>>,
    body: Result<Json<T>, JsonRejection>,
    work: fn(&Jobs<'_>, T) -> Result<R, Refusal>,
) -> Response {
    let asked = match sent(body) {
        Ok(asked) => asked,
        Err(refusal) => return answer::<()>(Err(refusal)),
    };
    let (providers, home) = (app.providers, app.inventory.home().clone());
    // The engine is opened anew for each answer, because a database connection belongs to one thread.
    let work = move || work(&Jobs::of(&Engine::to_look(providers, home)?), asked);
    let done = tokio::task::spawn_blocking(work).await;
    answer(done.unwrap_or_else(|e| Err(Refusal::internal(format!("The answer broke off: {e}")))))
}
