//! What an open page sees change. The page asks once, and the answer goes on: a line with everything whenever
//! something changed, and one from time to time so that the page knows that the service is still there.
//!
//! Another anyrig on this computer changes the same home and says nothing to this one, so while a page is
//! open the service looks at the marks of the home's files. That reads none of them.

use std::{
    pin::Pin,
    sync::Arc,
    task::{Context, Poll},
    time::Duration,
};

use anyrig_actions::jobs::Job;
use anyrig_inventory::{Inventory, view::Snapshot};
use anyrig_types::{answer::Envelope, cause::Refusal};
use axum::{
    body::{Body, Bytes},
    extract::State,
    http::header,
    response::{IntoResponse, Response},
};
use futures_core::Stream;
use schemars::JsonSchema;
use serde::Serialize;
use tokio::{
    sync::{mpsc, watch},
    time::sleep,
};

use crate::{App, read};

/// How often the home's files are looked at while a page is open.
const BETWEEN_LOOKS: Duration = Duration::from_millis(250);
/// The longest time without a line. Costs grow meanwhile, and a page that hears nothing for much longer says
/// that it is old.
const BETWEEN_LINES: Duration = Duration::from_secs(5);
/// Several changes in a row become one line.
const GATHER: Duration = Duration::from_millis(50);

/// One line of `GET /api/live`.
#[derive(Serialize, JsonSchema)]
pub struct Live {
    /// The program that answers. A page that came with another one has to be loaded again.
    pub version: String,
    pub snapshot: Snapshot,
    /// What pages asked for and is at work or was finished lately, newest first.
    pub jobs: Vec<Job>,
}

/// Tells every open page that there is something new.
#[derive(Clone)]
pub(crate) struct Pulse(watch::Sender<()>);

impl Pulse {
    pub(crate) fn new() -> Self {
        Self(watch::Sender::new(()))
    }

    pub(crate) fn beat(&self) {
        self.0.send_replace(());
    }

    /// How many pages wait for the next beat.
    pub(crate) fn pages(&self) -> usize {
        self.0.receiver_count()
    }
}

pub(crate) async fn live(State(app): State<Arc<App>>) -> Response {
    let (lines, body) = mpsc::channel(1);
    tokio::spawn(tell(app, lines));
    let headers = [
        (header::CONTENT_TYPE, "application/x-ndjson"),
        (header::CACHE_CONTROL, "no-store"),
    ];
    (headers, Body::from_stream(Lines(body))).into_response()
}

/// Sends a line after each change, until the page goes away or the service stops.
async fn tell(app: Arc<App>, lines: mpsc::Sender<Bytes>) {
    let mut pulse = app.pulse.0.subscribe();
    let mut closing = app.closing.subscribe();
    loop {
        // Before it reads, so a change while it reads makes another line.
        pulse.mark_unchanged();
        if lines.send(line(app.clone()).await).await.is_err() {
            return;
        }
        if *closing.borrow_and_update() {
            return;
        }
        tokio::select! {
            _ = pulse.changed() => sleep(GATHER).await,
            () = sleep(BETWEEN_LINES) => {}
            _ = closing.changed() => return,
            () = lines.closed() => return,
        }
    }
}

async fn line(app: Arc<App>) -> Bytes {
    let snapshot = read(app.clone(), Inventory::read).await;
    let now = snapshot.map(|snapshot| Live {
        version: app.version.version.clone(),
        snapshot,
        jobs: app.jobs.list(),
    });
    let mut line = serde_json::to_vec(&Envelope::new(now)).unwrap_or_else(|e| {
        let refusal = Refusal::internal(format!("The answer could not be written: {e}"));
        serde_json::to_vec(&Envelope::<()>::new(Err(refusal))).unwrap_or_default()
    });
    line.push(b'\n');
    line.into()
}

/// Beats when any anyrig on this computer has changed the home.
pub(crate) async fn watch_the_home(app: Arc<App>) {
    let mut before = None;
    loop {
        sleep(BETWEEN_LOOKS).await;
        if app.pulse.pages() == 0 {
            continue;
        }
        let now = read(app.clone(), |inventory| Ok(inventory.home().mark())).await;
        let now = now.ok();
        if before != now {
            before = now;
            app.pulse.beat();
        }
    }
}

struct Lines(mpsc::Receiver<Bytes>);

impl Stream for Lines {
    type Item = Result<Bytes, std::convert::Infallible>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        self.0.poll_recv(cx).map(|line| line.map(Ok))
    }
}
