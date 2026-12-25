//! Every call is passed on, for the right purpose, and slows the others down when it was one too many.

use std::sync::{Arc, Mutex};

use anyrig_base::budget::purpose;
use anyrig_provider_contract::{Balance, Bill, Keys, Notice, OwnEnd, PricePoint, Quota, Region};
use anyrig_provider_contract::{Reservation, Wishes};
use anyrig_types::server::Capacity;
use jiff::civil::Date;

use super::*;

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

/// A call that is missing here would take its answer from the interface, which is "cannot" or "nothing", and a
/// provider that can do it would never be asked.
#[test]
fn every_call_of_the_interface_reaches_the_provider() {
    let here = include_str!("../polite.rs");
    let market = include_str!("market.rs");
    let all = [
        (
            "Provider",
            include_str!("../../../contract/src/lib.rs"),
            here,
            30,
        ),
        (
            "Market",
            include_str!("../../../contract/src/market.rs"),
            market,
            5,
        ),
        (
            "Billing",
            include_str!("../../../contract/src/billing.rs"),
            market,
            3,
        ),
    ];
    for (name, interface, here, least) in all {
        let wanted = functions(interface, &format!("pub trait {name}"));
        let here = functions(here, &format!("impl {name} for Polite"));
        assert!(wanted.len() > least, "the interface was read: {wanted:?}");
        let missing: Vec<_> = wanted.iter().filter(|name| !here.contains(name)).collect();
        assert!(missing.is_empty(), "not passed on: {missing:?}");
    }
}

