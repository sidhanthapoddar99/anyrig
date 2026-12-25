//! The catalog for a signed-in page, and the prices that the service reads by itself when they are old.

use std::{sync::Arc, time::Duration};

use anyrig_actions::jobs::{JobSearch, PriceSearch, RegionSearch};
use axum::{Router, routing::post};
use tokio::time::{MissedTickBehavior, interval};

use crate::{App, actions::act};

/// How often it looks whether a list has become old. The list's own age decides whether anybody is asked, so a
/// provider whose prices stay for a day is asked once a day, also by a service that was started anew.
const LOOKS: Duration = Duration::from_secs(60 * 60);

/// What asks the providers for their catalog and changes nothing there. It is a POST, because it makes this
/// computer log in at the providers.
pub(crate) fn routes() -> Router<Arc<App>> {
    Router::new()
        .route(
            "/api/regions",
            post(|app, body| {
                act(app, body, |jobs, search: RegionSearch| {
                    Ok(jobs.regions(&search)?)
                })
            }),
        )
        .route(
            "/api/prices",
            post(|app, body| {
                act(app, body, |jobs, search: PriceSearch| {
                    Ok(jobs.prices(&search)?)
                })
            }),
        )
        .route(
            "/api/choose",
            post(|app, body| act(app, body, |jobs, search: JobSearch| jobs.choose(&search))),
        )
}

/// Reads the prices of each account's own region again once they are old, for as long as the service runs.
/// The first time is after one whole pause, so that opening a page never waits for it. A failure stands beside the
/// kept list with its age, where every search shows it, so nothing is said here.
pub(crate) async fn keep_it_new(app: Arc<App>) {
    let mut every = interval(LOOKS);
    every.set_missed_tick_behavior(MissedTickBehavior::Delay);
    every.tick().await;
    loop {
        every.tick().await;
        let jobs = app.jobs.clone();
        let _ = tokio::task::spawn_blocking(move || jobs.refresh_catalog()).await;
    }
}
