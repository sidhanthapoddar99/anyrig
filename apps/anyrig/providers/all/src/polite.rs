//! Good manners towards a provider, around whichever one it is.
//!
//! "Too many requests" means that the provider did not even look at the call, so asking again is safe for every
//! one of them. All programs of this home hear of it at once and slow down together. Only what looks around
//! waits for that: a call that a server's end needs goes at once.

use std::{ffi::OsString, time::Duration};

use anyrig_base::{pace::Pace, random};
use anyrig_provider_contract::{
    Abilities, Address, Billing, Boot, Buckets, Does, Ends, Failure, FailureKind, Images, Inside,
    Machine, Market, NoticeCheck, Offer, Order, Provider, Registry, Seen, Tool, WhyGone, link,
};
use anyrig_types::{id::RecordId, money::Usd};
use async_trait::async_trait;
use jiff::{SignedDuration, Timestamp};
use tokio::time::sleep;

/// The first pause before a call is made again. Each one after it is twice as long.
const PAUSE: Duration = Duration::from_millis(250);
/// The longest that somebody who only looks around waits for the others.
const AT_MOST: Duration = Duration::from_secs(if crate::HAS_FAKE { 2 } else { 20 });

pub(crate) struct Polite {
    pub(crate) inner: Box<dyn Provider>,
    pub(crate) pace: Pace,
    /// How long one call is made again while there are too many. An adapter that does this by itself needs no
    /// more of it here.
    pub(crate) patience: Duration,
}

impl Polite {
    /// Waits until everybody may look around again. When that takes too long it is the provider's refusal, and it
    /// comes at once: an answer from before is then better than none.
    async fn looks_around(&self) -> Result<(), Failure> {
        let mut waited = Duration::ZERO;
        loop {
            let rest = self.pace.rest();
            if rest.is_zero() {
                return Ok(());
            }
            if waited + rest > AT_MOST {
                let what = format!(
                    "{} asked anyrig to slow down, and looking around waits until that is over",
                    self.name()
                );
                return Err(Failure::new(FailureKind::RateLimited, what));
            }
            sleep(rest).await;
            waited += rest;
        }
    }
}

/// Makes this call, and makes it again while the provider says that there are too many.
macro_rules! again {
    ($self:ident, $method:ident ( $($argument:expr),* )) => {{
        let (mut pause, mut waited) = (PAUSE, Duration::ZERO);
        loop {
            let answer = $self.inner.$method($($argument),*).await;
            match answer {
                Err(failure) if failure.kind == FailureKind::RateLimited => {
                    $self.pace.told();
                    if waited >= $self.patience {
                        break Err(failure);
                    }
                }
                answer => break answer,
            }
            // Programs that were refused together do not come back together.
            let part = random::bytes::<1>().map_or(255, |[byte]| byte);
            let now = pause / 2 + pause.mul_f64(f64::from(part) / 510.0);
            sleep(now).await;
            waited += now;
            pause = (pause * 2).min(Duration::from_secs(8));
        }
    }};
}

