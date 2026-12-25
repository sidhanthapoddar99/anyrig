//! Microsoft Azure, with its virtual machines.
//!
//! The requests are made here, without Microsoft's own library, because that one takes minutes to build and
//! makes the program several times as large, for the few dozen calls that are needed.
//!
//! Each server is a group of its own that one request fills and one request deletes. Its end is a schedule at
//! Azure, made in the same request. That schedule frees the machine and leaves its disk and its address, which
//! bill until anyrig deletes the group. So the end of a server at Azure has two parts, and the second one needs
//! a computer with anyrig on it.

mod ask;
mod kept;
mod money;
mod prices;
mod servers;

use std::{collections::BTreeSet, path::PathBuf, sync::Mutex};

use anyrig_base::{clock::Clock, manners::Manners};
use anyrig_http::{Client, Place};
use anyrig_provider_contract::{
    Abilities, Address, Billing, Buckets, Ends, Failure, Images, MOMENT, Machine, Market,
    NoticeCheck, Offer, Order, OwnEnd, Provider, Registry, Seen, WhyGone,
};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
};
use async_trait::async_trait;
use jiff::{SignedDuration, Timestamp};

// Every module of the crate says `crate::call` and the like, whichever folder it lies in.
use ask::{call, login, refused, value};
use kept::blob;
use money::market;
use prices::{list, price, quota, size};
use servers::{group, schedule, server};

use call::Caller;
use group::Id;
use login::Login;

pub const NAME: &str = "azure";
/// The rights that a login needs for servers, and no other, as a role of Azure's.
pub const ROLE: &str = include_str!("../role.json");
/// The rights for everything beside servers. It is a role of its own, so that whoever only rents servers gives
/// no login the right to read files or bills.
pub const ROLE_MORE: &str = include_str!("../role-more.json");
/// A small size that nearly every region has.
const USUAL: &str = "Standard_B2ats_v2";
/// How long one request is asked again while Azure says that there are too many.
const PATIENCE: SignedDuration = SignedDuration::from_secs(60);

/// How to reach one account.
pub struct Settings {
    /// The ID of the subscription, in small letters. The login itself stays with the Azure CLI.
    pub profile: String,
    pub place: Place,
    /// anyrig's home. Only public lists and locks go there, and never a login.
    pub home: PathBuf,
    pub clock: Box<dyn Clock>,
    /// The path of `az`. The one of this computer when none is named, which a build for tests never does.
    pub az: Option<PathBuf>,
    /// Each request is counted there before it goes out, and hears of it when there were too many.
    pub manners: Manners,
}

pub struct Azure {
    caller: Caller,
}

/// It asks nobody and reads no login.
pub fn open(settings: Settings) -> Result<Box<dyn Provider>, Refusal> {
    let subscription = settings.profile.trim().to_ascii_lowercase();
    if !group::is_uuid(&subscription) {
        return Err(Refusal::new(
            Cause::NotSetUp,
            format!(
                "The profile of an account at Azure is the ID of its subscription, and {:?} is none",
                settings.profile
            ),
            "Look for the ID with az account list --output table, and write it into config.toml as the \
             account's profile",
        ));
    }
    // Records, proofs and caps tell accounts apart by this very text, so one account has one spelling.
    if subscription != settings.profile {
        return Err(Refusal::new(
            Cause::NotSetUp,
            format!(
                "anyrig takes the ID of a subscription only in small letters and without spaces, and not as {:?}",
                settings.profile
            ),
            format!("Write this into config.toml as the account's profile: {subscription}"),
        ));
    }
    Ok(Box::new(Azure {
        caller: Caller {
            client: Client::new(settings.place),
            login: Login::new(subscription, settings.az),
            clock: settings.clock,
            manners: settings.manners,
            patience: PATIENCE,
            prices: settings.home.join("prices"),
            services_at: Mutex::new(None),
            leaving: Mutex::new(BTreeSet::new()),
            signing: blob::Signing::default(),
        },
    }))
}

