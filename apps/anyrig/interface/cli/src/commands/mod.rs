//! One file for each command.

pub(crate) mod config;
pub(crate) mod down;
pub(crate) mod everything;
pub(crate) mod exec;
pub(crate) mod extend;
pub(crate) mod history;
pub(crate) mod last;
pub(crate) mod ps;
pub(crate) mod pull;
pub(crate) mod push;
pub(crate) mod run;
pub(crate) mod samples;
pub(crate) mod serve;
pub(crate) mod ssh;
pub(crate) mod status;
pub(crate) mod tui;
pub(crate) mod types;
pub(crate) mod uninstall;
pub(crate) mod up;
pub(crate) mod update;
pub(crate) mod version;

use anyrig_actions::Providers;
use anyrig_base::home::Home;
use anyrig_config::{CLOCKS, Config, Place};
use anyrig_inventory::{Inventory, Program, view::ProviderView};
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
};

/// What every face shows, from this person's home.
fn inventory() -> Result<Inventory, Refusal> {
    let home = Home::open()?;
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
    };
    let clock = anyrig_providers::clock(home.root());
    let inventory = Inventory::new(home, program, clock, None::<TimeZone>);
    // In a folder that is gone there is no project, and the servers are to be seen all the same.
    Ok(match Place::here() {
        Ok(place) => inventory.in_project(place),
        Err(_) => inventory,
    })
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

/// A damaged note about updates hides nothing else, and `anyrig update` says what is wrong with it.
fn newer(home: &Home) -> Option<String> {
    let state = update::read(home).ok()?;
    Some(state.newer_than(&update::current().ok()?)?.to_string())
}