#[async_trait]
impl Provider for Polite {
    fn name(&self) -> &'static str {
        self.inner.name()
    }

    fn profile(&self) -> Option<&str> {
        self.inner.profile()
    }

    fn abilities(&self) -> Abilities {
        self.inner.abilities()
    }

    async fn account_id(&self) -> Result<String, Failure> {
        again!(self, account_id())
    }

    async fn offers(&self, region: &str) -> Result<Vec<Offer>, Failure> {
        self.looks_around().await?;
        again!(self, offers(region))
    }

    /// Where the provider counts how often an account asks for a start, each one that it refuses counts too, and
    /// asking on and on is what gets an account blocked. So there it is asked once, however patient the rest is.
    async fn start(&self, order: &Order) -> Result<Machine, Failure> {
        let limits = self.inner.limits();
        if limits.starts_an_hour.is_none() && limits.starts_a_day.is_none() {
            return again!(self, start(order));
        }
        let answer = self.inner.start(order).await;
        if matches!(&answer, Err(failure) if failure.kind == FailureKind::RateLimited) {
            self.pace.told();
        }
        answer
    }

    async fn may_start(&self, order: &Order) -> Result<(), Vec<Failure>> {
        self.looks_around().await.map_err(|failure| vec![failure])?;
        self.inner.may_start(order).await
    }

    fn usual_type(&self) -> Option<&'static str> {
        self.inner.usual_type()
    }

    async fn everything(&self, region: &str) -> Result<Vec<Seen>, Failure> {
        self.looks_around().await?;
        again!(self, everything(region))
    }

    async fn find(&self, tag: &RecordId, region: &str) -> Result<Vec<Machine>, Failure> {
        again!(self, find(tag, region))
    }

    async fn may_still_come(&self, tag: &RecordId, region: &str) -> Result<bool, Failure> {
        again!(self, may_still_come(tag, region))
    }

    async fn look(&self, id: &str) -> Result<Option<Machine>, Failure> {
        again!(self, look(id))
    }

    async fn address(&self, id: &str) -> Result<Option<Address>, Failure> {
        again!(self, address(id))
    }

    fn address_moves(&self) -> bool {
        self.inner.address_moves()
    }

    async fn prove_end(&self, id: &str) -> Result<Option<Timestamp>, Failure> {
        again!(self, prove_end(id))
    }

    async fn move_end(&self, id: &str, end: Timestamp) -> Result<(), Failure> {
        again!(self, move_end(id, end))
    }

    async fn ends_when_off(&self, id: &str, parts: &[String]) -> Result<bool, Failure> {
        again!(self, ends_when_off(id, parts))
    }

    fn inside(&self) -> Option<Inside> {
        self.inner.inside()
    }

    async fn ends_from_inside(&self, id: &str) -> Result<bool, Failure> {
        again!(self, ends_from_inside(id))
    }

    async fn lasts_until(&self, id: &str, end: Timestamp, most: Usd) -> Result<(), Failure> {
        again!(self, lasts_until(id, end, most))
    }

    async fn note_end(&self, id: &str, end: Timestamp) -> Result<(), Failure> {
        again!(self, note_end(id, end))
    }

    fn boots_with(&self) -> Boot {
        self.inner.boots_with()
    }

    fn ends(&self) -> Ends {
        self.inner.ends()
    }

    fn moves_before(&self) -> SignedDuration {
        self.inner.moves_before()
    }

    fn offers_stay(&self) -> SignedDuration {
        self.inner.offers_stay()
    }

    fn is_strangers_machine(&self) -> bool {
        self.inner.is_strangers_machine()
    }

    fn notice_check(&self) -> Option<NoticeCheck> {
        self.inner.notice_check()
    }

    async fn why_gone(&self, id: &str) -> Result<WhyGone, Failure> {
        again!(self, why_gone(id))
    }

    async fn look_many(&self, region: &str, ids: &[String]) -> Result<Vec<Machine>, Failure> {
        again!(self, look_many(region, ids))
    }

    async fn mark_proved(&self, id: &str) -> Result<(), Failure> {
        again!(self, mark_proved(id))
    }

    async fn end(&self, id: &str, parts: &[String]) -> Result<(), Failure> {
        again!(self, end(id, parts))
    }

    async fn is_gone(&self, id: &str, parts: &[String], since: Timestamp) -> Result<bool, Failure> {
        again!(self, is_gone(id, parts, since))
    }

    fn tool(&self, region: Option<&str>) -> Option<Tool> {
        self.inner.tool(region)
    }

    fn does(&self, words: &[OsString]) -> Does {
        self.inner.does(words)
    }

    fn billing(&self) -> Option<&dyn Billing> {
        self.inner.billing()
    }

    fn market(&self) -> Option<&dyn Market> {
        self.inner.market()
    }

    fn buckets(&self) -> Option<&dyn Buckets> {
        self.inner.buckets()
    }

    fn images(&self) -> Option<&dyn Images> {
        self.inner.images()
    }

    fn registry(&self) -> Option<&dyn Registry> {
        self.inner.registry()
    }

    async fn link(&self, id: &str) -> Result<Option<Box<dyn link::Link>>, Failure> {
        again!(self, link(id))
    }

    fn identity(&self) -> link::Identity {
        self.inner.identity()
    }

    fn limits(&self) -> link::Limits {
        self.inner.limits()
    }

    fn sign_in(&self) -> Option<link::SignIn> {
        self.inner.sign_in()
    }

    async fn blocked(&self) -> Result<Option<link::Blocked>, Failure> {
        again!(self, blocked())
    }

    async fn unblock(&self, seen: &link::Blocked) -> Result<(), Failure> {
        again!(self, unblock(seen))
    }

    fn cannot(&self, what: &str) -> Failure {
        self.inner.cannot(what)
    }
}

#[cfg(test)]
mod passed_on {
    /// The names of the functions between the line that begins with `from` and the next one that is a bare `}`.
    fn functions(source: &'static str, from: &str) -> Vec<&'static str> {
        let lines = source.lines().skip_while(|line| !line.starts_with(from));
        let lines = lines.take_while(|line| *line != "}");
        let names = lines.filter_map(|line| line.strip_prefix("    "));
        let names = names.map(|line| line.strip_prefix("async ").unwrap_or(line));
        let names = names.filter_map(|line| line.strip_prefix("fn "));
        names
            .filter_map(|line| line.split(['(', '<']).next())
            .collect()
    }

    /// A call that is missing here would take its answer from the interface, which is "cannot" or "nothing", and
    /// a provider that can do it would never be asked.
    #[test]
    fn every_call_of_the_interface_reaches_the_provider() {
        let interface = include_str!("../../contract/src/lib.rs");
        let wanted = functions(interface, "pub trait Provider");
        let here = functions(include_str!("polite.rs"), "impl Provider for Polite");
        assert!(wanted.len() > 30, "the interface was read: {wanted:?}");
        let missing: Vec<_> = wanted.iter().filter(|name| !here.contains(name)).collect();
        assert!(missing.is_empty(), "not passed on: {missing:?}");
    }
}

#[cfg(all(test, feature = "fake"))]
mod tests {
    use std::time::Instant;

