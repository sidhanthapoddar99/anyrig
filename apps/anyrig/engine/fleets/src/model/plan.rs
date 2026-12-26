//! What a served model would be, what it can cost, and its beginning.

use anyrig_access::free_port;
use anyrig_actions::{Engine, find, start::Rental};
use anyrig_base::{random, secrets, steps};
use anyrig_types::{
    cause::{Cause, Refusal},
    money::Usd,
    server::ServerState,
    words::{cost, span},
};
use jiff::{SignedDuration, Timestamp};
use schemars::JsonSchema;
use serde::Serialize;

use crate::{
    Looked,
    model::{Model, ModelState, READY_WITHIN, Rents, Runs, key},
    table,
};

/// The image of vLLM, the port and the paths. The digest names these very files, whatever the version means later.
const VLLM: &str = "vllm/vllm-openai:v0.36.0@sha256:690e6f539ad5745f0637f6eb0aff180733778e80c3a15fbed66952b131456aa2";
const VLLM_PORT: u16 = 8000;
const VLLM_METRICS: &str = "/metrics";
const HEALTH: &str = "/health";
const DAY: SignedDuration = SignedDuration::from_hours(24);

/// What somebody asks for.
#[derive(Clone, Debug)]
pub struct Wanted {
    /// What to call it. On a server that is there already it is that server's name when nobody says one.
    pub name: Option<String>,
    /// The server to rent, chosen and looked at by the way that every start goes.
    pub looked: Option<Looked>,
    /// A server that is there already, by its name or ID, instead of a new one.
    pub on: Option<String>,
    /// The name of a model that vLLM serves.
    pub vllm: Option<String>,
    pub image: Option<String>,
    /// The command, or the words behind the image or behind vLLM's own.
    pub words: Vec<String>,
    pub port: Option<u16>,
    pub port_here: Option<u16>,
    pub health: Option<String>,
    pub metrics: Option<String>,
    /// The names of variables of this computer.
    pub secrets: Vec<String>,
    pub idle: Option<SignedDuration>,
    pub ready_within: Option<SignedDuration>,
}

/// What it comes to, before anybody agrees.
#[derive(Clone, Debug)]
pub struct Plan {
    pub model: Model,
    /// The server that would be rented for it. Nothing on one that is there already.
    pub server: Option<Rental>,
}

/// A plan for a person or a program to read.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct PlanView {
    /// Always true. Nothing was started.
    pub planned: bool,
    pub name: String,
    pub runs: Runs,
    pub port: u16,
    /// The server that is there already. Nothing when one is rented for it.
    pub on: Option<String>,
    /// The server that would be rented, as a start of its own shows it.
    pub server: Option<Rental>,
    /// The price of a whole day, because a model runs longer than people think.
    pub price_per_day: Option<Usd>,
    /// The most that it can cost until its end.
    pub most: Option<Usd>,
    #[schemars(with = "Option<String>")]
    pub end: Option<Timestamp>,
    /// Seconds without a request after which its server ends.
    pub idle_seconds: Option<i64>,
    pub ready_within_seconds: i64,
    pub secrets: Vec<String>,
}

fn usage(what: impl Into<String>, fix: impl Into<String>) -> Refusal {
    Refusal::new(Cause::Usage, what, fix)
}

/// The values of these variables of this computer. Only the beginning needs them, and they go to the server over
/// ssh's input.
fn secrets_of(names: &[String]) -> Result<Vec<(String, String)>, Refusal> {
    let value = |name: &String| {
        let value = std::env::var(name).ok().filter(|value| !value.is_empty());
        let value = value.ok_or_else(|| {
            usage(
                format!("The secret {name} is not set on this computer"),
                format!("Set the variable {name} first, or leave out --secret {name}"),
            )
        })?;
        // A line break would begin a line of its own in a file of variables.
        if value.contains(['\n', '\r', '\0']) {
            return Err(usage(
                format!("The secret {name} has more than one line"),
                "Give a value of one line",
            ));
        }
        Ok((name.clone(), value))
    };
    names.iter().map(value).collect()
}

/// What runs, on which port, and which paths it answers on.
struct Serves {
    runs: Runs,
    port: u16,
    health: String,
    metrics: Option<String>,
}

