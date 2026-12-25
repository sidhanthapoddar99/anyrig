//! What a signed-in page asks and changes about money. Each question may go to a provider, so it is a POST, and
//! each change needs the token like every other one.

use std::sync::Arc;

use anyrig_actions::jobs::{BillSearch, CreditSearch, ReportSearch};
use anyrig_money::NewCredit;
use anyrig_usage::hours_seen;
use axum::{Router, routing::post};
use serde::Deserialize;

use crate::{
    App,
    actions::{Nothing, act},
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OfCredit {
    id: String,
}

pub(crate) fn routes() -> Router<Arc<App>> {
    Router::new()
        .route(
            "/api/bill",
            post(|app, body| act(app, body, |jobs, its: BillSearch| Ok(jobs.bills(&its)?))),
        )
        .route(
            "/api/still-billing",
            post(|app, body| act(app, body, |jobs, _: Nothing| Ok(jobs.still_billing()?))),
        )
        .route(
            "/api/credits/read",
            post(|app, body| act(app, body, |jobs, its: CreditSearch| Ok(jobs.credits(its)?))),
        )
        .route(
            "/api/credits/add",
            post(|app, body| {
                act(app, body, |jobs, new: NewCredit| {
                    Ok(jobs.enter_credit(&new)?)
                })
            }),
        )
        .route(
            "/api/credits/remove",
            post(|app, body| {
                act(app, body, |jobs, credit: OfCredit| {
                    Ok(jobs.forget_credit(&credit.id)?)
                })
            }),
        )
        .route(
            "/api/report",
            post(|app, body| {
                act(app, body, |jobs, its: ReportSearch| {
                    Ok(jobs.report(&its, hours_seen)?)
                })
            }),
        )
        .route(
            "/api/report/file",
            post(|app, body| {
                act(app, body, |jobs, its: ReportSearch| {
                    Ok(jobs.report_file(&its, hours_seen)?)
                })
            }),
        )
}
