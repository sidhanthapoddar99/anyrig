//! Akash Network, over the API of its Console.
//!
//! The Console holds the wallet and signs, and it is paid in dollars. So there is no wallet's key on this
//! computer, and no coin of the network has to be bought.
//!
//! A server is one deployment with one lease and one container. The Console closes it at a limit of whole hours,
//! and says when that is, which is the proof of its end. The deposit on the network runs dry a little later,
//! also when the Console is down.
//!
//! The network has no list of prices: a person names a limit, and providers bid below it. The price that is
//! shown is that limit, because only the highest number is safe for a cap.

#[cfg(all(feature = "only-here", not(debug_assertions)))]
compile_error!("This build asks only this computer. It is for tests, and this is a release build");

mod billing;
mod console;
mod market;
mod money;
mod offer;
mod rental;
mod seen;
#[cfg(test)]
mod tests;

use std::path::PathBuf;

use anyrig_base::{clock::Clock, manners::Manners};
use anyrig_http::{Client, Place};
use anyrig_provider_contract::{
    Abilities, Address, Balance, Bill, Billing, Boot, Ends, Failure, MOMENT, Machine, Market,
    Notice, Offer, Order, OwnEnd, PricePoint, Provider, Quota, Region, Reservation, Seen, Step,
    WhyGone,
};
use anyrig_types::{cause::Refusal, id::RecordId};
use async_trait::async_trait;
use jiff::{SignedDuration, Timestamp, civil::Date};
use serde::Deserialize;

use console::{call::Caller, login::Login, paths, refused::unreadable};
use offer::{catalog, types};
use rental::limit::{HOUR, MOST, STEP, UNTIL_LEASE};
use seen::ids::Id;

pub const NAME: &str = "akash";
/// How long one question is asked again while the Console is busy.
const PATIENCE: SignedDuration = SignedDuration::from_secs(30);

/// How to reach one account.
pub struct Settings {
    /// The name of the login in the provider's own files.
    pub profile: String,
    pub place: Place,
    /// anyrig's home. Only public lists and locks go there, and never a login.
    pub home: PathBuf,
    pub clock: Box<dyn Clock>,
    /// Akash publishes no limit, so nothing is counted, and everybody hears of it when there were too many.
    pub manners: Manners,
}

/// It asks nobody and reads no login. Both wait for the first request.
pub fn open(settings: Settings) -> Result<Box<dyn Provider>, Refusal> {
    Ok(Box::new(Akash::new(settings, None)))
}

pub struct Akash {
    caller: Caller,
    /// The folder where the public price list is kept for a few minutes.
    prices: PathBuf,
}

