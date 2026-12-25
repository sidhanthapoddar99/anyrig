//! Vast.ai, where strangers let their machines as containers.
//!
//! A rental has no systemd, no region and no tag, and Vast.ai offers a renter no end time. So one type of server
//! is exactly one offer, the record stands in the one label, and the container destroys itself when its time is
//! up, with a small key of its own that can do nothing else.

#[cfg(all(feature = "only-here", not(debug_assertions)))]
compile_error!("This build asks only this computer. It is for tests, and this is a release build");

mod account;
mod billing;
mod call;
mod end;
mod floor;
mod instance;
mod label;
mod list;
mod login;
mod market;
mod money;
mod offers;
mod refused;
mod start;
#[cfg(test)]
mod tests;

use std::{path::PathBuf, time::Duration};

use anyrig_base::{clock::Clock, manners::Manners};
use anyrig_http::{Client, Place};
use anyrig_provider_contract::{
    Abilities, Address, Billing, Boot, Ends, Failure, FailureKind, Inside, Machine, Market, Offer,
    Order, OwnEnd, Provider, Seen, Step, WhyGone,
};
use anyrig_types::{cause::Refusal, id::RecordId, money::Usd};
use async_trait::async_trait;
use jiff::{SignedDuration, Timestamp};

use call::Caller;
use floor::Floor;
use instance::number;
use login::Login;

pub const NAME: &str = "vast-ai";
/// The rights that a key needs for everything here, and no other, in Vast.ai's own form. The one for new keys
/// is left out, because with it a leaked key could make itself another one.
pub const RIGHTS: &str = include_str!("../rights.json");

/// How to reach one account.
pub struct Settings {
    /// The name of the login in the provider's own files.
    pub profile: String,
    /// The file with the key, when it is not the one of Vast.ai's own command.
    pub key_file: Option<PathBuf>,
    pub place: Place,
    /// Takes only machines in certified data centers. They cost more.
    pub only_data_centers: bool,
    pub clock: Box<dyn Clock>,
    /// How long one request is asked again while Vast.ai says that there are too many.
    pub patience: Duration,
    /// Each request is counted there before it goes out, and hears of it when there were too many.
    pub manners: Manners,
}

pub struct VastAi {
    caller: Caller,
    floor: Floor,
    /// Off, because a rental that was outbid is only paused: its timer stands still and its disk bills on.
    spot_starts: bool,
}

/// It reads no login and asks nobody.
pub fn open(settings: Settings) -> Result<Box<dyn Provider>, Refusal> {
    Ok(Box::new(VastAi::new(settings)))
}

impl VastAi {
    pub fn new(settings: Settings) -> Self {
        Self {
            caller: Caller {
                client: Client::new(settings.place),
                login: Login::new(settings.profile, settings.key_file),
                clock: settings.clock,
                patience: settings.patience,
                manners: settings.manners,
            },
            floor: Floor {
                only_data_centers: settings.only_data_centers,
            },
            spot_starts: false,
        }
    }

    /// Lets a test go the way of a start with a bid. No other build has it.
    #[cfg(any(test, feature = "only-here"))]
    #[must_use]
    pub fn with_spot_starts(self) -> Self {
        Self {
            spot_starts: true,
            ..self
        }
    }
}

