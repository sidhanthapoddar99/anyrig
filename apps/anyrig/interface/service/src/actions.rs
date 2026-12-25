//! What a signed-in page can bring about: a start, an extension and an end, each after its quote.
//!
//! Everything here is a POST, because a browser sends a GET on its own, for a link or for a picture. The work
//! itself goes to the jobs, so it goes on when the page is closed.

use std::sync::Arc;

use anyrig_actions::{
    form::{Field, Form, Wrong},
    jobs::{Jobs, Search},
};
use anyrig_config::Project;
use anyrig_types::{
    answer::Envelope,
    cause::{Cause, Refusal},
    id::RecordId,
    money::Usd,
};
use axum::{
    Json, Router,
    extract::{Request, State, rejection::JsonRejection},
    http::HeaderMap,
    middleware::Next,
    response::{IntoResponse, Response},
    routing::post,
};
use jiff::Timestamp;
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::{App, answer, respond, sent};

/// The version that a page came with. It sends it with everything that it wants done.
const PAGE_VERSION: &str = "anyrig-page";

/// A refusal like every other one, and the field of the form that has to change.
#[derive(Serialize)]
struct AtField {
    #[serde(flatten)]
    envelope: Envelope<()>,
    #[serde(skip_serializing_if = "Option::is_none")]
    field: Option<Field>,
}

#[derive(Deserialize)]
struct Start {
    key: String,
    form: Form,
    /// The most that the person saw, in millionths of a dollar.
    most: Usd,
    /// The project file that the quote named, as it stood there. Null when there was none.
    project: Option<Project>,
}

/// A question that needs no more words.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Nothing {}

#[derive(Deserialize)]
struct ExtendQuote {
    id: RecordId,
    /// As it was typed, such as `1h`.
    time: String,
}

#[derive(Deserialize)]
struct Extend {
    key: String,
    id: RecordId,
    end: Timestamp,
    most: Usd,
}

#[derive(Deserialize)]
struct EndQuote {
    ids: Vec<RecordId>,
}

#[derive(Deserialize)]
struct End {
    key: String,
    ids: Vec<RecordId>,
    typed: String,
}

#[derive(Deserialize)]
struct OfJob {
    key: String,
}

pub(crate) type Sent<T> = Result<Json<T>, JsonRejection>;

pub(crate) fn routes() -> Router<Arc<App>> {
    Router::new()
        .route(
            "/api/start/quote",
            post(|app, body| act(app, body, |jobs, form: Form| jobs.quote_start(&form))),
        )
        .route(
            "/api/start/offers",
            post(|app, body| act(app, body, |jobs, search: Search| jobs.offers(&search))),
        )
        .route(
            "/api/start",
            post(|app, body| {
                act(app, body, |jobs, start: Start| {
                    jobs.start(&start.key, &start.form, start.most, start.project)
                })
            }),
        )
        .route(
            "/api/extend/quote",
            post(|app, body| {
                act(app, body, |jobs, quote: ExtendQuote| {
                    jobs.quote_extension(&quote.id, &quote.time)
                })
            }),
        )
        .route(
            "/api/extend",
            post(|app, body| {
                act(app, body, |jobs, it: Extend| {
                    Ok(jobs.extend(&it.key, &it.id, it.end, it.most)?)
                })
            }),
        )
        .route(
            "/api/end/quote",
            post(|app, body| {
                act(app, body, |jobs, quote: EndQuote| {
                    Ok(jobs.quote_end(&quote.ids)?)
                })
            }),
        )
        .route(
            "/api/end",
            post(|app, body| {
                act(app, body, |jobs, end: End| {
                    Ok(jobs.end(&end.key, &end.ids, &end.typed)?)
                })
            }),
        )
        .route(
            "/api/jobs/stop",
            post(|app, body| act(app, body, |jobs, job: OfJob| Ok(jobs.stop(&job.key)?))),
        )
        .route(
            "/api/jobs/forget",
            post(|app, body| act(app, body, |jobs, job: OfJob| Ok(jobs.forget(&job.key)?))),
        )
        .merge(looks())
        .merge(crate::kept::routes())
        .merge(crate::money::routes())
        .merge(crate::catalog::routes())
}

/// What asks the providers and changes nothing. It is a POST too, because it makes this computer log in there.
fn looks() -> Router<Arc<App>> {
    Router::new()
        .route(
            "/api/accounts/check",
            post(|app, body| act(app, body, |jobs, _: Nothing| Ok(jobs.accounts()?))),
        )
        .route(
            "/api/own-servers/check",
            post(|app, body| act(app, body, |jobs, _: Nothing| Ok(jobs.own_servers()?))),
        )
        .route(
            "/api/types",
            post(|app, body| act(app, body, |jobs, search: Search| Ok(jobs.types(&search)?))),
        )
        .route(
            "/api/quotas",
            post(|app, body| act(app, body, |jobs, _: Nothing| Ok(jobs.quotas()?))),
        )
        .route(
            "/api/reserved",
            post(|app, body| act(app, body, |jobs, _: Nothing| Ok(jobs.reserved()?))),
        )
        .route(
            "/api/everything",
            post(|app, body| act(app, body, |jobs, _: Nothing| Ok(jobs.everything()?))),
        )
}

/// Does it on a thread of its own, because a quote asks the provider and waits for its answer.
pub(crate) async fn act<T: DeserializeOwned + Send + 'static, R: Serialize + Send + 'static>(
    State(app): State<Arc<App>>,
    body: Sent<T>,
    work: fn(&Jobs, T) -> Result<R, Wrong>,
) -> Response {
    let asked = match sent(body) {
        Ok(asked) => asked,
        Err(refusal) => return answer::<()>(Err(refusal)),
    };
    let jobs = app.jobs.clone();
    let done = tokio::task::spawn_blocking(move || work(&jobs, asked)).await;
    let done = done
        .unwrap_or_else(|e| Err(Refusal::internal(format!("The answer broke off: {e}")).into()));
    match done {
        Ok(result) => answer(Ok(result)),
        Err(Wrong { field, refusal }) => {
            let cause = refusal.cause;
            let envelope = Envelope::new(Err(refusal));
            respond(Some(cause), &AtField { envelope, field })
        }
    }
}

/// Refuses what a page of another version asks for. It may mean something else by the same words, and here that
/// costs money. A program that is no page says nothing about a version.
pub(crate) async fn of_this_version(
    State(app): State<Arc<App>>,
    headers: HeaderMap,
    request: Request,
    next: Next,
) -> Response {
    let ours = &app.version.version;
    match headers.get(PAGE_VERSION) {
        Some(its) if its.as_bytes() != ours.as_bytes() => answer::<()>(Err(Refusal::new(
            Cause::Usage,
            format!("anyrig {ours} runs now, and this page is from another version"),
            "Load the page again",
        )))
        .into_response(),
        _ => next.run(request).await,
    }
}
