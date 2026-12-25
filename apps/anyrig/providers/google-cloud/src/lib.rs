//! Google Cloud, with its servers of Compute Engine.
//!
//! The requests are written here, without Google's own library, because the program then stays small and it is
//! always certain whether a request can have reached Google.
//!
//! Google deletes a server itself at a time that its start named. Nothing on the server has to work for that,
//! and nobody on it can switch it off. Whether Google took the time over is read back and never assumed.

#[cfg(all(feature = "only-here", not(debug_assertions)))]
compile_error!("This build asks only this computer. It is for tests, and this is a release build");

mod billed;
mod call;
mod kept;
mod price;
mod server;
#[cfg(test)]
mod tests;
mod zones;

use std::{path::PathBuf, time::Duration};

use anyrig_base::{clock::Clock, manners::Manners};
use anyrig_http::{Client, Place};
use anyrig_provider_contract::{
    Abilities, Address, Billing, Buckets, Ends, Failure, FailureKind, Images, MOMENT, Machine,
    Market, NoticeCheck, Offer, Order, OwnEnd, Provider, Registry, Seen, Step, WhyGone,
};
use anyrig_types::{cause::Refusal, id::RecordId};
use async_trait::async_trait;
use jiff::{SignedDuration, Timestamp};

use call::{Caller, login::Login};
use server::{Id, Instance, labels, region_of, start};

pub const NAME: &str = "google-cloud";
/// The rights that a login needs for everything here, and no other, as a role that gcloud takes.
pub const POLICY: &str = include_str!("../role.json");
/// The user that Ubuntu's image has, and where its ssh answers.
const USER: &str = "ubuntu";
const PORT: u16 = 22;
/// A small type that nearly every zone has.
const USUAL: &str = "e2-small";

/// Asks the server's own data whether Google is taking it back. Google sets the word when its warning begins and
/// does not say here how long it lasts, so the time in the answer is the moment of the look.
const NOTICE: &str = "\
said=$(curl -sf -m 5 -H 'Metadata-Flavor: Google' \
http://metadata.google.internal/computeMetadata/v1/instance/preempted) || exit 2
case \"$said\" in
  TRUE) date -u +%Y-%m-%dT%H:%M:%SZ ;;
  FALSE) exit 1 ;;
  *) exit 2 ;;
esac";

/// How to reach one account.
pub struct Settings {
    /// The name of a configuration of gcloud.
    pub profile: String,
    pub place: Place,
    /// anyrig's home. Only public lists go there, and never a login.
    pub home: PathBuf,
    pub clock: Box<dyn Clock>,
    /// Each request is counted there before it goes out, and hears of it when there were too many.
    pub manners: Manners,
}

pub(crate) struct GoogleCloud {
    caller: Caller,
    /// The folder where the public price lists are kept for a day.
    prices: PathBuf,
}

/// Opening it reads no login and starts no program.
pub fn open(settings: Settings) -> Result<Box<dyn Provider>, Refusal> {
    Ok(Box::new(GoogleCloud::new(settings, None)))
}

/// The same with another program in the place of gcloud, by its whole path. A build for tests starts no other.
#[cfg(any(test, feature = "only-here"))]
pub fn open_with(settings: Settings, gcloud: PathBuf) -> Box<dyn Provider> {
    Box::new(GoogleCloud::new(settings, Some(gcloud)))
}

impl GoogleCloud {
    fn new(settings: Settings, gcloud: Option<PathBuf>) -> Self {
        Self {
            caller: Caller {
                client: Client::new(settings.place),
                login: Login::new(settings.profile, gcloud),
                clock: settings.clock,
                manners: settings.manners,
            },
            prices: settings.home.join("prices"),
        }
    }

    async fn machines(&self, found: &[Instance]) -> Result<Vec<Machine>, Failure> {
        let mut machines = Vec::new();
        for server in found {
            machines.push(self.caller.machine(server).await?);
        }
        Ok(machines)
    }
}

