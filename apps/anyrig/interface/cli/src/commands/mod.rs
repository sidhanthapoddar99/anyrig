//! One file for each command.

pub(crate) mod config;
pub(crate) mod serve;
pub(crate) mod status;
pub(crate) mod tui;
pub(crate) mod uninstall;
pub(crate) mod update;
pub(crate) mod version;

use anyrig_base::{clock::SystemClock, home::Home};
use anyrig_inventory::{Inventory, Program, view::ProviderView};
use anyrig_types::cause::Refusal;
use jiff::tz::TimeZone;

use crate::VERSION;

/// What every face shows, from this person's home.
fn inventory() -> Result<Inventory, Refusal> {
    let home = Home::open()?;
    let providers = anyrig_providers::NAMES
        .iter()
        .map(|name| ProviderView {
            name: (*name).to_owned(),
            title: anyrig_providers::title(name).to_owned(),
            built: anyrig_providers::open(name, home.root()).is_ok(),
        })
        .collect();
    let program = Program {
        version: VERSION.to_owned(),
        providers,
        newer,
    };
    Ok(Inventory::new(
        home,
        program,
        Box::new(SystemClock),
        TimeZone::system(),
    ))
}

/// A damaged note about updates hides nothing else, and `anyrig update` says what is wrong with it.
fn newer(home: &Home) -> Option<String> {
    let state = update::read(home).ok()?;
    Some(state.newer_than(&update::current().ok()?)?.to_string())
}