impl Akash {
    /// `logins` is the folder of `akt`, Akash's own command. It is that of the person who runs this, when none
    /// is named.
    pub fn new(settings: Settings, logins: Option<PathBuf>) -> Self {
        Self {
            caller: Caller {
                client: Client::new(settings.place),
                login: Login::new(settings.profile, logins),
                clock: settings.clock,
                manners: settings.manners,
                patience: PATIENCE,
            },
            prices: settings.home.join("prices"),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Organization {
    id: String,
    is_active: bool,
}

#[async_trait]
impl Provider for Akash {
    fn name(&self) -> &'static str {
        NAME
    }

    fn profile(&self) -> Option<&str> {
        Some(&self.caller.login.profile)
    }

    fn abilities(&self) -> Abilities {
        Abilities {
            starts_and_ends: true,
            own_end: OwnEnd::ByProvider,
            end_moves: true,
            // The disk goes with the lease.
            bills_after_own_end: false,
            takes_keys: true,
        }
    }

    /// The organization that the key acts in. It is the account, because its credits pay.
    async fn account_id(&self) -> Result<String, Failure> {
        let all: Vec<Organization> = self.caller.ask(paths::ORGANIZATIONS).await?;
        let mut active = all
            .into_iter()
            .filter(|one| one.is_active && !one.id.is_empty());
        match (active.next(), active.next()) {
            (Some(one), None) => Ok(one.id),
            _ => Err(unreadable(
                paths::ORGANIZATIONS,
                "it does not say in which one the key acts",
            )),
        }
    }

    async fn offers(&self, region: &str) -> Result<Vec<Offer>, Failure> {
        self.caller
            .offers(&self.prices, region, offer::catalog::KEPT)
            .await
    }

    async fn offers_anew(&self, region: &str) -> Result<Vec<Offer>, Failure> {
        let anew = SignedDuration::ZERO;
        self.caller.offers(&self.prices, region, anew).await
    }

    async fn offers_of(
        &self,
        region: &str,
        server_type: &str,
        disk_gib: Option<u32>,
    ) -> Result<Vec<Offer>, Failure> {
        // The size of the disk belongs to the type here, and no server starts from an image.
        if disk_gib.is_some() {
            return Err(self.cannot("say what a server with a disk of another size costs"));
        }
        let mut offers = self.caller.offers(&self.prices, region, MOMENT).await?;
        offers.retain(|offer| offer.server_type == server_type);
        Ok(offers)
    }

    async fn start(&self, order: &Order) -> Result<Machine, Failure> {
        self.caller.start_server(&self.prices, order).await
    }

    async fn may_start(&self, order: &Order) -> Result<(), Vec<Failure>> {
        self.caller.try_start(&self.prices, order).await
    }

    fn usual_type(&self) -> Option<&'static str> {
        Some(types::USUAL)
    }

    async fn everything(&self, region: &str) -> Result<Vec<Seen>, Failure> {
        self.caller.everything(&self.prices, region).await
    }

    /// The whole account is searched, because a deployment says only where it was asked for.
    async fn find(&self, tag: &RecordId, _region: &str) -> Result<Vec<Machine>, Failure> {
        self.caller.tagged(tag).await
    }

    async fn look(&self, id: &str) -> Result<Option<Machine>, Failure> {
        self.caller.look(&Id::read(id)?).await
    }

    async fn address(&self, id: &str) -> Result<Option<Address>, Failure> {
        self.caller.address(&Id::read(id)?).await
    }

    async fn prove_end(&self, id: &str) -> Result<Option<Timestamp>, Failure> {
        self.caller.proved_end(&Id::read(id)?).await
    }

    async fn move_end(&self, id: &str, end: Timestamp) -> Result<(), Failure> {
        self.caller.move_end(&Id::read(id)?, end).await
    }

    /// It has no systemd and no cloud-init. The keys go into the container by its variables, and a script of
    /// this crate puts them in their place, because the Console seals only a variable.
    fn boots_with(&self) -> Boot {
        Boot::Shell
    }

    fn ends(&self) -> Ends {
        Ends {
            shortest: HOUR + UNTIL_LEASE,
            longest: Some(SignedDuration::from_hours(i64::from(STEP)) + UNTIL_LEASE),
            longest_moved: Some(SignedDuration::from_hours(i64::from(MOST))),
            step: Step::FromItsBegin {
                every: HOUR,
                begins_within: UNTIL_LEASE,
            },
            // A close is asked for and waited for in one call. How long the Console takes to close at the limit is
            // another matter: it looks once an hour for one that it missed, and pays nothing past the limit.
            takes: SignedDuration::from_mins(5),
        }
    }

    fn offers_stay(&self) -> SignedDuration {
        catalog::KEPT
    }

    fn is_strangers_machine(&self) -> bool {
        true
    }

    async fn why_gone(&self, id: &str) -> Result<WhyGone, Failure> {
        self.caller.why_gone(&Id::read(id)?).await
    }

    async fn mark_proved(&self, id: &str) -> Result<(), Failure> {
        self.caller.mark_proved(&Id::read(id)?).await
    }

    async fn end(&self, id: &str, parts: &[String]) -> Result<(), Failure> {
        self.caller.end(&Id::read(id)?, parts).await
    }

    /// The moment of the start does not matter, because "there is none" is never taken for gone here.
    async fn is_gone(
        &self,
        id: &str,
        parts: &[String],
        _since: Timestamp,
    ) -> Result<bool, Failure> {
        self.caller.is_gone(&Id::read(id)?, parts).await
    }

    fn billing(&self) -> Option<&dyn Billing> {
        Some(self)
    }

    fn market(&self) -> Option<&dyn Market> {
        Some(self)
    }
}

#[async_trait]
impl Billing for Akash {
    async fn balances(&self) -> Result<Vec<Balance>, Failure> {
        self.caller.balances().await
    }

    async fn bill(&self, from: Date, until: Date) -> Result<Bill, Failure> {
        self.caller.bill(from, until).await
    }
}

#[async_trait]
impl Market for Akash {
    async fn regions(&self) -> Result<Vec<Region>, Failure> {
        self.caller.regions(&self.prices).await
    }

    async fn quotas(&self, _region: &str) -> Result<Vec<Quota>, Failure> {
        Err(self.cannot("say how many servers an account may have"))
    }

    async fn reservations(&self, _region: &str) -> Result<Vec<Reservation>, Failure> {
        Err(self.cannot("sell a machine ahead of time"))
    }

    async fn price_history(
        &self,
        _region: &str,
        _server_type: &str,
        _since: Timestamp,
    ) -> Result<Vec<PricePoint>, Failure> {
        Err(self.cannot("say what a type cost before"))
    }

    async fn notice(&self, id: &str) -> Result<Notice, Failure> {
        self.caller.notice(&Id::read(id)?).await
    }
}
