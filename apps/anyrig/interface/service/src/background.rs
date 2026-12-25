//! The background jobs for a page: a list, one of them with the end of its output, and stopping one.
//!
//! While the service runs it also looks at the open jobs by itself, so their output and their files come here, and
//! what a person agreed to at the start follows, without a page or a terminal being open.

use std::{path::PathBuf, sync::Arc, time::Duration};

use anyrig_actions::Providers;
use anyrig_base::{home::Home, stop::Asked};
use anyrig_jobs::{JobList, JobShown, Jobs, Tail, Tending, Ways};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
};
use axum::{
    Json, Router, extract::State, extract::rejection::JsonRejection, response::Response,
    routing::post,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use tokio::time::sleep;

use crate::{App, answer, sent};

/// How often the service looks at the open jobs.
const BETWEEN: Duration = Duration::from_secs(30);

/// How the jobs of this home are opened. Each answer opens them anew, because a database connection belongs to
/// one thread.
#[derive(Clone)]
pub(crate) struct Background {
    ways: Ways,
    home: Home,
}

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

impl Background {
    pub(crate) fn new(providers: Providers, home: Home) -> Self {
        let ways = Ways {
            names: providers.names,
            open: providers.open,
            clock: providers.clock,
        };
        Self { ways, home }
    }

    fn open(&self) -> Result<Jobs, Refusal> {
        Jobs::open(self.ways, self.home.clone())
    }

    fn database(&self) -> PathBuf {
        self.home.database()
    }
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

fn list(jobs: &Jobs, list: List) -> Result<JobList, Refusal> {
    if list.asks {
        anyrig_actions::run(jobs.tend_all(Tending::default(), &Asked::default()))?;
    }
    jobs.view(!list.all)
}

fn show(jobs: &Jobs, one: One) -> Result<JobShown, Refusal> {
    jobs.show(&one.id)
}

fn output(jobs: &Jobs, its: Output) -> Result<Tail, Refusal> {
    jobs.tail(&its.id, its.errors)
}

fn stop(jobs: &Jobs, stop: Stop) -> Result<JobShown, Refusal> {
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
    work: fn(&Jobs, T) -> Result<R, Refusal>,
) -> Response {
    let asked = match sent(body) {
        Ok(asked) => asked,
        Err(refusal) => return answer::<()>(Err(refusal)),
    };
    let background = app.background.clone();
    let done = tokio::task::spawn_blocking(move || work(&background.open()?, asked)).await;
    answer(done.unwrap_or_else(|e| Err(Refusal::internal(format!("The answer broke off: {e}")))))
}

/// Looks at the open jobs again and again until the service stops. A refusal stands beside its job, where a page
/// and `anyrig jobs` show it.
pub(crate) async fn watch(app: Arc<App>) {
    let asked = Arc::new(Asked::default());
    let _told = Told(asked.clone());
    loop {
        sleep(BETWEEN).await;
        let (background, asked) = (app.background.clone(), asked.clone());
        // A home that has no records yet has no job, and looking must not make it one.
        if !background.database().exists() {
            continue;
        }
        let looked = tokio::task::spawn_blocking(move || {
            let jobs = background.open()?;
            let looked = anyrig_actions::run(jobs.tend_all(Tending::default(), &asked))?;
            Ok::<_, Refusal>(!looked.is_empty())
        });
        if let Ok(Ok(true)) = looked.await {
            app.pulse.beat();
        }
    }
}

/// Tells a look that is under way to stop, once the service does.
struct Told(Arc<Asked>);

impl Drop for Told {
    fn drop(&mut self) {
        self.0.ask();
    }
}
