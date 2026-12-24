//! The local service: the API under `/api` and the web app that is packed into the program. It answers
//! only on this computer.

mod page;
mod sign_in;

use std::{
    io,
    net::{Ipv4Addr, TcpListener},
    sync::Arc,
    time::Instant,
};

use anyrig_inventory::{Inventory, view::Snapshot};
use anyrig_pages::{PHASES, SECTIONS, Section};
use anyrig_types::{
    answer::{Envelope, Version},
    cause::{Cause, Refusal},
};
use axum::{
    Json, Router,
    extract::{Request, State, rejection::JsonRejection},
    http::{HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{any, get, post},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
pub use sign_in::{HandedOver, SignIn};

/// The page runs only what came with it, talks only to this service, and stands in no other page.
const POLICY: &str = "default-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; frame-ancestors 'none'";

/// What the service answers from.
pub struct App {
    pub version: Version,
    pub inventory: Inventory,
    pub sign_in: Arc<SignIn>,
}

/// `GET /api/pages`: the menu, and what each page is for.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Pages {
    pub sections: &'static [Section],
    /// What each phase of the work is called. The first one is phase 1.
    pub phases: &'static [&'static str],
}

/// The same for everybody, so it is one value.
pub const PAGES: Pages = Pages {
    sections: SECTIONS,
    phases: PHASES,
};

/// `POST /api/sign-in`, with the key from the link.
#[derive(Debug, Deserialize)]
struct Enter {
    key: String,
}

/// What a signed-in page sends as `Authorization: Bearer <token>`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Entered {
    pub token: String,
}

/// `POST /api/settings`. Null takes the setting back to its default.
#[derive(Debug, Deserialize)]
struct Change {
    key: String,
    value: Value,
}

/// Takes the port, on this computer's own address only. Port 0 takes any free one.
pub fn listen(port: u16) -> io::Result<TcpListener> {
    TcpListener::bind((Ipv4Addr::LOCALHOST, port))
}

/// Answers until `stop` is done, and then finishes the answers it has begun, however long the other side
/// takes. The port stays taken for as long as the caller keeps `listener`. Another user who got it while an
/// answer is still open would be sent the token of every open page.
pub async fn run(
    listener: &TcpListener,
    app: App,
    stop: impl Future<Output = ()> + Send + 'static,
) -> io::Result<()> {
    let listener = listener.try_clone()?;
    listener.set_nonblocking(true)?;
    let listener = tokio::net::TcpListener::from_std(listener)?;
    axum::serve(listener, router(Arc::new(app)))
        .with_graceful_shutdown(stop)
        .await
}

fn router(app: Arc<App>) -> Router {
    let signed_in = Router::new()
        .route("/api/snapshot", get(snapshot))
        .route("/api/settings", post(change))
        .layer(middleware::from_fn_with_state(app.clone(), signed_in));
    Router::new()
        .route(
            "/api/version",
            get(|State(app): State<Arc<App>>| async move { answer(Ok(&app.version)) }),
        )
        // The menu says nothing about this person, so a page can draw itself before it is signed in.
        .route("/api/pages", get(|| async { answer(Ok(PAGES)) }))
        .route("/api/sign-in", post(enter))
        .merge(signed_in)
        .route("/api/{*rest}", any(no_such_answer))
        .fallback(page::serve)
        .method_not_allowed_fallback(no_such_answer)
        .layer(middleware::from_fn(guard))
        .with_state(app)
}

/// Lets only a page through that sends the token.
async fn signed_in(State(app): State<Arc<App>>, request: Request, next: Next) -> Response {
    let header = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|header| header.to_str().ok());
    match app.sign_in.check(header) {
        Ok(()) => next.run(request).await,
        // 401 and not 403, so that the page knows that signing in helps.
        Err(refusal) => {
            let mut response = answer::<()>(Err(refusal));
            *response.status_mut() = StatusCode::UNAUTHORIZED;
            response
        }
    }
}

/// What a request sent, or a refusal in the same shape as every other answer.
fn sent<T>(body: Result<Json<T>, JsonRejection>) -> Result<T, Refusal> {
    body.map(|Json(sent)| sent).map_err(|e| {
        Refusal::new(
            Cause::Usage,
            format!("The request could not be read: {}", e.body_text()),
            "Reload the page, so that it speaks as this anyrig does",
        )
    })
}

async fn enter(State(app): State<Arc<App>>, body: Result<Json<Enter>, JsonRejection>) -> Response {
    let entered = sent(body).and_then(|Enter { key }| app.sign_in.enter(&key, Instant::now()));
    answer(entered.map(|token| Entered { token }))
}

async fn snapshot(State(app): State<Arc<App>>) -> Response {
    answer(read(app, Inventory::read).await)
}

/// Answers with everything as it stands after the change, so the page needs no second question.
async fn change(
    State(app): State<Arc<App>>,
    body: Result<Json<Change>, JsonRejection>,
) -> Response {
    let Change { key, value } = match sent(body) {
        Ok(change) => change,
        Err(refusal) => return answer::<()>(Err(refusal)),
    };
    let changed = read(app, move |inventory| -> Result<Snapshot, Refusal> {
        inventory.change(&key, &value)?;
        inventory.read()
    });
    answer(changed.await)
}

/// Reads files and the database on a thread of its own, so a slow disk holds up no other answer.
async fn read<T: Send + 'static>(
    app: Arc<App>,
    work: impl FnOnce(&Inventory) -> Result<T, Refusal> + Send + 'static,
) -> Result<T, Refusal> {
    tokio::task::spawn_blocking(move || work(&app.inventory))
        .await
        .unwrap_or_else(|e| Err(Refusal::internal(format!("The answer broke off: {e}"))))
}

/// Refuses a request that was made under another host's name. A web page anywhere can point a name of its
/// own at 127.0.0.1, and the browser would then let that page read every answer.
async fn guard(request: Request, next: Next) -> Response {
    let host = request
        .headers()
        .get(header::HOST)
        .and_then(|host| host.to_str().ok())
        .unwrap_or_default();
    let name = host.rsplit_once(':').map_or(host, |(name, _)| name);
    if !["127.0.0.1", "localhost"].contains(&name) {
        return answer::<()>(Err(Refusal::new(
            Cause::NotAllowed,
            "This service answers only under this computer's own name",
            "Open it as http://127.0.0.1 with its port",
        )));
    }
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(POLICY),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response
}

async fn no_such_answer(request: Request) -> Response {
    answer::<()>(Err(Refusal::new(
        Cause::NotFound,
        format!("There is nothing at {}", request.uri().path()),
        "Update anyrig if a newer version has it: anyrig update",
    )))
}

fn answer<T: Serialize>(result: Result<T, Refusal>) -> Response {
    let status = match &result {
        Ok(_) => StatusCode::OK,
        Err(refusal) => match refusal.cause {
            Cause::NotFound => StatusCode::NOT_FOUND,
            Cause::NotAllowed => StatusCode::FORBIDDEN,
            Cause::Usage | Cause::Config => StatusCode::BAD_REQUEST,
            _ => StatusCode::INTERNAL_SERVER_ERROR,
        },
    };
    (
        status,
        [(header::CACHE_CONTROL, "no-store")],
        Json(Envelope::new(result)),
    )
        .into_response()
}

#[cfg(test)]
mod tests;
