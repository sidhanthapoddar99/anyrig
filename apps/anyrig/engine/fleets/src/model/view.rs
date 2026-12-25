//! What there is to see of a served model.

use std::path::PathBuf;

use anyrig_actions::Engine;
use anyrig_base::files;
use anyrig_store::Shared;
use anyrig_types::{cause::Refusal, id::RecordId, money::Usd, server::ServerState};
use jiff::{SignedDuration, Timestamp};
use schemars::JsonSchema;
use serde::Serialize;

use crate::{
    kept,
    model::{IDLE_WARNING, Model, ModelState, Runs, WARNING, doors, key, look::server_of, store},
    money,
};

const HOUR: SignedDuration = SignedDuration::from_hours(1);
const DAY: SignedDuration = SignedDuration::from_hours(24);
/// Fewer tokens give a price that says nothing.
const LEAST_TOKENS: u64 = 1000;

#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
pub struct ModelView {
    pub id: RecordId,
    pub name: String,
    pub state: ModelState,
    /// Why it does not answer, or why it ended. While it loads, the last line that it printed.
    pub why: Option<String>,
    pub server: Option<RecordId>,
    pub server_name: Option<String>,
    /// Whether the server was there before, so that it stays when the model ends.
    pub on_existing_server: bool,
    pub provider: Option<String>,
    pub region: Option<String>,
    pub server_type: Option<String>,
    pub runs: Runs,
    /// Where a program of this computer reaches it, such as http://127.0.0.1:41234/v1. Nothing before its first
    /// answer.
    pub address: Option<String>,
    /// Whether that address leads to it now.
    pub is_reachable: bool,
    /// The file with its key. The key itself is in no answer.
    pub key_file: Option<PathBuf>,
    /// The names of its secrets.
    pub secrets: Vec<String>,
    #[schemars(with = "Option<String>")]
    pub answered_at: Option<Timestamp>,
    pub restarts: u32,
    /// The numbers of the last minute that it said some. What it did not say is nothing, and never 0.
    pub now: Option<SampleView>,
    /// All tokens since it began.
    pub tokens: Option<u64>,
    /// Of its server since it began. Nothing for a server that was there before, or when it cannot be told.
    pub cost_so_far: Option<Usd>,
    pub price_per_hour: Option<Usd>,
    pub price_per_day: Option<Usd>,
    /// Dollars for a million tokens so far, prompts and answers together.
    pub price_per_million_tokens: Option<Usd>,
    /// When its server ends by itself.
    #[schemars(with = "Option<String>")]
    pub end: Option<Timestamp>,
    /// Seconds without a request after which its server ends sooner.
    pub idle_seconds: Option<i64>,
    /// When that would be, if nobody asks it anything until then.
    #[schemars(with = "Option<String>")]
    pub idle_end: Option<Timestamp>,
    /// What a person should know now, such as that it ends within the half hour.
    pub warnings: Vec<String>,
    /// The file with the last part of what it printed, once it was brought here.
    pub output_file: Option<PathBuf>,
    /// The last hour, one row a minute. Only the answer for one model has them.
    pub samples: Vec<SampleView>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, JsonSchema)]
pub struct SampleView {
    #[schemars(with = "String")]
    pub at: Timestamp,
    /// Requests that it answered at that moment, and that waited.
    pub running: Option<f64>,
    pub waiting: Option<f64>,
    /// How full its memory for requests was. 1 is full.
    pub cache: Option<f64>,
    /// Counted since its program began the last time.
    pub prompt_tokens: Option<f64>,
    pub generation_tokens: Option<f64>,
}

/// The models, or only the open ones, newest first. One that cannot be read is named in the refusals.
pub fn all(engine: &Engine, only_open: bool) -> Result<(Vec<ModelView>, Vec<Refusal>), Refusal> {
    let (models, unread) = kept::list::<Model>(&engine.store, only_open)?;
    let mut wrong: Vec<_> = unread.iter().map(|one| one.refusal("model")).collect();
    let mut views = Vec::new();
    for model in models.iter().rev() {
        match view(engine, model) {
            Ok(mut view) => {
                view.samples.clear();
                views.push(view);
            }
            Err(why) => wrong.push(why),
        }
    }
    Ok((views, wrong))
}

/// The one that this name or ID means.
pub fn one(engine: &Engine, word: &str) -> Result<ModelView, Refusal> {
    view(engine, &kept::find(&engine.store, word)?)
}