#[async_trait]
impl Provider for Azure {
    fn name(&self) -> &'static str {
        NAME
    }

    fn profile(&self) -> Option<&str> {
        Some(&self.caller.login.subscription)
    }

    fn abilities(&self) -> Abilities {
        Abilities {
            starts_and_ends: true,
            own_end: OwnEnd::ByProvider,
            end_moves: true,
            // The schedule frees the machine and never deletes its disk and its address.
            bills_after_own_end: true,
            takes_keys: true,
        }
    }

    fn ends(&self) -> Ends {
        schedule::ENDS
    }

    fn moves_before(&self) -> SignedDuration {
        schedule::SOONEST
    }

    async fn account_id(&self) -> Result<String, Failure> {
        Ok(self.caller.account().await?)
    }

    async fn offers(&self, region: &str) -> Result<Vec<Offer>, Failure> {
        Ok(self.caller.prices(region).await?.offers(price::DISK))
    }

    async fn offers_with_disk(&self, region: &str, gib: u32) -> Result<Vec<Offer>, Failure> {
        Ok(self
            .caller
            .prices(region)
            .await?
            .offers(gib.max(price::DISK)))
    }

    async fn offers_anew(&self, region: &str) -> Result<Vec<Offer>, Failure> {
        let prices = self
            .caller
            .prices_anew(region, SignedDuration::ZERO)
            .await?;
        Ok(prices.offers(price::DISK))
    }

    async fn offers_of(
        &self,
        region: &str,
        server_type: &str,
        disk_gib: Option<u32>,
    ) -> Result<Vec<Offer>, Failure> {
        let prices = self.caller.prices_anew(region, MOMENT).await?;
        let mut offers = prices.offers(disk_gib.unwrap_or_default().max(price::DISK));
        offers.retain(|offer| offer.server_type == server_type);
        Ok(offers)
    }

    async fn start(&self, order: &Order) -> Result<Machine, Failure> {
        self.caller.start_server(order).await
    }

    async fn may_start(&self, order: &Order) -> Result<(), Vec<Failure>> {
        self.caller.try_start(order).await
    }

    fn usual_type(&self) -> Option<&'static str> {
        Some(USUAL)
    }

    async fn everything(&self, region: &str) -> Result<Vec<Seen>, Failure> {
        Ok(self.caller.everything(region).await?)
    }

    async fn find(&self, tag: &RecordId, region: &str) -> Result<Vec<Machine>, Failure> {
        Ok(self.caller.tagged(tag, region).await?)
    }

    async fn look(&self, id: &str) -> Result<Option<Machine>, Failure> {
        Ok(self.caller.look(&Id::read(id)?).await?)
    }

    async fn address(&self, id: &str) -> Result<Option<Address>, Failure> {
        self.caller.address(&Id::read(id)?).await
    }

    async fn prove_end(&self, id: &str) -> Result<Option<Timestamp>, Failure> {
        Ok(self.caller.prove_end(&Id::read(id)?).await?)
    }

    async fn move_end(&self, id: &str, end: Timestamp) -> Result<(), Failure> {
        self.caller.move_end(&Id::read(id)?, end).await
    }

    async fn why_gone(&self, id: &str) -> Result<WhyGone, Failure> {
        Ok(self.caller.why_gone(&Id::read(id)?).await?)
    }

    fn notice_check(&self) -> Option<NoticeCheck> {
        Some(NoticeCheck {
            check: market::CHECK,
            every: market::EVERY,
        })
    }

    fn billing(&self) -> Option<&dyn Billing> {
        Some(self)
    }

    fn market(&self) -> Option<&dyn Market> {
        Some(self)
    }

    fn buckets(&self) -> Option<&dyn Buckets> {
        Some(self)
    }

    fn images(&self) -> Option<&dyn Images> {
        Some(self)
    }

    fn registry(&self) -> Option<&dyn Registry> {
        Some(self)
    }

    async fn mark_proved(&self, id: &str) -> Result<(), Failure> {
        self.caller.mark_proved(&Id::read(id)?).await
    }

    async fn end(&self, id: &str, parts: &[String]) -> Result<(), Failure> {
        self.caller.end(&Id::read(id)?, parts).await
    }

    async fn is_gone(&self, id: &str, parts: &[String], since: Timestamp) -> Result<bool, Failure> {
        Ok(self.caller.is_gone(&Id::read(id)?, parts, since).await?)
    }
}

#[cfg(test)]
mod tests {
    use anyrig_base::clock::SystemClock;

    use super::*;

    #[test]
    fn an_account_has_one_spelling() {
        let id = "0a1b2c3d-0000-0000-0000-00000000000f";
        let open = |profile: &str| {
            open(Settings {
                profile: profile.to_owned(),
                place: Place::Real,
                home: PathBuf::new(),
                clock: Box::new(SystemClock),
                az: None,
                manners: Manners::default(),
            })
        };
        assert_eq!(open(id).expect("an ID").profile(), Some(id));
        for wrong in [id.to_ascii_uppercase(), format!(" {id}")] {
            let refusal = open(&wrong).err().expect("another spelling");
            assert!(refusal.fix.ends_with(id), "{refusal:?}");
        }
        assert!(open("my subscription").is_err());
    }
}
