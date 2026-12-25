//! Google Colab, on Google's official public API.
//!
//! A session is a machine with a Jupyter server and without ssh. Google gives it no time to end, no tag and no
//! time of its start, so its ID comes from anyrig's record, and a program inside it asks Colab to end it.
//!
//! Google has blocked people from Colab after automated use. So one session runs at a time, a sign of a block
//! stops every start, and nothing is ever sent only to look busy.

#[cfg(all(feature = "only-here", not(debug_assertions)))]
compile_error!("This build asks only this computer. It is for tests, and this is a release build");

mod doors;
mod end;
mod fate;
mod google;
mod jupyter;
mod login;
mod look;
mod start;
mod units;

use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};

use anyrig_base::{clock::Clock, manners::Manners};
use anyrig_http::{Client, Place};
use anyrig_provider_contract::{
    Abilities, Address, Billing, Failure, Inside, Machine, Offer, Order, OwnEnd, Provider, Seen,
    WhyGone,
    link::{Blocked, Identity, Limits, Link, SignIn},
};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    money::Usd,
};
use async_trait::async_trait;
use jiff::{SignedDuration, Timestamp};

pub use login::programs::Programs;

use doors::Entrances;
use end::INSIDE;
use google::call::Caller;
use login::{Login, Purpose};
use start::guard::{LIMITS, can_live};
use start::notes::Notes;
use units::offers::{Tier, in_colab};

pub const NAME: &str = "google-colab";
/// What the login has to allow and how a person makes it. Colab has no roles, so there is no policy to give.
pub const POLICY: &str = include_str!("../rights.json");
/// The type that most accounts may ask for.
const USUAL: &str = "t4";
/// Below so many thousandths of a unit, a session that is gone probably ran out of them.
const NEARLY_NONE: u64 = 2_000;

/// How to reach one account.
pub struct Settings {
    /// `colab` means gcloud's folder `~/.config/gcloud-colab`, and `default` the one gcloud uses by itself.
    pub profile: String,
    /// The file of the person's own OAuth client. Without one it is `~/.config/gcloud-<profile>.client.json`.
    pub client_file: Option<PathBuf>,
    pub programs: Programs,
    pub place: Place,
    /// anyrig's home. Only locks and notes about a start go there, and never a login.
    pub home: PathBuf,
    pub clock: Box<dyn Clock>,
    /// Google publishes no number of requests for Colab. So only what it refuses is told there, to every program.
    pub manners: Manners,
}

pub struct Colab {
    caller: Arc<Caller>,
    /// The same for an end and for the looks that one needs. What only those ask goes this way, because what runs uses
    /// units until it ends.
    ending: Caller,
    entrances: Arc<Entrances>,
    place: Place,
    /// The plan of the account, once Google has said it.
    tier: Mutex<Option<Tier>>,
}

/// Opens the account. It reads no login and asks nobody.
pub fn open(settings: Settings) -> Result<Box<dyn Provider>, Refusal> {
    if !settings.home.is_absolute() {
        return Err(Refusal::new(
            Cause::Home,
            "The home folder of anyrig has no full path",
            "Set ANYRIG_HOME to a full path",
        ));
    }
    Ok(Box::new(Colab::new(settings)))
}

impl Colab {
    pub fn new(settings: Settings) -> Self {
        let caller = Arc::new(Caller {
            client: Arc::new(Client::new(settings.place)),
            login: Arc::new(Login::new(
                settings.profile,
                settings.client_file,
                settings.programs,
                settings.manners,
            )),
            clock: Arc::from(settings.clock),
            notes: Arc::new(Notes::new(&settings.home)),
            said: Arc::default(),
            purpose: Purpose::Work,
        });
        Self {
            ending: caller.for_an_end(),
            entrances: Arc::new(Entrances::new(caller.clone())),
            caller,
            place: settings.place,
            tier: Mutex::new(None),
        }
    }

    /// The plan of the account. It decides how long a session may be asked for.
    async fn plan(&self) -> Result<Tier, Failure> {
        let tier = self.caller.tier().await?;
        let mut known = self.tier.lock().unwrap_or_else(|held| held.into_inner());
        *known = Some(tier.clone());
        Ok(tier)
    }

    /// The longest that a session can live, as far as the plan is known here. A start and a longer end ask Google for
    /// the plan again.
    fn longest(&self) -> SignedDuration {
        let known = self.tier.lock().unwrap_or_else(|held| held.into_inner());
        can_live(known.as_ref())
    }
}

