//! How busy the servers are, for a page, and the watcher that looks at them while the service runs.

use std::sync::Arc;

use anyrig_types::id::RecordId;
use anyrig_usage::{Asked, ask, watch};
use axum::{
    Json, Router,
    extract::{State, rejection::JsonRejection},
    response::Response,
    routing::post,
};
use serde::Deserialize;
use tokio::time::sleep;

use crate::{App, answer, read, sent};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OfServers {
    /// Only this one. Every open server without it.
    server: Option<RecordId>,
    /// Look at them now.
    #[serde(default)]
    look: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OfRun {
    run: RecordId,
    /// Ask the provider for today's prices.
    #[serde(default)]
    look: bool,
}

/// Both are a POST although they change nothing a person made, because a look opens a connection and a price is
/// asked of a provider. No other page can make anyrig do that.
pub(crate) fn routes() -> Router<Arc<App>> {
    Router::new()
        .route("/api/usage", post(of_servers))
        .route("/api/usage/run", post(of_run))
}

async fn of_servers(
    State(app): State<Arc<App>>,
    body: Result<Json<OfServers>, JsonRejection>,
) -> Response {
    let OfServers { server, look } = match sent(body) {
        Ok(asked) => asked,
        Err(refusal) => return answer::<()>(Err(refusal)),
    };
    let providers = app.providers;
    let asked = Asked {
        server,
        ..Asked::default()
    };
    let work = move |inventory: &_| ask::servers(providers, inventory, &asked, look);
    answer(read(app, work).await)
}

async fn of_run(State(app): State<Arc<App>>, body: Result<Json<OfRun>, JsonRejection>) -> Response {
    let OfRun { run, look } = match sent(body) {
        Ok(asked) => asked,
        Err(refusal) => return answer::<()>(Err(refusal)),
    };
    let providers = app.providers;
    let used = read(app, move |inventory| {
        ask::run(providers, inventory.home(), &run, look)
    });
    answer(used.await)
}

/// Goes round the servers once a minute. The first round comes a minute after the start, so a service that
/// somebody opens for a moment connects to nothing.
///
/// A round that goes wrong is no reason to stop, and `anyrig usage` tells what is wrong. It changes nothing
/// that an end depends on, so it may be cut off at any moment.
pub(crate) async fn watch_the_servers(app: Arc<App>) {
    loop {
        sleep(watch::EVERY).await;
        let providers = app.providers;
        let round = read(app.clone(), move |inventory| {
            watch::round(providers, inventory.home())
        });
        let _ = round.await;
    }
}
