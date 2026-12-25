//! Fleets, pools and served models for a page.
//!
//! The lists come from the records of this computer, so they are a GET and no provider hears of them. What starts or
//! ends something is one entry in those records. The background service does the work, also when the page is closed.

use std::sync::Arc;

use anyrig_actions::{Engine, jobs::Jobs};
use anyrig_fleets::{fleet, is_meant, model, pool};
use anyrig_types::cause::Refusal;
use axum::{
    Router,
    extract::{Path, State},
    response::Response,
    routing::{get, post},
};
use serde::{Deserialize, Serialize};

use crate::{App, actions::act, answer};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct End {
    /// The ID, because a name may mean another one by then.
    id: String,
    typed: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OfPool {
    name: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct On {
    /// Everything that the person saw and agreed to.
    seen: pool::PlanView,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Off {
    name: String,
    typed: String,
}

type Shared = State<Arc<App>>;

pub(crate) fn looks() -> Router<Arc<App>> {
    Router::new()
        .route(
            "/api/fleets",
            get(|app: Shared| look(app, |engine| fleet::listed(engine, false))),
        )
        .route(
            "/api/fleets/{id}",
            get(|app: Shared, Path(id): Path<String>| {
                look(app, move |engine| fleet::shown(engine, &id))
            }),
        )
        .route("/api/pools", get(|app: Shared| look(app, pool::listed)))
        .route(
            "/api/models",
            get(|app: Shared| look(app, |engine| model::listed(engine, false))),
        )
        .route(
            "/api/models/{id}",
            get(|app: Shared, Path(id): Path<String>| {
                look(app, move |engine| model::shown(engine, &id))
            }),
        )
}

pub(crate) fn changes() -> Router<Arc<App>> {
    Router::new()
        .route(
            "/api/fleets/end",
            post(|app, body| act(app, body, |jobs, it| Ok(end_fleet(jobs, &it)?))),
        )
        .route(
            "/api/models/end",
            post(|app, body| act(app, body, |jobs, it| Ok(end_model(jobs, &it)?))),
        )
        .route(
            "/api/pools/quote",
            post(|app, body| {
                act(app, body, |jobs, it: OfPool| {
                    let (_, _, view) = quote(jobs, &it.name)?;
                    Ok(view)
                })
            }),
        )
        .route(
            "/api/pools/on",
            post(|app, body| act(app, body, |jobs, it| Ok(on(jobs, &it)?))),
        )
        .route(
            "/api/pools/off",
            post(|app, body| act(app, body, |jobs, it| Ok(off(jobs, &it)?))),
        )
}

/// Wakes the background service, which does what now stands in the records.
fn wake(engine: &Engine) {
    (engine.providers().wake)(&engine.home);
}

fn end_fleet(jobs: &Jobs, End { id, typed }: &End) -> Result<fleet::Shown, Refusal> {
    let engine = jobs.to_look()?;
    let its = fleet::one(&engine, id)?;
    is_meant(&its.name, Some(&its.id), typed)?;
    fleet::ask_to_end(&engine, its.id.as_str())?;
    wake(&engine);
    fleet::shown(&engine, its.id.as_str())
}

fn end_model(jobs: &Jobs, End { id, typed }: &End) -> Result<model::Shown, Refusal> {
    let engine = jobs.to_look()?;
    let its = model::one(&engine, id)?;
    is_meant(&its.name, Some(&its.id), typed)?;
    model::ask_to_end(&engine, its.id.as_str())?;
    wake(&engine);
    model::shown(&engine, its.id.as_str())
}

/// What turning it on would mean now. The provider is asked for the price.
fn quote(jobs: &Jobs, name: &str) -> Result<(Engine, pool::Plan, pool::PlanView), Refusal> {
    let engine = jobs.to_start()?;
    let plan = anyrig_actions::run(pool::plan(&engine, name))?;
    let view = pool::PlanView::of(&engine, &plan)?;
    Ok((engine, plan, view))
}

/// Only what the person saw is turned on. A price that rose since then needs a new yes.
fn on(jobs: &Jobs, On { seen }: &On) -> Result<pool::Listed, Refusal> {
    let (engine, plan, now) = quote(jobs, &seen.name)?;
    now.is_as_seen(seen)?;
    pool::turn_on(&engine, &plan)?;
    wake(&engine);
    pool::listed(&engine)
}

fn off(jobs: &Jobs, Off { name, typed }: &Off) -> Result<pool::Listed, Refusal> {
    is_meant(name, None, typed)?;
    let engine = jobs.to_look()?;
    pool::turn_off(&engine, name)?;
    wake(&engine);
    pool::listed(&engine)
}

/// Reads on a thread of its own, so that a slow disk holds up no other answer.
async fn look<T: Serialize + Send + 'static>(
    State(app): Shared,
    work: impl FnOnce(&Engine) -> Result<T, Refusal> + Send + 'static,
) -> Response {
    let jobs = app.jobs();
    let done = tokio::task::spawn_blocking(move || work(&jobs.to_look()?)).await;
    answer(done.unwrap_or_else(|e| Err(Refusal::internal(format!("The answer broke off: {e}")))))
}
