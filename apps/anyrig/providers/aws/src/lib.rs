//! Amazon Web Services, with its servers of EC2.
//!
//! The requests are made and signed here, without AWS's own library, because that one takes minutes to build and
//! makes the program several times as large, for the few dozen calls that are needed.
//!
//! A server is started with one request that names everything: its tags, that turning itself off ends it, and
//! that its disk goes with it. Whether AWS took that over is read back from AWS and never assumed.

#[cfg(all(feature = "only-here", not(debug_assertions)))]
compile_error!("This build asks only this computer. It is for tests, and this is a release build");

mod call;
mod end;
mod images;
mod limits;
mod login;
mod market;
mod money;
mod price;
mod refused;
mod registry;
mod request;
mod reserved;
mod rights;
mod room;
mod s3;
mod server;
mod sign;
mod spot;
mod start;
mod tags;
mod throttle;
mod tool;
mod types;
mod wishes;
mod xml;

use std::{ffi::OsString, path::PathBuf, time::Duration};

use anyrig_base::{clock::Clock, manners::Manners};
use anyrig_http::{Client, Place};
use anyrig_provider_contract::{
    Abilities, Address, Billing, Buckets, Does, Failure, FailureKind, Images, Machine, Market,
    NoticeCheck, Offer, Order, OwnEnd, Provider, Registry, Seen, Tool, WhyGone,
};
use anyrig_types::id::RecordId;
use async_trait::async_trait;
use jiff::Timestamp;

pub use limits::{LIMITS, Limit};
pub use login::Logins;
pub use rights::{POLICIES, POLICY};

use call::{Again, Caller, param};
use login::Login;
use server::{Id, Known, PROVED, STATE};

pub const NAME: &str = "aws";
/// The user that Ubuntu's image has, and where its ssh answers.
const USER: &str = "ubuntu";
const PORT: u16 = 22;
/// A small type that nearly every region has.
const USUAL: &str = "t3.small";

/// How to reach one account.
pub struct Settings {
    /// The name of the profile in AWS's own files.
    pub profile: String,
    /// Those of the person who runs this, when none are named. They are looked for with the first request.
    pub logins: Option<Logins>,
    pub place: Place,
    /// The folder where the public price list is kept for a day.
    pub prices: PathBuf,
    /// Held while a sign-in is renewed, so that two programs never use the same renewal.
    pub renewing: PathBuf,
    pub clock: Box<dyn Clock>,
    /// How long one request is asked again while AWS says that there are too many.
    pub patience: Duration,
    /// Each request is counted there before it goes out, and hears of it when AWS says that there were too many.
    pub manners: Manners,
}

pub struct Aws {
    caller: Caller,
    prices: PathBuf,
}

impl Aws {
    pub fn new(settings: Settings) -> Self {
        Self {
            caller: Caller {
                client: Client::new(settings.place),
                login: Login::new(settings.profile, settings.logins, settings.renewing),
                clock: settings.clock,
                patience: settings.patience,
                manners: settings.manners,
                deleted: images::Deleted::default(),
            },
            prices: settings.prices,
        }
    }
}

