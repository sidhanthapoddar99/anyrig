//! One file for each command.

pub(crate) mod config;
pub(crate) mod down;
pub(crate) mod exec;
pub(crate) mod extend;
pub(crate) mod history;
pub(crate) mod last;
pub(crate) mod ps;
pub(crate) mod pull;
pub(crate) mod push;
pub(crate) mod serve;
pub(crate) mod ssh;
pub(crate) mod status;
pub(crate) mod tui;
pub(crate) mod uninstall;
pub(crate) mod up;
pub(crate) mod update;
pub(crate) mod version;

use anyrig_actions::Providers;
use anyrig_base::home::Home;
use anyrig_inventory::{Inventory, Program, view::ProviderView};
use anyrig_types::cause::Refusal;
use jiff::tz::TimeZone;

use crate::VERSION;

/// The providers of this program, for the engine, which names none.
pub(crate) const PROVIDERS: Providers = Providers {
    names: anyrig_providers::NAMES,
    is_built: anyrig_providers::is_built,
    open: anyrig_providers::open,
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
        })
        .collect();
    let program = Program {
        version: VERSION.to_owned(),
        providers,
        newer,
    };
    let clock = anyrig_providers::clock(home.root());
    Ok(Inventory::new(home, program, clock, None::<TimeZone>))
}

/// A damaged note about updates hides nothing else, and `anyrig update` says what is wrong with it.
fn newer(home: &Home) -> Option<String> {
    let state = update::read(home).ok()?;
    Some(state.newer_than(&update::current().ok()?)?.to_string())
}