#[async_trait]
impl Provider for VastAi {
    fn name(&self) -> &'static str {
        NAME
    }

    fn profile(&self) -> Option<&str> {
        Some(&self.caller.login.profile)
    }

    fn abilities(&self) -> Abilities {
        Abilities {
            starts_and_ends: true,
            own_end: OwnEnd::ByCallFromInside,
            end_moves: true,
            // Its own end destroys the rental, and the disk goes with it.
            bills_after_own_end: false,
            takes_keys: true,
        }
    }

    async fn account_id(&self) -> Result<String, Failure> {
        Ok(self.caller.account().await?.id)
    }

    async fn offers(&self, region: &str) -> Result<Vec<Offer>, Failure> {
        self.caller.offers(self.floor, region).await
    }

    /// The price moves by the minute, and an offer is gone once somebody takes it.
    fn offers_stay(&self) -> SignedDuration {
        SignedDuration::ZERO
    }

    async fn start(&self, order: &Order) -> Result<Machine, Failure> {
        self.start_rental(order).await
    }

    async fn may_start(&self, order: &Order) -> Result<(), Vec<Failure>> {
        self.try_start(order).await
    }

    async fn everything(&self, _region: &str) -> Result<Vec<Seen>, Failure> {
        // Always the whole account, because a rental does not say its region, and one that was left out would be
        // hidden.
        Ok(self.caller.everything().await?)
    }

    async fn find(&self, tag: &RecordId, _region: &str) -> Result<Vec<Machine>, Failure> {
        Ok(self.caller.tagged(tag).await?)
    }

    async fn look(&self, id: &str) -> Result<Option<Machine>, Failure> {
        let rental = self.caller.rental(number(id)?).await?;
        let rental = rental.filter(instance::Rental::is_there);
        Ok(rental.map(|rental| rental.machine()))
    }

    async fn look_many(&self, _region: &str, ids: &[String]) -> Result<Vec<Machine>, Failure> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let all = self.caller.rentals().await?;
        let wanted = |one: &&instance::Rental| ids.contains(&one.id.to_string()) && one.is_there();
        Ok(all
            .iter()
            .filter(wanted)
            .map(instance::Rental::machine)
            .collect())
    }

    async fn address(&self, id: &str) -> Result<Option<Address>, Failure> {
        match self.caller.rental(number(id)?).await? {
            Some(rental) => rental.address(),
            None => Ok(None),
        }
    }

    /// Some hosts have an address that changes.
    fn address_moves(&self) -> bool {
        true
    }

    fn boots_with(&self) -> Boot {
        Boot::Shell
    }

    fn inside(&self) -> Option<Inside> {
        Some(end::INSIDE)
    }

    async fn ends_from_inside(&self, id: &str) -> Result<bool, Failure> {
        Ok(self.can_end_itself(number(id)?).await?)
    }

    async fn lasts_until(&self, id: &str, end: Timestamp, most: Usd) -> Result<(), Failure> {
        self.lasts(number(id)?, end, most).await
    }

    /// Into the label, because the credit has to reach for all rentals together.
    async fn note_end(&self, id: &str, end: Timestamp) -> Result<(), Failure> {
        let later = |label: label::Label| label.until(end);
        Ok(self.caller.relabel(number(id)?, later).await?)
    }

    fn ends(&self) -> Ends {
        Ends {
            shortest: SignedDuration::ZERO,
            // Each owner sets one of his own, which stands beside the offer.
            longest: None,
            longest_moved: None,
            step: Step::OfTheClock(SignedDuration::from_secs(1)),
            takes: SignedDuration::from_mins(5),
        }
    }

    fn is_strangers_machine(&self) -> bool {
        true
    }

    async fn why_gone(&self, id: &str) -> Result<WhyGone, Failure> {
        Ok(match self.caller.rental(number(id)?).await? {
            Some(rental) if rental.is_taken() => WhyGone::TakenBack,
            Some(rental) => WhyGone::CannotTell(Some(rental.state_text().to_owned())),
            None => WhyGone::CannotTell(None),
        })
    }

    async fn mark_proved(&self, id: &str) -> Result<(), Failure> {
        let proved = |label| label::Label {
            pending: false,
            ..label
        };
        Ok(self.caller.relabel(number(id)?, proved).await?)
    }

    /// Destroys it. It is never only stopped, because a stopped one bills for its disk.
    async fn end(&self, id: &str, parts: &[String]) -> Result<(), Failure> {
        none_of_ours(parts)?;
        Ok(self.caller.destroy(number(id)?).await?)
    }

    async fn is_gone(&self, id: &str, parts: &[String], since: Timestamp) -> Result<bool, Failure> {
        none_of_ours(parts)?;
        Ok(self.is_over(number(id)?, since).await?)
    }

    fn billing(&self) -> Option<&dyn Billing> {
        Some(self)
    }

    fn market(&self) -> Option<&dyn Market> {
        Some(self)
    }
}

/// A rental here has no parts, so whatever stands there was made by somebody else.
fn none_of_ours(parts: &[String]) -> Result<(), Failure> {
    if parts.is_empty() {
        return Ok(());
    }
    let why = format!(
        "anyrig makes nothing at Vast.ai but the rental itself, so it does not touch {}",
        parts.join(", ")
    );
    Err(Failure::new(FailureKind::Unsupported, why))
}