fn serves(wanted: &Wanted) -> Result<Serves, Refusal> {
    let words = wanted.words.clone();
    let (runs, port, metrics) = match (&wanted.vllm, &wanted.image) {
        (Some(_), Some(_)) => {
            return Err(usage(
                "--vllm names its own image",
                "Give either --vllm or --container",
            ));
        }
        (Some(model), None) => {
            let named = vec!["--model".to_owned(), model.clone()];
            let port = wanted.port.unwrap_or(VLLM_PORT);
            // Inside the container it has to listen on all addresses. Docker opens it on 127.0.0.1 only.
            let on = vec!["--port".to_owned(), port.to_string()];
            let runs = Runs::Image {
                name: VLLM.to_owned(),
                digest: None,
                words: [named, on, words].concat(),
            };
            (runs, Some(port), Some(VLLM_METRICS.to_owned()))
        }
        (None, Some(image)) => {
            is_fixed(image)?;
            let runs = Runs::Image {
                name: image.clone(),
                digest: None,
                words,
            };
            (runs, wanted.port, None)
        }
        (None, None) if words.first().is_none_or(|word| word.starts_with('-')) => {
            return Err(usage(
                "Nobody said what serves the model",
                "Give --vllm MODEL, or --container IMAGE --port N, or --port N and a command behind two dashes",
            ));
        }
        (None, None) => (Runs::Command { words }, wanted.port, None),
    };
    let port = port.filter(|port| *port > 0).ok_or_else(|| {
        usage(
            "Nobody said on which port the model answers",
            "Give it with --port",
        )
    })?;
    let metrics = wanted.metrics.clone().or(metrics);
    let health = wanted.health.clone().unwrap_or_else(|| HEALTH.to_owned());
    for path in metrics.iter().chain([&health]) {
        let is_plain = path.starts_with('/') && path.chars().all(|c| c.is_ascii_graphic());
        if !is_plain {
            return Err(usage(
                format!("{path} is no path"),
                "Give one such as /health",
            ));
        }
    }
    Ok(Serves {
        runs,
        port,
        health,
        metrics,
    })
}

/// Refuses an image that could be another one tomorrow. Its files run with the person's secrets on a server that they pay.
fn is_fixed(image: &str) -> Result<(), Refusal> {
    if image.starts_with('-') || image.contains(char::is_whitespace) {
        return Err(usage(format!("{image} is no image"), "Give its name"));
    }
    if let Some((_, digest)) = image.split_once('@') {
        let hex = digest.strip_prefix("sha256:").unwrap_or_default();
        if hex.len() == 64 && hex.bytes().all(|one| one.is_ascii_hexdigit()) {
            return Ok(());
        }
        return Err(usage(
            format!("{image} has no whole digest"),
            "Give it as name@sha256: and its 64 letters and digits",
        ));
    }
    // A colon before the last slash belongs to the port of a registry.
    let last = image.rsplit('/').next().unwrap_or(image);
    let version = last.split_once(':').map(|(_, version)| version);
    match version {
        Some(version) if !matches!(version, "" | "latest") => Ok(()),
        _ => Err(usage(
            format!("Nobody can tell which version of {image} would run"),
            "Name a version or a digest of it, such as name:v1.2 or name@sha256:…",
        )),
    }
}

