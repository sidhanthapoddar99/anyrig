//! What a signed-in page can do about buckets, snapshots, images and registries. The list itself is a part of what
//! every page gets.

use std::sync::Arc;

use anyrig_actions::jobs::{KeptAct, KeptSeen};
use axum::{Router, routing::post};
use serde::Deserialize;

use crate::{App, actions::act};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Do {
    key: String,
    act: KeptAct,
    /// What the quote said.
    seen: KeptSeen,
    /// The whole name, for a deletion.
    #[serde(default)]
    typed: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Nothing {}

pub(crate) fn routes() -> Router<Arc<App>> {
    Router::new()
        .route(
            "/api/kept/quote",
            post(|app, body| act(app, body, |jobs, act: KeptAct| Ok(jobs.quote_kept(&act)?))),
        )
        .route(
            "/api/kept",
            post(|app, body| {
                act(app, body, |jobs, it: Do| {
                    Ok(jobs.kept(&it.key, &it.act, &it.seen, &it.typed)?)
                })
            }),
        )
        .route(
            "/api/registries",
            post(|app, body| act(app, body, |jobs, _: Nothing| Ok(jobs.registries()?))),
        )
}