/// Writes down what each call was made for, and can do nothing else.
#[derive(Clone, Default)]
struct Recorder(Arc<Mutex<Vec<(&'static str, Purpose)>>>);

impl Recorder {
    fn heard<T>(&self, call: &'static str) -> Result<T, Failure> {
        self.0.lock().expect("the list").push((call, purpose()));
        Err(Failure::new(FailureKind::Unsupported, call))
    }
}

#[async_trait]
impl Provider for Recorder {
    fn name(&self) -> &'static str {
        "recorder"
    }
    fn abilities(&self) -> Abilities {
        Abilities {
            starts_and_ends: true,
            own_end: OwnEnd::ByTimerInside,
            end_moves: true,
            bills_after_own_end: false,
            takes_keys: true,
        }
    }
    async fn account_id(&self) -> Result<String, Failure> {
        self.heard("account_id")
    }
    async fn offers(&self, _: &str) -> Result<Vec<Offer>, Failure> {
        self.heard("offers")
    }
    async fn start(&self, _: &Order) -> Result<Machine, Failure> {
        self.heard("start")
    }
    async fn may_start(&self, _: &Order) -> Result<(), Vec<Failure>> {
        self.heard("may_start").map_err(|why| vec![why])
    }
    async fn everything(&self, _: &str) -> Result<Vec<Seen>, Failure> {
        self.heard("everything")
    }
    async fn find(&self, _: &RecordId, _: &str) -> Result<Vec<Machine>, Failure> {
        self.heard("find")
    }
    async fn look(&self, _: &str) -> Result<Option<Machine>, Failure> {
        self.heard("look")
    }
    async fn address(&self, _: &str) -> Result<Option<Address>, Failure> {
        self.heard("address")
    }
    async fn prove_end(&self, _: &str) -> Result<Option<Timestamp>, Failure> {
        self.heard("prove_end")
    }
    async fn move_end(&self, _: &str, _: Timestamp) -> Result<(), Failure> {
        self.heard("move_end")
    }
    async fn ends_when_off(&self, _: &str, _: &[String]) -> Result<bool, Failure> {
        self.heard("ends_when_off")
    }
    async fn ends_from_inside(&self, _: &str) -> Result<bool, Failure> {
        self.heard("ends_from_inside")
    }
    async fn lasts_until(&self, _: &str, _: Timestamp, _: Usd) -> Result<(), Failure> {
        self.heard("lasts_until")
    }
    async fn note_end(&self, _: &str, _: Timestamp) -> Result<(), Failure> {
        self.heard("note_end")
    }
    async fn why_gone(&self, _: &str) -> Result<WhyGone, Failure> {
        self.heard("why_gone")
    }
    async fn look_many(&self, _: &str, _: &[String]) -> Result<Vec<Machine>, Failure> {
        self.heard("look_many")
    }
    async fn mark_proved(&self, _: &str) -> Result<(), Failure> {
        self.heard("mark_proved")
    }
    async fn end(&self, _: &str, _: &[String]) -> Result<(), Failure> {
        self.heard("end")
    }
    async fn is_gone(&self, _: &str, _: &[String], _: Timestamp) -> Result<bool, Failure> {
        self.heard("is_gone")
    }
    async fn link(&self, _: &str) -> Result<Option<Box<dyn link::Link>>, Failure> {
        self.heard("link")
    }
    fn market(&self) -> Option<&dyn Market> {
        Some(self)
    }
    fn billing(&self) -> Option<&dyn Billing> {
        Some(self)
    }
}

#[async_trait]
impl Market for Recorder {
    async fn regions(&self) -> Result<Vec<Region>, Failure> {
        self.heard("regions")
    }
    async fn quotas(&self, _: &str) -> Result<Vec<Quota>, Failure> {
        self.heard("quotas")
    }
    async fn reservations(&self, _: &str) -> Result<Vec<Reservation>, Failure> {
        self.heard("reservations")
    }
    async fn price_history(
        &self,
        _: &str,
        _: &str,
        _: Timestamp,
    ) -> Result<Vec<PricePoint>, Failure> {
        self.heard("price_history")
    }
    async fn notice(&self, _: &str) -> Result<Notice, Failure> {
        self.heard("notice")
    }
    async fn beside(&self, _: &str) -> Result<anyrig_provider_contract::Beside, Failure> {
        self.heard("beside")
    }
}

#[async_trait]
impl Billing for Recorder {
    async fn balances(&self) -> Result<Vec<Balance>, Failure> {
        self.heard("balances")
    }
    async fn bill(&self, _: Date, _: Date) -> Result<Bill, Failure> {
        self.heard("bill")
    }
}

fn order() -> Order {
    Order {
        tag: RecordId::from_parts(1, [1; 10]),
        name: "demo".to_owned(),
        project: None,
        server_type: "small".to_owned(),
        region: "here-1".to_owned(),
        capacity: Capacity::OnDemand,
        end: Timestamp::UNIX_EPOCH,
        keys: Keys {
            login: String::new(),
            host: String::new(),
        },
        boot: String::new(),
        wishes: Wishes::default(),
    }
}

/// What a server's end needs never waits for the count of calls, and only what looks around is held back first. A new
/// call of the interface has to be sorted here too.
#[tokio::test]
async fn every_call_says_what_it_is_made_for() {
    let recorder = Recorder::default();
    let polite = Polite {
        inner: Box::new(recorder.clone()),
        manners: Manners::default(),
        patience: Duration::ZERO,
    };
    let (its, now, tag) = (&polite as &dyn Provider, Timestamp::UNIX_EPOCH, order().tag);
    let _ = its.account_id().await;
    let _ = its.find(&tag, "").await;
    let _ = its.look("").await;
    let _ = its.address("").await;
    let _ = its.prove_end("").await;
    let _ = its.move_end("", now).await;
    let _ = its.ends_when_off("", &[]).await;
    let _ = its.ends_from_inside("").await;
    let _ = its.lasts_until("", now, Usd::ZERO).await;
    let _ = its.note_end("", now).await;
    let _ = its.mark_proved("").await;
    let _ = its.end("", &[]).await;
    let _ = its.is_gone("", &[], now).await;
    let _ = its.link("").await;
    let for_ends = std::mem::take(&mut *recorder.0.lock().expect("the list"));
    assert_eq!(for_ends.len(), 14);
    assert!(
        for_ends.iter().all(|(_, why)| *why == Purpose::End),
        "{for_ends:?}"
    );

    let _ = its.start(&order()).await;
    let _ = its.may_start(&order()).await;
    let changes = std::mem::take(&mut *recorder.0.lock().expect("the list"));
    assert_eq!(
        changes,
        [("start", Purpose::Change), ("may_start", Purpose::Change)]
    );

    let _ = its.offers("").await;
    let _ = its.everything("").await;
    let _ = its.why_gone("").await;
    let _ = its.look_many("", &[]).await;
    let market = its.market().expect("a market");
    let _ = market.regions().await;
    let _ = market.quotas("").await;
    let _ = market.reservations("").await;
    let _ = market.price_history("", "", now).await;
    let _ = market.notice("").await;
    let _ = market.beside("").await;
    let billing = its.billing().expect("a bill");
    let _ = billing.balances().await;
    let _ = billing.bill(Date::ZERO, Date::ZERO).await;
    let looks = recorder.0.lock().expect("the list").clone();
    assert_eq!(looks.len(), 12);
    assert!(
        looks.iter().all(|(_, why)| *why == Purpose::Look),
        "{looks:?}"
    );

    let interface = include_str!("../../../contract/src/lib.rs");
    let calls = interface
        .lines()
        .skip_while(|line| !line.starts_with("pub trait Provider"));
    let calls = calls.take_while(|line| *line != "}");
    let calls = calls
        .filter(|line| line.starts_with("    async fn "))
        .count();
    assert_eq!(
        calls,
        14 + 2 + 4,
        "each call that takes time is sorted above"
    );
}

#[cfg(feature = "fake")]
mod with_the_fake {
    use std::time::Instant;

    use anyrig_base::home::Home;
    use anyrig_fake::{Fake, Operation, REGION, Trouble};

    use super::*;

    fn polite(home: &Home, patience: Duration) -> Polite {
        Polite {
            inner: Box::new(Fake::at(home.root())),
            manners: Manners::of(home, "fake", "default"),
            patience,
        }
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
        assert!(one.manners.rest() > Duration::ZERO);
        let gone = one.is_gone("server-9", &[], Timestamp::UNIX_EPOCH).await;
        assert_eq!(gone, Ok(true));
        assert!(
            one.manners.rest() > Duration::ZERO,
            "what an end needs did not wait"
        );
        let (began, rest) = (Instant::now(), one.manners.rest());
        one.offers(REGION).await.expect("a list");
        assert!(began.elapsed() >= rest, "a look around did");
    }

    /// Only a person asks for a second server. A start that was refused goes back to them, whatever patience there is.
    #[tokio::test]
    async fn a_start_goes_out_once() {
        let dir = tempfile::tempdir().expect("a folder");
        let home = Home::at(&dir.path().join("home")).expect("a home");
        let one = polite(&home, Duration::from_secs(20));
        let cloud = Fake::at(home.root());
        cloud.count();
        cloud.make_trouble(Operation::Start, Trouble::TooManyRequests);
        let refused = one.start(&order()).await.expect_err("too many");
        assert_eq!(refused.kind, FailureKind::RateLimited);
        assert_eq!(cloud.calls(Operation::Start), 1);
        assert!(one.manners.rest() > Duration::ZERO, "everybody heard it");
    }
}
