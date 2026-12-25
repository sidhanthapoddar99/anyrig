//! What this computer keeps going: fleets, pools and served models.
//!
//! The lists come from its own records, so they are a GET and no provider hears of them. What starts or ends
//! something is one entry in those records. The keeper of this program then does the work, also when the page
//! is closed.

use std::sync::Arc;

use anyrig_actions::{Engine, jobs::Jobs};
use anyrig_fleets::{fleet, is_meant, keeper, model, pool};
use anyrig_types::cause::Refusal;
use axum::{
    Json, Router,
    extract::{Path, State, rejection::JsonRejection},
    response::Response,
    routing::{get, post},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::{App, answer, sent};

#[derive(Deserialize)]
struct End {
    /// The ID, because a name may mean another one by then.
    id: String,
    typed: String,
}

#[derive(Deserialize)]
struct OfPool {
    name: String,
}

#[derive(Deserialize)]
struct On {
    /// Everything that the person saw and agreed to.
    seen: pool::PlanView,
}

#[derive(Deserialize)]
struct Off {
    name: String,
    typed: String,
}

type Sent<T> = Result<Json<T>, JsonRejection>;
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
            post(|app: Shared, body| act(app, body, end_fleet)),
        )
        .route(
            "/api/models/end",
            post(|app: Shared, body| act(app, body, end_model)),
        )
        .route(
            "/api/pools/quote",
            post(|app: Shared, body| {
                act(app, body, |jobs, OfPool { name }| {
                    quote(jobs, &name).map(|(_, view)| view)
                })
            }),
        )
        .route(
            "/api/pools/on",
            post(|app: Shared, body| act(app, body, on)),
        )
        .route(
            "/api/pools/off",
            post(|app: Shared, body| act(app, body, off)),
        )
}

fn end_fleet(jobs: &Jobs, End { id, typed }: End) -> Result<fleet::Shown, Refusal> {
    let engine = jobs.to_look()?;
    let its = fleet::one(&engine, &id)?;
    is_meant(&its.name, Some(&its.id), &typed)?;
    fleet::ask_to_end(&engine, its.id.as_str())?;
    keeper::wake();
    fleet::shown(&engine, its.id.as_str())
}

fn end_model(jobs: &Jobs, End { id, typed }: End) -> Result<model::Shown, Refusal> {
    let engine = jobs.to_look()?;
    let its = model::one(&engine, &id)?;
    is_meant(&its.name, Some(&its.id), &typed)?;
    model::ask_to_end(&engine, its.id.as_str())?;
    keeper::wake();
    model::shown(&engine, its.id.as_str())
}

/// What turning it on would mean now. The provider is asked for the price.
fn quote(jobs: &Jobs, name: &str) -> Result<(pool::Pool, pool::PlanView), Refusal> {
    let engine = jobs.to_start()?;
    let pool = anyrig_actions::run(pool::plan(&engine, name))?;
    let view = pool::PlanView::of(&pool)?;
    Ok((pool, view))
}

/// Only what the person saw is turned on. A price that rose since then needs a new yes.
fn on(jobs: &Jobs, On { seen }: On) -> Result<pool::Listed, Refusal> {
    let (pool, now) = quote(jobs, &seen.name)?;
    now.is_as_seen(&seen)?;
    let engine = jobs.to_look()?;
    pool::turn_on(&engine, &pool)?;
    keeper::wake();
    pool::listed(&engine)
}

fn off(jobs: &Jobs, Off { name, typed }: Off) -> Result<pool::Listed, Refusal> {
    is_meant(&name, None, &typed)?;
    let engine = jobs.to_look()?;
    pool::turn_off(&engine, &name)?;
    keeper::wake();
    pool::listed(&engine)
}

/// Reads on a thread of its own, so that a slow disk holds up no other answer.
async fn look<T: Serialize + Send + 'static>(
    State(app): Shared,
    work: impl FnOnce(&Engine) -> Result<T, Refusal> + Send + 'static,
) -> Response {
    let jobs = app.jobs();
    done(move || work(&jobs.to_look()?)).await
}

async fn act<T: DeserializeOwned + Send + 'static, R: Serialize + Send + 'static>(
    State(app): Shared,
    body: Sent<T>,
    work: fn(&Jobs, T) -> Result<R, Refusal>,
) -> Response {
    match sent(body) {
        Err(refusal) => answer::<()>(Err(refusal)),
        Ok(asked) => {
            let jobs = app.jobs();
            done(move || work(&jobs, asked)).await
        }
    }
}

async fn done<T: Serialize + Send + 'static>(
    work: impl FnOnce() -> Result<T, Refusal> + Send + 'static,
) -> Response {
    let done = tokio::task::spawn_blocking(work).await;
    answer(done.unwrap_or_else(|e| Err(Refusal::internal(format!("The answer broke off: {e}")))))
}