/// Works out what the model would be, and refuses what its start would refuse. It writes nothing.
pub fn plan(engine: &Engine, wanted: &Wanted) -> Result<Plan, Refusal> {
    let serves = serves(wanted)?;
    if wanted.idle.is_some() && serves.metrics.is_none() {
        return Err(usage(
            "Nobody could tell whether this model is quiet, because it has no path with its numbers",
            "Leave out --idle, or name the path with --metrics when it speaks as vLLM does",
        ));
    }
    let is_vllm = wanted.vllm.is_some();
    check_secrets(&wanted.secrets, is_vllm)?;
    secrets_of(&wanted.secrets)?;
    let mut secrets = wanted.secrets.clone();
    if is_vllm {
        secrets.push(key::VARIABLE.to_owned());
    }
    let (name, on, rents) = match (&wanted.on, &wanted.looked) {
        (Some(word), _) => {
            let (name, on) = there(engine, wanted, word)?;
            (name, Some(on), None)
        }
        (None, Some(looked)) => {
            let name = wanted.name.clone();
            let name = name.ok_or_else(|| usage("The model has no name", "Give one"))?;
            (name, None, Some(rents(looked)?))
        }
        (None, None) => return Err(Refusal::internal("Nobody chose a server for the model")),
    };
    if let Some(here) = wanted.port_here {
        // Before anything is paid. The model would run, and nobody could reach it where they expect it.
        free_port(here).map_err(|why| {
            usage(
                why.message,
                "Name another one with --port-here, or leave it out",
            )
        })?;
    }
    let ready_within = wanted.ready_within.unwrap_or(READY_WITHIN);
    let now = engine.now();
    let model = Model {
        id: random::record_id(now)?,
        name,
        on,
        rents,
        runs: serves.runs,
        port: serves.port,
        here: wanted.port_here,
        is_here_chosen: wanted.port_here.is_some(),
        health: serves.health,
        metrics: serves.metrics,
        secrets,
        has_key: is_vllm,
        idle_seconds: wanted.idle.map(|idle| idle.as_secs()),
        ready_within_seconds: ready_within.as_secs(),
        state: ModelState::Starting,
        why: None,
        not_ended: None,
        job: None,
        docker: None,
        begun_at: None,
        answered_at: None,
        misses: 0,
        restarts: 0,
        quiet_since: None,
        counter: None,
        tokens: None,
        created_at: now,
        changed_at: now,
    };
    let server = wanted.looked.as_ref().filter(|_| wanted.on.is_none());
    Ok(Plan {
        model,
        server: server.map(|looked| looked.plan.clone()),
    })
}

fn check_secrets(names: &[String], is_vllm: bool) -> Result<(), Refusal> {
    for name in names {
        let is_name = name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        if !is_name {
            // Whoever gives the value here has it in the history of their shell. The answer does not repeat it.
            return Err(usage(
                "What stands behind --secret is no name of a variable",
                "Give only the name, such as --secret HF_TOKEN. The value comes from this computer's environment",
            ));
        }
        if is_vllm && name == key::VARIABLE {
            return Err(usage(
                format!("anyrig makes the key {name} itself"),
                format!("Leave out --secret {name}"),
            ));
        }
    }
    Ok(())
}

/// The server that somebody named, when it takes work.
fn there(
    engine: &Engine,
    wanted: &Wanted,
    word: &str,
) -> Result<(String, anyrig_types::id::RecordId), Refusal> {
    if wanted.idle.is_some() {
        return Err(usage(
            "A model on a server that was there before never ends that server",
            "Leave out --idle",
        ));
    }
    let record = find::one(engine, word)?.on_record(engine)?;
    let is_up = record
        .server()
        .is_some_and(|server| server.state == ServerState::Proved);
    if !is_up {
        return Err(Refusal::new(
            Cause::NotHealthy,
            format!("Server {word} takes no work now"),
            "See its state: anyrig ps",
        ));
    }
    let name = wanted.name.clone().unwrap_or(record.name);
    Ok((name, record.id))
}

/// The server that would be rented.
fn rents(looked: &Looked) -> Result<Rents, Refusal> {
    let price = looked.plan.first().map(|one| one.price_per_hour);
    Ok(Rents {
        agreed: looked.agreed.clone(),
        first: looked.first.clone(),
        reason: looked.reason.clone(),
        time: looked.time,
        price_per_hour: price.ok_or_else(|| Refusal::internal("A plan has no server"))?,
        most: looked.most()?,
    })
}

/// Writes the model down, with its key when it gets one, and gives all secrets that its program needs.
pub(super) fn begin(
    engine: &Engine,
    plan: &Plan,
) -> Result<(Model, Vec<(String, String)>), Refusal> {
    let mut model = plan.model.clone();
    let now = engine.now();
    (model.created_at, model.changed_at) = (now, now);
    let named = model
        .secrets
        .iter()
        .filter(|name| !model.has_key || *name != key::VARIABLE);
    let mut secrets = secrets_of(&named.cloned().collect::<Vec<_>>())?;
    // The key comes first, so that no record promises one that could not be kept.
    if model.has_key {
        secrets.push((key::VARIABLE.to_owned(), key::make(engine, &model)?));
    }
    if let Err(why) = engine.store.write(|change| table::put(change, &model)) {
        let _ = key::forget(engine, &model);
        return Err(why);
    }
    steps::reached("model.recorded");
    Ok((model, secrets))
}