#[async_trait]
impl Provider for Colab {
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
            bills_after_own_end: false,
            // There is no ssh. Google names the address of exactly this session over TLS instead.
            takes_keys: false,
        }
    }

    async fn account_id(&self) -> Result<String, Failure> {
        // An end asks this first. A start asks for itself, and then a login that nobody can tell anything about is no
        // login.
        Ok(self.ending.owner().await?)
    }

    async fn offers(&self, region: &str) -> Result<Vec<Offer>, Failure> {
        in_colab(region)?;
        let offers = self.caller.offers().await?;
        // It says before a start whether 24 hours are possible. The start asks again, so a miss does no harm here.
        let _ = self.plan().await;
        Ok(offers)
    }

    async fn start(&self, order: &Order) -> Result<Machine, Failure> {
        self.start_session(order).await
    }

    async fn may_start(&self, order: &Order) -> Result<(), Vec<Failure>> {
        self.try_start(order).await
    }

    fn usual_type(&self) -> Option<&'static str> {
        Some(USUAL)
    }

    async fn everything(&self, region: &str) -> Result<Vec<Seen>, Failure> {
        in_colab(region)?;
        self.all_sessions().await
    }

    async fn find(&self, tag: &RecordId, region: &str) -> Result<Vec<Machine>, Failure> {
        in_colab(region)?;
        Ok(self.find_by(tag).await?.into_iter().collect())
    }

    async fn may_still_come(&self, tag: &RecordId, region: &str) -> Result<bool, Failure> {
        in_colab(region)?;
        self.may_come_for(tag).await
    }

    async fn look(&self, id: &str) -> Result<Option<Machine>, Failure> {
        self.look_for(id).await
    }

    async fn address(&self, _id: &str) -> Result<Option<Address>, Failure> {
        Err(self.cannot("be reached over ssh. anyrig works there through Jupyter"))
    }

    fn inside(&self) -> Option<Inside> {
        Some(INSIDE)
    }

    async fn ends_from_inside(&self, id: &str) -> Result<bool, Failure> {
        // Every session may use Google's own call for it. Whether it would work in this one says the test inside.
        Ok(self.caller.runtime(id).await?.is_some())
    }

    fn offers_stay(&self) -> SignedDuration {
        // Google changes what an account may ask for without a word.
        SignedDuration::from_hours(1)
    }

    /// What an hour costs in dollars goes by the person's own rate, which nobody knows here. In units it stands in this
    /// program for each machine, so it cannot rise after the start.
    async fn lasts_until(&self, id: &str, end: Timestamp, _most: Usd) -> Result<(), Failure> {
        self.may_go_on(id, end).await
    }

    async fn why_gone(&self, _id: &str) -> Result<WhyGone, Failure> {
        // Colab gives no reason, so "probably" stands in the only one that can be seen from here.
        let is_empty = matches!(self.caller.units().await, Ok(units) if units.left < NEARLY_NONE);
        let word = if is_empty {
            "probably out of units"
        } else {
            "Colab does not say why"
        };
        Ok(WhyGone::CannotTell(Some(word.to_owned())))
    }

    /// One list, however many they are.
    async fn look_many(&self, region: &str, ids: &[String]) -> Result<Vec<Machine>, Failure> {
        in_colab(region)?;
        self.look_for_all(ids).await
    }

    async fn mark_proved(&self, id: &str) -> Result<(), Failure> {
        self.finish_start(id).await
    }

    async fn end(&self, id: &str, _parts: &[String]) -> Result<(), Failure> {
        // A session has no parts of its own, so nothing else is left to delete.
        self.end_session(id).await
    }

    async fn is_gone(&self, id: &str, _: &[String], since: Timestamp) -> Result<bool, Failure> {
        self.is_over(id, since).await
    }

    fn billing(&self) -> Option<&dyn Billing> {
        Some(self)
    }

    async fn link(&self, id: &str) -> Result<Option<Box<dyn Link>>, Failure> {
        look::known(id)?;
        let link = jupyter::link(self.doors(), id.to_owned(), self.place);
        Ok(Some(link))
    }

    async fn blocked(&self) -> Result<Option<Blocked>, Failure> {
        self.sign_of_a_block().await
    }

    async fn unblock(&self, seen: &Blocked) -> Result<(), Failure> {
        self.lift_block(seen).await
    }

    fn identity(&self) -> Identity {
        Identity::ByProvider
    }

    fn limits(&self) -> Limits {
        Limits {
            longest: Some(self.longest()),
            ..LIMITS
        }
    }

    fn sign_in(&self) -> Option<SignIn> {
        self.caller.login.sign_in()
    }
}