fn view(engine: &Engine, model: &Model) -> Result<ModelView, Refusal> {
    let record = server_of(engine, model)?;
    let server = record.as_ref().and_then(|record| record.server());
    let is_ours = model.on.is_none();
    let price = server.map(|server| server.price_per_hour);
    let price = price.or(model.rents.as_ref().map(|its| its.price_per_hour));
    let price = price.filter(|_| is_ours);
    let cost = if is_ours && server.is_some() {
        cost(engine, model)?
    } else {
        None
    };
    let now = engine.now();
    let end = server.and_then(|server| server.proved_end);
    let end = end.filter(|_| model.state != ModelState::Gone);
    let idle_end = model
        .idle()
        .zip(model.quiet_since)
        .and_then(|(idle, since)| since.checked_add(idle).ok());
    let is_up = matches!(model.state, ModelState::Answering | ModelState::Silent);
    let here = model.here.filter(|_| is_up);
    let output = engine.home.model(&model.id).join("output");
    let is_key_there = model.has_key && model.state != ModelState::Gone;
    let samples = store::samples(engine, &model.id, HOUR)?;
    let mut view = ModelView {
        id: model.id.clone(),
        name: model.name.clone(),
        state: model.state,
        why: kept::both(model.why.as_ref(), model.not_ended.as_ref()),
        server: record.as_ref().map(|record| record.id.clone()),
        server_name: record.as_ref().map(|record| record.name.clone()),
        on_existing_server: !is_ours,
        provider: record
            .as_ref()
            .map(|record| record.account.provider.clone()),
        region: server.map(|server| server.region.clone()),
        server_type: server.map(|server| server.server_type.clone()),
        runs: model.runs.clone(),
        address: here.map(|port| format!("http://127.0.0.1:{port}/v1")),
        is_reachable: here.is_some_and(doors::answers),
        key_file: is_key_there.then(|| key::path(engine, model)),
        secrets: model.secrets.clone(),
        answered_at: model.answered_at,
        restarts: model.restarts,
        now: samples.last().copied().filter(|_| is_up),
        tokens: model.tokens,
        cost_so_far: cost,
        price_per_hour: price,
        price_per_day: price.and_then(|price| price.per_hour_for(DAY)),
        price_per_million_tokens: cost.zip(model.tokens).and_then(per_million),
        end,
        idle_seconds: model.idle_seconds,
        idle_end: idle_end.filter(|_| is_up),
        warnings: Vec::new(),
        output_file: files::read_private(&output)?.map(|_| output),
        samples,
    };
    let is_open = matches!(server.map(|server| server.state), Some(ServerState::Proved));
    if is_open {
        view.warn(engine, now);
    }
    Ok(view)
}

fn cost(engine: &Engine, model: &Model) -> Result<Option<Usd>, Refusal> {
    let shared = Shared {
        whose: format!("model {}", model.name),
        keys: model.server_key(),
        // It limits nothing here. The one server has the limit of its own start.
        most: Usd::from_micros(u64::MAX),
        since: Some(model.created_at),
    };
    let sum = money::sum(engine, &shared)?;
    Ok((!sum.is_unsure).then_some(sum.used))
}

fn per_million((cost, tokens): (Usd, u64)) -> Option<Usd> {
    if tokens < LEAST_TOKENS {
        return None;
    }
    let micros = u128::from(cost.micros()) * 1_000_000 / u128::from(tokens);
    u64::try_from(micros).ok().map(Usd::from_micros)
}

impl ModelView {
    fn warn(&mut self, engine: &Engine, now: Timestamp) {
        let is_soon = |at: Timestamp, within| at > now && at.duration_since(now) <= within;
        let times = engine.times();
        if let Some(end) = self.end.filter(|end| is_soon(*end, WARNING)) {
            let server = self.server.as_ref().map(ToString::to_string);
            self.warnings.push(format!(
                "Its server ends at {}. To keep it longer: anyrig extend {}",
                times.clock(end),
                server.unwrap_or_default()
            ));
        }
        if let Some(end) = self.idle_end.filter(|end| is_soon(*end, IDLE_WARNING)) {
            self.warnings.push(format!(
                "Nobody asks it anything, so it ends at {}. Any request keeps it",
                times.clock(end)
            ));
        }
    }

    /// Such as "2 now, 1 waits".
    pub fn requests(&self) -> String {
        let Some(now) = &self.now else {
            return "not known".to_owned();
        };
        match (now.running, now.waiting) {
            (Some(running), Some(waiting)) => format!("{running:.0} now, {waiting:.0} wait"),
            _ => "not known".to_owned(),
        }
    }
}

/// The served models of this computer, as every screen and every program gets them.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Listed {
    #[schemars(with = "String")]
    pub read_at: Timestamp,
    pub models: Vec<ModelView>,
    /// The ones that cannot be read. Their servers still end by themselves.
    pub problems: Vec<Refusal>,
}

/// The open ones, or all of them, newest first.
pub fn listed(engine: &Engine, only_open: bool) -> Result<Listed, Refusal> {
    let (models, problems) = all(engine, only_open)?;
    Ok(Listed {
        read_at: engine.now(),
        models,
        problems,
    })
}

/// One model.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Shown {
    #[schemars(with = "String")]
    pub read_at: Timestamp,
    pub model: ModelView,
}

/// The one that this name or ID means.
pub fn shown(engine: &Engine, word: &str) -> Result<Shown, Refusal> {
    Ok(Shown {
        read_at: engine.now(),
        model: one(engine, word)?,
    })
}