#[async_trait]
impl Provider for Aws {
    fn name(&self) -> &'static str {
        NAME
    }

    fn profile(&self) -> Option<&str> {
        Some(&self.caller.login.profile)
    }

    fn abilities(&self) -> Abilities {
        Abilities {
            starts_and_ends: true,
            own_end: OwnEnd::ByTimerInside,
            end_moves: true,
            // The disk goes with the server, and that is a part of the proof.
            bills_after_own_end: false,
            takes_keys: true,
        }
    }

    async fn account_id(&self) -> Result<String, Failure> {
        Ok(self.caller.account().await?)
    }

    async fn offers(&self, region: &str) -> Result<Vec<Offer>, Failure> {
        let prices = self.caller.prices(&self.prices, region, false).await?;
        Ok(prices.offers(price::DISK))
    }

    async fn offers_with_disk(&self, region: &str, gib: u32) -> Result<Vec<Offer>, Failure> {
        let prices = self.caller.prices(&self.prices, region, false).await?;
        Ok(prices.offers(price::DISK.max(gib.into())))
    }

    async fn offers_anew(&self, region: &str) -> Result<Vec<Offer>, Failure> {
        let prices = self.caller.prices(&self.prices, region, true).await?;
        Ok(prices.offers(price::DISK))
    }

    async fn offers_of(
        &self,
        region: &str,
        server_type: &str,
        disk_gib: Option<u32>,
    ) -> Result<Vec<Offer>, Failure> {
        let disk = price::DISK.max(disk_gib.map_or(0, u64::from));
        let prices = self.caller.prices_of(region, server_type).await?;
        Ok(prices.offers(disk))
    }

    async fn start(&self, order: &Order) -> Result<Machine, Failure> {
        self.start_server(order).await
    }

    async fn may_start(&self, order: &Order) -> Result<(), Vec<Failure>> {
        self.try_start(order).await
    }

    fn usual_type(&self) -> Option<&'static str> {
        Some(USUAL)
    }

    async fn everything(&self, region: &str) -> Result<Vec<Seen>, Failure> {
        Ok(self.caller.everything(region).await?)
    }

    async fn find(&self, tag: &RecordId, region: &str) -> Result<Vec<Machine>, Failure> {
        let found = self.caller.tagged(region, tag.as_str()).await?;
        Ok(found.iter().map(|server| server.machine(region)).collect())
    }

    async fn look(&self, id: &str) -> Result<Option<Machine>, Failure> {
        let id = Id::read(id)?;
        Ok(match self.caller.server(id).await? {
            Known::Server(server) if server.is_there() => Some(server.machine(id.region)),
            _ => None,
        })
    }

    async fn address(&self, id: &str) -> Result<Option<Address>, Failure> {
        let Known::Server(server) = self.caller.server(Id::read(id)?).await? else {
            return Ok(None);
        };
        let host = server.address.clone().filter(|_| server.is_there());
        let address = |host: String| {
            // It goes into the file that ssh reads.
            if host.parse::<std::net::IpAddr>().is_err() {
                let why = format!("AWS says that the server's address is {host:?}");
                return Err(Failure::new(FailureKind::NoAnswer, why));
            }
            Ok(Address {
                host,
                port: PORT,
                user: USER.to_owned(),
            })
        };
        host.map(address).transpose()
    }

    async fn ends_when_off(&self, id: &str, parts: &[String]) -> Result<bool, Failure> {
        Ok(self.caller.ends_when_off(Id::read(id)?, parts).await?)
    }

    async fn mark_proved(&self, id: &str) -> Result<(), Failure> {
        let id = Id::read(id)?;
        let params = vec![
            param("ResourceId.1", id.instance),
            param("Tag.1.Key", STATE),
            param("Tag.1.Value", PROVED),
        ];
        // The same tag twice is the same tag.
        self.caller
            .ec2(id.region, "CreateTags", &params, Again::WhenBusy)
            .await?;
        Ok(())
    }

    async fn end(&self, id: &str, parts: &[String]) -> Result<(), Failure> {
        self.caller.end(Id::read(id)?, parts).await
    }

    async fn is_gone(&self, id: &str, parts: &[String], since: Timestamp) -> Result<bool, Failure> {
        Ok(self.caller.is_gone(Id::read(id)?, parts, since).await?)
    }

    fn tool(&self, region: Option<&str>) -> Option<Tool> {
        Some(tool::tool(&self.caller.login.profile, region))
    }

    fn does(&self, words: &[OsString]) -> Does {
        tool::does(words)
    }

    async fn look_many(&self, region: &str, ids: &[String]) -> Result<Vec<Machine>, Failure> {
        Ok(self.caller.look_many(region, ids).await?)
    }

    fn notice_check(&self) -> Option<NoticeCheck> {
        Some(spot::CHECK)
    }

    async fn why_gone(&self, id: &str) -> Result<WhyGone, Failure> {
        Ok(self.caller.why_gone(Id::read(id)?).await?)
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
}