impl PlanView {
    pub fn of(plan: &Plan, engine: &Engine) -> Self {
        let model = &plan.model;
        let rents = model.rents.as_ref();
        Self {
            planned: true,
            name: model.name.clone(),
            runs: model.runs.hidden(),
            port: model.port,
            on: model.on.as_ref().map(ToString::to_string),
            server: plan.server.clone(),
            price_per_day: rents.and_then(|its| its.price_per_hour.per_hour_for(DAY)),
            most: rents.map(|its| its.most),
            end: rents.and_then(|its| engine.now().checked_add(its.time).ok()),
            idle_seconds: model.idle_seconds,
            ready_within_seconds: model.ready_within_seconds,
            secrets: model.secrets.clone(),
        }
    }

    /// What a person agrees to beside the server, each fact behind its name.
    pub fn lines(&self, engine: &Engine) -> Vec<(&'static str, String)> {
        let mut lines = vec![("Model", self.name.clone()), ("Runs", self.runs.text())];
        if let Some(on) = &self.on {
            lines.push((
                "On",
                format!("server {on}, which stays when the model ends"),
            ));
        }
        let day = self.price_per_day;
        lines.extend(day.map(|its| ("A whole day costs", cost(its))));
        lines.extend(
            self.end
                .map(|end| ("Ends by itself", engine.times().whole(end))),
        );
        lines.extend(self.most.map(|most| ("Most it can cost", cost(most))));
        if self.on.is_none() {
            lines.push((
                "Without requests",
                self.idle_seconds.map_or_else(
                    || "it stays until its end. --idle 1h would end it sooner".to_owned(),
                    |idle| format!("it ends after {}", span(SignedDuration::from_secs(idle))),
                ),
            ));
        }
        let ready = span(SignedDuration::from_secs(self.ready_within_seconds));
        lines.push(("Has to answer in", ready));
        if !self.secrets.is_empty() {
            lines.push(("Secrets", self.secrets.join(", ")));
        }
        // Without somebody who asks the model again and again, nobody knows that it is quiet.
        if self.idle_seconds.is_some() {
            let note = "it ends sooner without requests only while the background service or anyrig models open runs";
            lines.push(("Note", note.to_owned()));
        }
        lines
    }
}

impl Runs {
    /// The same with a mark in the place of each secret, for whoever looks and for a model that is gone.
    pub(super) fn hidden(&self) -> Self {
        let mut its = self.clone();
        let (Self::Image { words, .. } | Self::Command { words }) = &mut its;
        *words = secrets::hide(words);
        its
    }

    /// The program, for people.
    pub fn text(&self) -> String {
        let (first, words) = match self {
            Self::Image { name, words, .. } => (name.as_str(), words),
            Self::Command { words } => ("", words),
        };
        format!("{first} {}", words.join(" ")).trim().to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_secret_is_given_by_its_name_and_the_refusal_never_repeats_a_value() {
        let wrong = check_secrets(&["HF_TOKEN=hf_very_secret".to_owned()], false);
        let wrong = wrong.expect_err("a value is no name");
        assert!(!format!("{wrong:?}").contains("hf_very_secret"));
        assert!(check_secrets(&["HF_TOKEN".to_owned()], true).is_ok());
        assert!(check_secrets(&[key::VARIABLE.to_owned()], true).is_err());
    }

    /// What a name means today may be other files tomorrow, and they get the person's secrets.
    #[test]
    fn an_image_names_its_version_or_its_digest() {
        assert!(is_fixed(VLLM).is_ok());
        for image in ["a/b:v1.2", "registry.example:5000/a/b:1"] {
            assert!(is_fixed(image).is_ok(), "{image}");
        }
        for image in [
            "a/b",
            "a/b:latest",
            "a/b:",
            "registry.example:5000/a/b",
            "a/b@sha256:12",
            "--privileged",
            "a b:1",
        ] {
            assert!(is_fixed(image).is_err(), "{image}");
        }
    }
}