#[async_trait]
impl Provider for GoogleCloud {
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
            // Google changes it only on a stopped server. Its work would die, and nobody knows whether the zone
            // has room to start it again.
            end_moves: false,
            // The disk goes with the server, and that is a part of the proof.
            bills_after_own_end: false,
            takes_keys: true,
        }
    }

    fn ends(&self) -> Ends {
        Ends {
            shortest: start::SHORTEST,
            longest: Some(start::LONGEST),
            // No end moves here.
            longest_moved: Some(start::LONGEST),
            step: Step::OfTheClock(SignedDuration::from_secs(1)),
            // It may begin half a minute late, and a disk needs a moment after its server.
            takes: SignedDuration::from_mins(5),
        }
    }

    fn offers_stay(&self) -> SignedDuration {
        price::KEPT
    }

    /// Google calls the project's ID unique in the whole world, and the project itself has to say it.
    async fn account_id(&self) -> Result<String, Failure> {
        let said = self.caller.project().await?;
        let project = self.caller.login.project().await?;
        match said["name"].as_str() {
            Some(name) if name == project => Ok(name.to_owned()),
            _ => Err(Failure::new(
                FailureKind::NoAnswer,
                format!(
                    "Google was asked for the project {project} and answered about another one"
                ),
            )),
        }
    }

    async fn offers(&self, region: &str) -> Result<Vec<Offer>, Failure> {
        Ok(self.prices(region).await?.offers(0))
    }

    async fn offers_with_disk(&self, region: &str, gib: u32) -> Result<Vec<Offer>, Failure> {
        Ok(self.prices(region).await?.offers(gib.into()))
    }

    async fn offers_anew(&self, region: &str) -> Result<Vec<Offer>, Failure> {
        let prices = self.prices_within(region, SignedDuration::ZERO).await?;
        Ok(prices.offers(0))
    }

    async fn offers_of(
        &self,
        region: &str,
        server_type: &str,
        disk_gib: Option<u32>,
    ) -> Result<Vec<Offer>, Failure> {
        let prices = self.prices_within(region, MOMENT).await?;
        let mut offers = prices.offers(disk_gib.map_or(0, u64::from));
        offers.retain(|offer| offer.server_type == server_type);
        Ok(offers)
    }

    async fn start(&self, order: &Order) -> Result<Machine, Failure> {
        self.start_server(order).await
    }

    async fn may_start(&self, order: &Order) -> Result<(), Vec<Failure>> {
        self.look_before(order).await
    }

    fn usual_type(&self) -> Option<&'static str> {
        Some(USUAL)
    }

    async fn everything(&self, region: &str) -> Result<Vec<Seen>, Failure> {
        Ok(self.caller.everything(region).await?)
    }

    /// Also a stopped one, because its disk bills and its end is no longer set. With no server it is an empty list
    /// only when no disk of that start is there either: the record would be closed, and nobody would know of a
    /// disk that bills on.
    async fn find(&self, tag: &RecordId, region: &str) -> Result<Vec<Machine>, Failure> {
        let filter = format!("labels.{}={tag}", labels::SERVER);
        let right = "compute.instances.list";
        let found = self
            .caller
            .everywhere::<Instance>("instances", Some(&filter), right)
            .await?;
        // Google's filter is only a first cut.
        let found = found.into_iter().filter(|(zone, server)| {
            region_of(zone) == region && labels::tag(&server.labels).as_ref() == Some(tag)
        });
        let found: Vec<Instance> = found.map(|(_, server)| server).collect();
        if found.is_empty() {
            self.caller.no_disk_is_left(tag, region).await?;
        }
        self.machines(&found).await
    }

    async fn look(&self, id: &str) -> Result<Option<Machine>, Failure> {
        let Some(server) = self.caller.server(Id::read(id)?).await? else {
            return Ok(None);
        };
        Ok(Some(self.caller.machine(&server).await?))
    }

    /// Two lists for all of them, however many there are, because Google counts questions.
    async fn look_many(&self, _region: &str, ids: &[String]) -> Result<Vec<Machine>, Failure> {
        let mut asked = Vec::new();
        for id in ids {
            let id = Id::read(id)?;
            self.caller.own(id).await?;
            asked.push(id);
        }
        Ok(self.caller.machines(&asked).await?)
    }

    async fn address(&self, id: &str) -> Result<Option<Address>, Failure> {
        let Some(server) = self.caller.server(Id::read(id)?).await? else {
            return Ok(None);
        };
        let network = server.network_interfaces.first();
        let access = network.and_then(|network| network.access_configs.first());
        let Some(host) = access.and_then(|access| access.address.clone()) else {
            return Ok(None);
        };
        // It goes into the file that ssh reads.
        if host.parse::<std::net::IpAddr>().is_err() {
            let why = format!("Google says that the server's address is {host:?}");
            return Err(Failure::new(FailureKind::NoAnswer, why));
        }
        Ok(Some(Address {
            host,
            port: PORT,
            user: USER.to_owned(),
        }))
    }

    async fn prove_end(&self, id: &str) -> Result<Option<Timestamp>, Failure> {
        Ok(self.caller.prove_end(Id::read(id)?).await?)
    }

    fn notice_check(&self) -> Option<NoticeCheck> {
        Some(NoticeCheck {
            check: NOTICE,
            // The warning lasts two minutes at the longest.
            every: Duration::from_secs(10),
        })
    }

    async fn why_gone(&self, id: &str) -> Result<WhyGone, Failure> {
        Ok(self.caller.why_gone(Id::read(id)?).await?)
    }

    async fn mark_proved(&self, id: &str) -> Result<(), Failure> {
        Ok(self.caller.mark_proved(Id::read(id)?).await?)
    }

    async fn end(&self, id: &str, parts: &[String]) -> Result<(), Failure> {
        self.caller.end(Id::read(id)?, parts).await
    }

    async fn is_gone(&self, id: &str, parts: &[String], since: Timestamp) -> Result<bool, Failure> {
        Ok(self.caller.is_gone(Id::read(id)?, parts, since).await?)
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
