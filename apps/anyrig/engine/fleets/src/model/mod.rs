//! A model that answers on a rented GPU, reached only through anyrig.
//!
//! It is one server with one piece of work on it, a door from a port of this computer to the model's port there,
//! and somebody who asks from time to time whether it still answers. The port on the server is open to the server
//! itself and to nobody else, because a model server has no real lock.

mod doors;
mod http;
mod key;
mod look;
mod metrics;
mod plan;
mod server;
mod start;
mod store;
#[cfg(test)]
mod tests;
mod view;
mod watch;

use anyrig_actions::Engine;
use anyrig_config::Project;
use anyrig_types::{cause::Refusal, id::RecordId, money::Usd, server::Capacity};
use jiff::{SignedDuration, Timestamp};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::kept::{self, Thing};

pub use doors::Doors;
pub use key::the_key;
pub use look::look;
pub use plan::{Plan, PlanView, Wanted, plan};
pub use start::start;
pub use view::{Listed, ModelView, SampleView, Shown, all, listed, one, shown};

/// How long a model may load when nobody says.
pub const READY_WITHIN: SignedDuration = SignedDuration::from_mins(30);
/// How long before the end of a model a screen warns of it.
pub const WARNING: SignedDuration = SignedDuration::from_mins(30);
/// The same before it ends because nobody asks it anything.
pub const IDLE_WARNING: SignedDuration = SignedDuration::from_mins(5);
/// How often its program is started again after it ended.
pub(crate) const MOST_RESTARTS: u32 = 3;
/// After so many questions in a row without an answer it counts as silent.
pub(crate) const MISSES: u32 = 3;

/// A served model with everything that somebody agreed to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Model {
    pub id: RecordId,
    pub name: String,
    /// The server that somebody named for it. That one is never ended with the model.
    pub on: Option<RecordId>,
    /// What its own server is. Nothing with `on`.
    pub rents: Option<Rents>,
    pub runs: Runs,
    /// On the server, and there only on its own 127.0.0.1.
    pub port: u16,
    /// On this computer, also only on 127.0.0.1. Nothing until the first door opened, unless somebody chose it.
    pub here: Option<u16>,
    /// The path that answers 200 when the model is ready.
    pub health: String,
    /// The path with the numbers of vLLM.
    pub metrics: Option<String>,
    /// The names of the variables that hold its secrets. Their values stand nowhere here.
    pub secrets: Vec<String>,
    /// Whether anyrig made a key for it, which is one of those secrets.
    pub has_key: bool,
    /// Its server ends after so many seconds without a request. Nothing for never.
    pub idle_seconds: Option<i64>,
    pub ready_within_seconds: i64,
    pub state: ModelState,
    /// Why it is not answering, or why it ended.
    pub why: Option<String>,
    /// Why its end has not succeeded yet, so that its server may still cost money.
    pub not_ended: Option<String>,
    /// The work on the server, by the ID that its processes carry.
    pub unit: Option<RecordId>,
    /// The first of these works. The server keeps the secrets in its folder, and a new start takes them from
    /// there, because nobody here has them any more.
    pub first_unit: Option<RecordId>,
    pub(crate) docker: Option<server::Docker>,
    /// When the work began, the last time.
    pub begun_at: Option<Timestamp>,
    /// When it last answered.
    pub answered_at: Option<Timestamp>,
    pub misses: u32,
    pub restarts: u32,
    /// Since when nothing asked it anything, as far as its numbers say so without a gap.
    pub quiet_since: Option<Timestamp>,
    /// Its own count of tokens at the last look. A lower one means that it started again.
    pub counter: Option<u64>,
    /// All tokens over its restarts, once it said a number.
    pub tokens: Option<u64>,
    pub created_at: Timestamp,
    pub changed_at: Timestamp,
}

/// The server that is rented for a model.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rents {
    pub description: String,
    pub project: Option<String>,
    pub labels: std::collections::BTreeMap<String, String>,
    pub provider: String,
    /// The account's name in the config, and the login that it stood for.
    pub account: String,
    pub profile: String,
    pub region: String,
    pub server_type: String,
    pub capacity: Capacity,
    pub time: SignedDuration,
    pub price_per_hour: Usd,
    pub max_usd: Option<Usd>,
    pub file: Option<Project>,
    pub folder: Option<String>,
}

/// What serves the model.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Runs {
    /// A container. The digest is written down at the first start, and a restart uses that one.
    Image {
        name: String,
        digest: Option<String>,
        words: Vec<String>,
    },
    /// A program on the server. It has to listen on 127.0.0.1 there.
    Command { words: Vec<String> },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ModelState {
    /// Its server is being started.
    Starting,
    /// Its program runs and has not answered yet.
    Loading,
    Answering,
    /// It answered before, and now it does not.
    Silent,
    Ending,
    Gone,
}

impl ModelState {
    pub const fn word(self) -> &'static str {
        match self {
            Self::Starting => "starting",
            Self::Loading => "loading",
            Self::Answering => "answering",
            Self::Silent => "silent",
            Self::Ending => "ending",
            Self::Gone => "gone",
        }
    }
}

impl Thing for Model {
    const KIND: &'static str = "model";
    const LIST: &'static str = "anyrig models";

    fn id(&self) -> &RecordId {
        &self.id
    }

    fn name(&self) -> &str {
        &self.name
    }

    fn is_open(&self) -> bool {
        self.state != ModelState::Gone
    }

    fn changed_at(&self) -> Timestamp {
        self.changed_at
    }
}

impl Model {
    /// The request key of its server, by which the server is found again after a crash.
    pub(crate) fn server_key(&self) -> String {
        format!("model:{}:1", self.id)
    }

    /// The name of the container, which is a child of Docker and carries the unit's ID for that.
    pub(crate) fn container(unit: &RecordId) -> String {
        format!("anyrig-{unit}")
    }

    pub(crate) fn idle(&self) -> Option<SignedDuration> {
        self.idle_seconds.map(SignedDuration::from_secs)
    }

    /// Writes it as this look leaves it. An end that somebody asked for meanwhile stays.
    pub(crate) fn save(&mut self, engine: &Engine) -> Result<(), Refusal> {
        let now = engine.now();
        engine.store.write(|change| {
            let there: Self = kept::get_in(change, &self.id)?;
            if there.state == ModelState::Ending && self.state != ModelState::Gone {
                self.state = there.state;
                self.why.clone_from(&there.why);
            }
            self.changed_at = now;
            kept::put(change, self)
        })
    }

    /// Its end begins now, because of this.
    pub(crate) fn ends_because(&mut self, engine: &Engine, why: String) -> Result<(), Refusal> {
        self.state = ModelState::Ending;
        self.why = Some(why);
        self.save(engine)
    }
}

/// Writes down that the model ends. The next look ends its server, or only its program on a server that somebody
/// named for it.
pub fn ask_to_end(engine: &Engine, word: &str) -> Result<Model, Refusal> {
    let id = kept::find::<Model>(&engine.store, word)?.id;
    let now = engine.now();
    engine.store.write(|change| {
        let mut model: Model = kept::get_in(change, &id)?;
        if model.state != ModelState::Gone {
            model.state = ModelState::Ending;
            model.why = None;
            model.changed_at = now;
            kept::put(change, &model)?;
        }
        Ok(model)
    })
}