    use anyrig_base::{clock::Clock, home::Home};
    use anyrig_fake::{Fake, Operation, REGION, Trouble};
    use anyrig_provider_contract::{Keys, Wishes};
    use anyrig_types::server::Capacity;

    use super::*;

    fn around(home: &Home, inner: Box<dyn Provider>, patience: Duration) -> Polite {
        Polite {
            pace: Pace::of(home, inner.name(), "default"),
            inner,
            patience,
        }
    }

    fn polite(home: &Home, patience: Duration) -> Polite {
        around(home, Box::new(Fake::at(home.root())), patience)
    }

    fn order(server_type: &str, region: &str, now: Timestamp) -> Order {
        Order {
            tag: random::record_id(now).expect("an ID"),
            name: "trial".to_owned(),
            project: None,
            server_type: server_type.to_owned(),
            region: region.to_owned(),
            capacity: Capacity::OnDemand,
            end: now + SignedDuration::from_hours(1),
            keys: Keys {
                login: String::new(),
                host: String::new(),
            },
            boot: String::new(),
            wishes: Wishes::default(),
        }
    }

    /// However patient it is with everything else.
    #[tokio::test]
    async fn a_start_is_asked_for_once_where_the_provider_counts_them() {
        let dir = tempfile::tempdir().expect("a folder");
        let home = Home::at(&dir.path().join("home")).expect("a home");
        let one = polite(&home, Duration::from_secs(20));
        let cloud = Fake::at(home.root());
        cloud.count();
        cloud.limit(1, 4, 10, 12);
        cloud.make_trouble(Operation::Start, Trouble::TooManyRequests);
        let order = order(anyrig_fake::TYPE, REGION, Clock::now(&cloud));
        let refused = one.start(&order).await.expect_err("too many");
        assert_eq!(refused.kind, FailureKind::RateLimited);
        assert_eq!(cloud.calls(Operation::Start), 1);
        assert!(one.pace.rest() > Duration::ZERO, "everybody hears it");
    }

    /// The same with the real adapter for Google Colab, in front of its stand-in.
    #[cfg(feature = "google-colab")]
    #[tokio::test]
    async fn a_refused_start_reaches_colab_once() {
        use anyrig_google_colab_stand_in::{Fault, StandIn};

        let dir = tempfile::tempdir().expect("a folder");
        let home = Home::at(&dir.path().join("home")).expect("a home");
        let stand_in = StandIn::open_shared(home.root());
        let client = dir.path().join("client.json");
        StandIn::write_client(&client);
        let (inner, patience) =
            crate::alone("google-colab", "default", Some(&client), &home).expect("opened");
        assert_eq!(patience, Duration::ZERO, "it makes its calls again itself");
        let one = around(&home, inner, Duration::from_secs(20));
        for (status, word) in [(429, "RESOURCE_EXHAUSTED"), (503, "UNAVAILABLE")] {
            let before = stand_in.count("runtimes.create");
            stand_in.fail(
                "runtimes.create",
                Fault::Refuse {
                    status,
                    word,
                    reason: None,
                    message: "too many",
                },
            );
            let now = crate::clock(home.root()).now();
            let refused = one.start(&order("t4", "colab", now)).await;
            let why = refused.expect_err("refused");
            assert_eq!(stand_in.count("runtimes.create"), before + 1, "{why}");
            // The pause after a refused start is over, and so is the time in which a lost one can still come.
            crate::clock(home.root())
                .sleep(SignedDuration::from_hours(1))
                .await;
        }
        assert_eq!(stand_in.sessions(), [] as [String; 0]);
    }

    #[tokio::test]
    async fn every_call_is_made_again_and_only_looking_around_waits_for_the_others() {
        let dir = tempfile::tempdir().expect("a folder");
        let home = Home::at(&dir.path().join("home")).expect("a home");
        let (one, two) = (
            polite(&home, Duration::from_secs(20)),
            polite(&home, Duration::ZERO),
        );
        let cloud = Fake::at(home.root());
        cloud.count();
        cloud.make_trouble(Operation::IsGone, Trouble::TooManyRequests);
        cloud.make_trouble(Operation::IsGone, Trouble::TooManyRequests);
        let gone = one.is_gone("server-9", &[], Timestamp::UNIX_EPOCH).await;
        assert_eq!(gone, Ok(true), "the third answer is one");
        assert_eq!(cloud.calls(Operation::IsGone), 3);

        // One without patience passes the word on, and everybody hears it.
        cloud.make_trouble(Operation::Find, Trouble::TooManyRequests);
        let tag = RecordId::from_parts(1, [1; 10]);
        let refused = two.find(&tag, REGION).await.expect_err("too many");
        assert_eq!(refused.kind, FailureKind::RateLimited);
        assert!(one.pace.rest() > Duration::ZERO);
        let gone = one.is_gone("server-9", &[], Timestamp::UNIX_EPOCH).await;
        assert_eq!(gone, Ok(true));
        assert!(
            one.pace.rest() > Duration::ZERO,
            "what an end needs did not wait"
        );
        let (began, rest) = (Instant::now(), one.pace.rest());
        one.offers(REGION).await.expect("a list");
        assert!(began.elapsed() >= rest, "a look around did");
    }
}
