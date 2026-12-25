//! The local service: the API under `/api` and the web app that is packed into the program. It answers
//! only on this computer.

mod actions;
mod background;
mod catalog;
mod dates;
mod fleets;
mod kept;
mod live;
mod money;
mod page;
mod sign_in;
mod usage;

use std::{
    io,
    net::{Ipv4Addr, TcpListener},
    sync::Arc,
    time::Instant,
};

use anyrig_actions::{Providers, jobs::Jobs};
use anyrig_config::Place;
use anyrig_inventory::{Inventory, samples::DRAWN, view::Snapshot};
use anyrig_pages::{PHASES, SECTIONS, Section};
use anyrig_types::{
    answer::{Envelope, Version},
    cause::{Cause, Refusal},
    id::RecordId,
};
use axum::{
    Json, Router,
    extract::{Path, Request, State, rejection::JsonRejection},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{any, get, post},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::watch;

pub use live::Live;
pub use sign_in::{HandedOver, SignIn};

use live::Pulse;

/// The page runs only what came with it, talks only to this service, and stands in no other page.
const POLICY: &str = "default-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; frame-ancestors 'none'";

/// What the service answers from.
pub struct App {
    version: Version,
    inventory: Inventory,
    sign_in: Arc<SignIn>,
    jobs: Jobs,
    providers: Providers,
    pulse: Pulse,
    /// True once the service stops, so that no open page holds it up.
    closing: watch::Sender<bool>,
}

impl App {
    pub fn new(
        version: Version,
        inventory: Inventory,
        sign_in: Arc<SignIn>,
        providers: Providers,
        place: Option<Place>,
    ) -> Self {
        let pulse = Pulse::new();
        let beat = pulse.clone();
        Self {
            version,
            jobs: Jobs::new(providers, inventory.home().clone(), place, move || {
                beat.beat()
            }),
            inventory,
            sign_in,
            providers,
            pulse,
            closing: watch::Sender::new(false),
        }
    }

    /// What the pages asked for. Whoever stops the service has to wait for it.
    pub fn jobs(&self) -> Jobs {
        self.jobs.clone()
    }

    /// Who looks at it, for whoever closes a page that nobody looks at.
    pub fn audience(&self) -> Audience {
        Audience(self.pulse.clone())
    }
}

/// The pages that are open in some browser.
pub struct Audience(Pulse);

impl Audience {
    pub fn is_there(&self) -> bool {
        self.0.pages() > 0
    }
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
pub fn listen(port: u16) -> Result<TcpListener, Refusal> {
    TcpListener::bind((Ipv4Addr::LOCALHOST, port)).map_err(|e| {
        let what = match e.kind() {
            io::ErrorKind::AddrInUse => {
                format!("Port {port} is taken. Another program answers there already")
            }
            _ => format!("Port {port} cannot be used: {e}"),
        };
        let fix = "Give another one with --port, or leave --port out for any free one";
        Refusal::new(Cause::Usage, what, fix)
    })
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
    let app = Arc::new(app);
    let watching = tokio::spawn(live::watch_the_home(app.clone()));
    let reading = tokio::spawn(catalog::keep_it_new(app.clone()));
    let dates = tokio::spawn(dates::keep_the_dates(app.clone()));
    let stopped = app.clone();
    let served = axum::serve(listener, router(app))
        .with_graceful_shutdown(async move {
            stop.await;
            stopped.closing.send_replace(true);
        })
        .await;
    watching.abort();
    reading.abort();
    dates.abort();
    served
}

fn router(app: Arc<App>) -> Router {
    let actions = actions::routes()
        .merge(background::routes())
        .merge(usage::routes())
        .route("/api/settings", post(change))
        .merge(fleets::changes())
        .layer(middleware::from_fn_with_state(
            app.clone(),
            actions::of_this_version,
        ));
    let signed_in = Router::new()
        .route("/api/snapshot", get(snapshot))
        .route("/api/runs/{id}/samples", get(samples))
        .route("/api/live", get(live::live))
        .merge(fleets::looks())
        .merge(actions)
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

/// `GET /api/runs/{id}/samples`: what the server did while this command ran on it.
async fn samples(State(app): State<Arc<App>>, Path(id): Path<String>) -> Response {
    let run = id.parse::<RecordId>().map_err(|_| {
        Refusal::new(
            Cause::Usage,
            "This is not the ID of a run",
            "Open the run from the list of runs",
        )
    });
    answer(match run {
        Ok(run) => read(app, move |all| all.samples(Some(&run), Some(DRAWN))).await,
        Err(refusal) => Err(refusal),
    })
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

/// Refuses what no page of this service sends. The token stops all of it too. This stands in front, so that
/// one mistake with the token opens nothing.
async fn guard(request: Request, next: Next) -> Response {
    let is_api = request.uri().path().starts_with("/api/");
    if let Err(refusal) = from_here(request.headers(), is_api) {
        return answer::<()>(Err(refusal));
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

/// A web page anywhere can point a name of its own at 127.0.0.1, and the browser would then let that page read
/// every answer. Another page in the same browser can send a request here as it is, and only cannot read the
/// answer. The browser says so in the headers, and no page can change what it says there.
fn from_here(headers: &HeaderMap, is_api: bool) -> Result<(), Refusal> {
    let text = |name| headers.get(name).map(|value| value.to_str().unwrap_or("?"));
    let host = text("host").unwrap_or_default();
    let name = host.rsplit_once(':').map_or(host, |(name, _)| name);
    if !["127.0.0.1", "localhost"].contains(&name) {
        return Err(Refusal::new(
            Cause::NotAllowed,
            "This service answers only under this computer's own name",
            "Open it as http://127.0.0.1 with its port",
        ));
    }
    if !is_api {
        return Ok(());
    }
    let is_ours = match (text("sec-fetch-site"), text("origin")) {
        // It is none when the person typed the address. Another port of this computer is same-site.
        (Some(site), _) => ["same-origin", "none"].contains(&site),
        (None, Some(origin)) => origin.strip_prefix("http://") == Some(host),
        // No browser.
        (None, None) => true,
    };
    if is_ours {
        return Ok(());
    }
    Err(Refusal::new(
        Cause::NotAllowed,
        "Another web page sent this request",
        "Use the page of this service itself",
    ))
}

async fn no_such_answer(request: Request) -> Response {
    answer::<()>(Err(Refusal::new(
        Cause::NotFound,
        format!("There is nothing at {}", request.uri().path()),
        "Update anyrig if a newer version has it: anyrig update",
    )))
}

fn answer<T: Serialize>(result: Result<T, Refusal>) -> Response {
    let cause = result.as_ref().err().map(|refusal| refusal.cause);
    respond(cause, &Envelope::new(result))
}

/// Sends it with the status that goes with this cause, or as an answer that went well.
fn respond(cause: Option<Cause>, body: &impl Serialize) -> Response {
    let status = match cause {
        None => StatusCode::OK,
        Some(Cause::NotFound) => StatusCode::NOT_FOUND,
        Some(Cause::NotAllowed) => StatusCode::FORBIDDEN,
        Some(Cause::Usage | Cause::Config | Cause::Project) => StatusCode::BAD_REQUEST,
        Some(Cause::Busy | Cause::KeyTaken | Cause::CapReached | Cause::NoCap | Cause::NotOurs) => {
            StatusCode::CONFLICT
        }
        Some(_) => StatusCode::INTERNAL_SERVER_ERROR,
    };
    (status, [(header::CACHE_CONTROL, "no-store")], Json(body)).into_response()
}

#[cfg(test)]
mod tests;
