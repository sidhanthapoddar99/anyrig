//! What `anyrig serve` does beside the page: it looks after the fleets, the pools and the models.

use std::{sync::Arc, thread, time::Duration};

use anyrig_actions::Engine;
use anyrig_base::home::Home;
use anyrig_fleets::{
    Stops,
    keeper::{Keeper, is_woken},
};
use anyrig_types::cause::Refusal;

use crate::{commands::PROVIDERS, output::Output};

/// Between two looks. A lost server is noticed within it, and a model is asked whether it answers.
const PAUSE: Duration = Duration::from_secs(30);
/// How often it looks whether it should stop.
const TICK: Duration = Duration::from_millis(200);

/// The looking, for as long as this is held.
pub(super) struct Keeping {
    stops: Arc<Stops>,
    thread: Option<thread::JoinHandle<()>>,
}

impl Keeping {
    /// Begins on a thread of its own, because a start takes minutes and the page has to answer meanwhile.
    pub(super) fn begin(home: Home, output: Output) -> Self {
        let stops = Arc::new(Stops::default());
        let told = stops.clone();
        let thread = thread::Builder::new()
            .name("keeping".to_owned())
            .spawn(move || keep(&home, &told, output))
            .ok();
        if thread.is_none() {
            output.note("the fleets, the pools and the models are not looked after, because no thread could begin");
        }
        Self { stops, thread }
    }

    /// Tells it to stop, and waits until every start under way has ended what it started and every door is
    /// closed.
    pub(super) fn end(mut self) {
        self.stops.ask();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }

    pub(super) fn is_at_work(&self) -> bool {
        !self.stops.servers().is_empty()
    }
}

fn keep(home: &Home, stops: &Stops, output: Output) {
    let mut said = String::new();
    let looked = anyrig_actions::run(async {
        let mut keeper = Keeper::default();
        while !stops.is_asked() {
            // Opened anew each time, so that a changed config or a new version of the database counts at once.
            let wrong = match Engine::to_look(PROVIDERS, home.clone()) {
                Ok(engine) => keeper.look(&engine, stops).await,
                Err(why) => vec![why],
            };
            let text: Vec<_> = wrong.into_iter().map(|why| why.message).collect();
            let text = text.join(". ");
            // The same trouble at every look is said once.
            if text != said && !text.is_empty() && !output.json {
                output.note(&text);
            }
            said = text;
            let mut left = PAUSE;
            while !stops.is_asked() && !left.is_zero() && !is_woken() {
                tokio::time::sleep(TICK).await;
                left = left.saturating_sub(TICK);
            }
        }
        keeper.close().await;
        Ok::<_, Refusal>(())
    });
    if let Err(why) = looked {
        output.note(&why.message);
    }
}
