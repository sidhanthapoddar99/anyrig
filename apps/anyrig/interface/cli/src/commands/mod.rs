//! One file for each command.

pub(crate) mod bucket;
pub(crate) mod calls;
pub(crate) mod choose;
pub(crate) mod clean;
pub(crate) mod cli;
pub(crate) mod close;
pub(crate) mod config;
pub(crate) mod cost;
pub(crate) mod credits;
pub(crate) mod down;
pub(crate) mod everything;
pub(crate) mod exec;
pub(crate) mod extend;
pub(crate) mod fleets;
pub(crate) mod forward;
pub(crate) mod history;
pub(crate) mod image;
pub(crate) mod jobs;
pub(crate) mod kept;
pub(crate) mod last;
pub(crate) mod login;
pub(crate) mod models;
mod pooled;
pub(crate) mod pools;
pub(crate) mod prices;
pub(crate) mod ps;
pub(crate) mod pull;
pub(crate) mod push;
pub(crate) mod quotas;
pub(crate) mod regions;
pub(crate) mod registry;
pub(crate) mod report;
pub(crate) mod reserved;
pub(crate) mod run;
pub(crate) mod samples;
pub(crate) mod serve;
pub(crate) mod server;
pub(crate) mod service;
pub(crate) mod snapshot;
pub(crate) mod ssh;
pub(crate) mod status;
pub(crate) mod stop;
pub(crate) mod tui;
pub(crate) mod types;
pub(crate) mod unblock;
pub(crate) mod uninstall;
pub(crate) mod up;
pub(crate) mod update;
pub(crate) mod usage;
pub(crate) mod version;
pub(crate) mod web;

use anyrig_actions::{Engine, Providers};
use anyrig_base::home::Home;
use anyrig_config::{CLOCKS, Config, Place};
use anyrig_fleets::keeper;
use anyrig_inventory::{Inventory, Program, view::ProviderView};
use anyrig_jobs::Jobs;
use anyrig_types::{cause::Refusal, words::Times};
use jiff::tz::TimeZone;

use crate::VERSION;

/// The providers of this program, for the engine, which names none.
pub(crate) const PROVIDERS: Providers = Providers {
    names: anyrig_providers::NAMES,
    title: anyrig_providers::title,
    is_built: anyrig_providers::is_built,
    is_tried: anyrig_providers::is_tried,
    open: anyrig_providers::open,
    policy: anyrig_providers::policy,
    clock: anyrig_providers::clock,
    answer: anyrig_providers::ANSWER,
    wake: |home| {
        // No end of a server depends on it, so a command goes on without it.
        let _ = service::start(home);
    },
};

/// What every face shows, from this person's home.
fn inventory() -> Result<Inventory, Refusal> {
    // In a folder that is gone there is no project, and the servers are to be seen all the same.
    Ok(inventory_of(Home::open()?, Place::here().ok()))
}

fn inventory_of(home: Home, place: Option<Place>) -> Inventory {
    let providers = anyrig_providers::NAMES
        .iter()
        .map(|name| ProviderView {
            name: (*name).to_owned(),
            title: anyrig_providers::title(name).to_owned(),
            built: anyrig_providers::is_built(name),
            tried: anyrig_providers::is_tried(name),
        })
        .collect();
    let program = Program {
        version: VERSION.to_owned(),
        providers,
        newer,
        service: service::view,
        notices: &[anyrig_money::notices, anyrig_usage::notices],
    };
    let clock = anyrig_providers::clock(home.root());
    let inventory = Inventory::new(home, program, clock, None::<TimeZone>);
    match place {
        Some(place) => inventory.in_project(place),
        None => inventory,
    }
}

/// Wakes the background service when a server, a job, a fleet, a pool or a model is open. For the screens, which stay
/// open for long.
fn watch(home: &Home) {
    if let Ok(engine) = Engine::to_look(PROVIDERS, home.clone()) {
        engine.watch();
        Jobs::of(&engine).watch();
        carry_on(&engine);
    }
}

/// Wakes it when a fleet, a pool or a model is open, because it starts and ends their servers. Every command that shows
/// them does that, as `anyrig jobs` does for the jobs, so a service that died comes back.
fn carry_on(engine: &Engine) {
    if keeper::has_work(engine).unwrap_or(true) {
        (engine.providers().wake)(&engine.home);
    }
}

/// How this person wants times to be written. An error in the config is told elsewhere, and they are then written
/// the usual way.
fn times(home: &Home) -> Times {
    let config = Config::read(&home.config(), PROVIDERS.names);
    Times {
        zone: TimeZone::system(),
        twelve_hours: config.is_ok_and(|config| config.tui.clock == CLOCKS[1]),
    }
}

/// The person's config, with the project file that is in force in this folder.
pub(crate) fn config(home: &Home) -> Result<Config, Refusal> {
    let place = Place::here()?;
    Config::read(&home.config(), PROVIDERS.names)?.in_project(Some(&place), PROVIDERS.names)
}

/// The same for a command that only looks. A project file with an error stops no look, and then it narrows nothing.
fn looking_config(home: &Home) -> Result<Config, Refusal> {
    let own = Config::read(&home.config(), PROVIDERS.names)?;
    Ok(config(home).unwrap_or(own))
}

/// A damaged note about updates hides nothing else, and `anyrig update` says what is wrong with it.
fn newer(home: &Home) -> Option<String> {
    let state = update::read(home).ok()?;
    Some(state.newer_than(&update::current().ok()?)?.to_string())
}
