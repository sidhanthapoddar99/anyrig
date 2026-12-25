//! Every call is passed on, for the right purpose, and slows the others down when it was one too many.

use std::sync::{Arc, Mutex};

use anyrig_base::budget::purpose;
use anyrig_provider_contract::{
    AgeRule, Balance, Bill, Bucket, ContainerImage, Content, Kept, KeptKind, Keys, Label, Link,
    Notice, Object, OwnEnd, Page, PricePoint, Quota, Region, RegistryLogin, Reservation, Way,
    Wishes,
};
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
    let storage = include_str!("storage.rs");
    let kept = include_str!("../../../contract/src/storage.rs");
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
        ("Buckets", kept, storage, 14),
        ("Images", kept, storage, 4),
        ("Registry", kept, storage, 1),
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
    async fn offers_anew(&self, _: &str) -> Result<Vec<Offer>, Failure> {
        self.heard("offers_anew")
    }
    async fn offers_with_disk(&self, _: &str, _: u32) -> Result<Vec<Offer>, Failure> {
        self.heard("offers_with_disk")
    }
    async fn offers_of(&self, _: &str, _: &str, _: Option<u32>) -> Result<Vec<Offer>, Failure> {
        self.heard("offers_of")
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
    async fn may_still_come(&self, _: &RecordId, _: &str) -> Result<bool, Failure> {
        self.heard("may_still_come")
    }
    async fn blocked(&self) -> Result<Option<link::Blocked>, Failure> {
        self.heard("blocked")
    }
    async fn unblock(&self, _: &link::Blocked) -> Result<(), Failure> {
        self.heard("unblock")
    }
    fn market(&self) -> Option<&dyn Market> {
        Some(self)
    }
    fn billing(&self) -> Option<&dyn Billing> {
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

#[async_trait]
impl Buckets for Recorder {
    async fn buckets(&self) -> Result<Vec<Bucket>, Failure> {
        self.heard("buckets")
    }
    async fn make_bucket(&self, _: &str, _: &Label) -> Result<Bucket, Failure> {
        self.heard("make_bucket")
    }
    async fn objects(&self, _: &str, _: &str, _: Option<&str>) -> Result<Page<Object>, Failure> {
        self.heard("objects")
    }
    async fn link(&self, _: &str, _: &str, _: Way, _: Timestamp) -> Result<Link, Failure> {
        self.heard("link")
    }
    async fn held_link(
        &self,
        _: &str,
        _: &str,
        _: Option<(&str, u32)>,
        _: &Content,
        _: Timestamp,
    ) -> Result<Link, Failure> {
        self.heard("held_link")
    }
    async fn delete_object(&self, _: &str, _: &str) -> Result<(), Failure> {
        self.heard("delete_object")
    }
    async fn delete_bucket(&self, _: &str) -> Result<(), Failure> {
        self.heard("delete_bucket")
    }
    async fn bucket_is_gone(&self, _: &str) -> Result<bool, Failure> {
        self.heard("bucket_is_gone")
    }
    async fn bucket_price(&self, _: &str) -> Result<Usd, Failure> {
        self.heard("bucket_price")
    }
    async fn is_private(&self, _: &str) -> Result<bool, Failure> {
        self.heard("is_private")
    }
    async fn delete_after(&self, _: &str, _: &str, _: u32) -> Result<AgeRule, Failure> {
        self.heard("delete_after")
    }
    async fn begin_pieces(&self, _: &str, _: &str) -> Result<String, Failure> {
        self.heard("begin_pieces")
    }
    async fn piece(
        &self,
        _: &str,
        _: &str,
        _: &str,
        _: u32,
        _: Timestamp,
    ) -> Result<Link, Failure> {
        self.heard("piece")
    }
    async fn finish_pieces(&self, _: &str, _: &str, _: &str, _: &[String]) -> Result<(), Failure> {
        self.heard("finish_pieces")
    }
    async fn drop_pieces(&self, _: &str, _: &str, _: &str) -> Result<(), Failure> {
        self.heard("drop_pieces")
    }
}

#[async_trait]
impl Images for Recorder {
    async fn keep(&self, _: &str, _: KeptKind, _: &Label) -> Result<Kept, Failure> {
        self.heard("keep")
    }
    async fn kept(&self, _: &str) -> Result<Vec<Kept>, Failure> {
        self.heard("kept")
    }
    async fn delete_kept(&self, _: &str, _: &[String]) -> Result<(), Failure> {
        self.heard("delete_kept")
    }
    async fn kept_is_gone(&self, _: &str, _: &[String], _: Timestamp) -> Result<bool, Failure> {
        self.heard("kept_is_gone")
    }
    async fn kept_price(&self, _: &str) -> Result<Usd, Failure> {
        self.heard("kept_price")
    }
}

#[async_trait]
impl Registry for Recorder {
    async fn registry_login(&self, _: &str) -> Result<RegistryLogin, Failure> {
        self.heard("registry_login")
    }
    async fn container_images(&self, _: &str) -> Result<Vec<ContainerImage>, Failure> {
        self.heard("container_images")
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
    let _ = its.may_still_come(&tag, "").await;
    let for_ends = std::mem::take(&mut *recorder.0.lock().expect("the list"));
    assert_eq!(for_ends.len(), 15);
    assert!(
        for_ends.iter().all(|(_, why)| *why == Purpose::End),
        "{for_ends:?}"
    );

    let _ = its.start(&order()).await;
    let _ = its.may_start(&order()).await;
    let _ = its.offers_of("", "", None).await;
    let _ = its.blocked().await;
    let sign = link::Blocked {
        since: None,
        why: String::new(),
        look: String::new(),
        mark: String::new(),
    };
    let _ = its.unblock(&sign).await;
    let changes = std::mem::take(&mut *recorder.0.lock().expect("the list"));
    let wanted = ["start", "may_start", "offers_of", "blocked", "unblock"];
    assert_eq!(changes, wanted.map(|call| (call, Purpose::Change)));

    let _ = its.offers("").await;
    let _ = its.offers_anew("").await;
    let _ = its.offers_with_disk("", 1).await;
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
    assert_eq!(looks.len(), 14);
    // Each one arrives as what it is, because a kept list in place of a new one would show nothing of the difference.
    let first = looks.iter().take(3).map(|(call, _)| *call);
    assert!(
        first.eq(["offers", "offers_anew", "offers_with_disk"]),
        "{looks:?}"
    );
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
        15 + 5 + 6,
        "each call that takes time is sorted above"
    );
}

/// What is kept bills by the month. It is never so urgent that it may take the calls that a server's end needs, also
/// where a bucket has thousands of files to delete.
#[tokio::test]
async fn what_is_kept_leaves_room_for_the_ends_of_servers() {
    let recorder = Recorder::default();
    let polite = Polite {
        inner: Box::new(recorder.clone()),
        manners: Manners::default(),
        patience: Duration::ZERO,
    };
    let its = &polite as &dyn Provider;
    let (label, now) = (label(), Timestamp::UNIX_EPOCH);
    let content = Content {
        bytes: 1,
        sha256: None,
    };
    let buckets = its.buckets().expect("buckets");
    let _ = buckets.buckets().await;
    let _ = buckets.make_bucket("", &label).await;
    let _ = buckets.objects("", "", None).await;
    let _ = buckets.link("", "", Way::Get, now).await;
    let _ = buckets.held_link("", "", None, &content, now).await;
    let _ = buckets.delete_object("", "").await;
    let _ = buckets.delete_bucket("").await;
    let _ = buckets.bucket_is_gone("").await;
    let _ = buckets.bucket_price("").await;
    let _ = buckets.is_private("").await;
    let _ = buckets.delete_after("", "", 1).await;
    let _ = buckets.begin_pieces("", "").await;
    let _ = buckets.piece("", "", "", 1, now).await;
    let _ = buckets.finish_pieces("", "", "", &[]).await;
    let _ = buckets.drop_pieces("", "", "").await;
    let images = its.images().expect("images");
    let _ = images.keep("", KeptKind::Image, &label).await;
    let _ = images.kept("").await;
    let _ = images.delete_kept("", &[]).await;
    let _ = images.kept_is_gone("", &[], now).await;
    let _ = images.kept_price("").await;
    let registry = its.registry().expect("a registry");
    let _ = registry.registry_login("").await;
    let _ = registry.container_images("").await;
    let heard = recorder.0.lock().expect("the list").clone();
    assert!(
        heard.iter().all(|(_, why)| *why == Purpose::Change),
        "{heard:?}"
    );
    let interface = include_str!("../../../contract/src/storage.rs").lines();
    let calls = interface
        .filter(|line| line.starts_with("    async fn "))
        .count();
    assert_eq!(heard.len(), calls, "each call is made above");
}

fn label() -> Label {
    Label {
        tag: order().tag,
        name: "demo".to_owned(),
        project: None,
        until: None,
    }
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
        // Whether the provider says that it counts them makes no difference.
        for (starts, counts_them) in [(1, false), (2, true)] {
            if counts_them {
                cloud.limit(1, 4, 10, 12);
            }
            cloud.make_trouble(Operation::Start, Trouble::TooManyRequests);
            let refused = one.start(&order()).await.expect_err("too many");
            assert_eq!(refused.kind, FailureKind::RateLimited);
            assert_eq!(cloud.calls(Operation::Start), starts);
            assert!(one.manners.rest() > Duration::ZERO, "everybody heard it");
        }
    }

    /// An adapter can need several requests to keep a disk, so a second try could leave a part of the first behind,
    /// and that bills. What only asks or deletes is made again.
    #[tokio::test]
    async fn what_makes_something_that_bills_goes_out_once() {
        let dir = tempfile::tempdir().expect("a folder");
        let home = Home::at(&dir.path().join("home")).expect("a home");
        let one = polite(&home, Duration::from_secs(20));
        let cloud = Fake::at(home.root());
        cloud.count();
        cloud.make_trouble(Operation::Keep, Trouble::TooManyRequests);
        let its = Provider::buckets(&one).expect("buckets");
        let refused = its.make_bucket(REGION, &label()).await;
        assert_eq!(
            refused.expect_err("too many").kind,
            FailureKind::RateLimited
        );
        assert_eq!(cloud.calls(Operation::Keep), 1);
        assert!(one.manners.rest() > Duration::ZERO, "everybody heard it");
        let server = cloud.start_by_hand("demo");
        let images = Provider::images(&one).expect("images");
        for (many, kind) in [(2, KeptKind::Snapshot), (3, KeptKind::Image)] {
            cloud.make_trouble(Operation::Keep, Trouble::TooManyRequests);
            let refused = images.keep(&server, kind, &label()).await;
            assert_eq!(
                refused.expect_err("too many").kind,
                FailureKind::RateLimited
            );
            assert_eq!(cloud.calls(Operation::Keep), many, "{kind:?}");
        }

        cloud.make_trouble(Operation::KeptPrice, Trouble::TooManyRequests);
        let price = its.bucket_price(REGION).await.expect("a price");
        assert!(price > Usd::ZERO);
        assert_eq!(cloud.calls(Operation::KeptPrice), 2);
    }

    /// A person said yes to the price of one question. What costs nothing is asked again.
    #[tokio::test]
    async fn a_bill_that_costs_money_is_asked_for_once() {
        let dir = tempfile::tempdir().expect("a folder");
        let home = Home::at(&dir.path().join("home")).expect("a home");
        let one = polite(&home, Duration::from_secs(20));
        let cloud = Fake::at(home.root());
        let billing = one.billing().expect("a bill");
        assert!(billing.price_of_asking() > Usd::ZERO);
        cloud.count();
        cloud.make_trouble(Operation::Bill, Trouble::TooManyRequests);
        let day = |text: &str| text.parse::<Date>().expect("a day");
        let bill = billing.bill(day("2026-01-01"), day("2026-02-01")).await;
        assert_eq!(bill.expect_err("too many").kind, FailureKind::RateLimited);
        assert_eq!(cloud.calls(Operation::Bill), 1);
        assert!(one.manners.rest() > Duration::ZERO, "everybody heard it");
        cloud.make_trouble(Operation::Balances, Trouble::TooManyRequests);
        billing.balances().await.expect("the second answer is one");
        assert_eq!(cloud.calls(Operation::Balances), 2);
    }
}

/// The real adapter for Google Colab, in front of its stand-in.
#[cfg(all(feature = "fake", feature = "google-colab"))]
mod with_colab {
    use std::time::Instant;

    use anyrig_base::home::Home;
    use anyrig_google_colab_stand_in::{Fault, StandIn};

    use super::*;

    struct Rig {
        home: Home,
        google: StandIn,
        polite: Polite,
        _dir: tempfile::TempDir,
    }

    /// With patience of its own around the adapter, which it must not use for a start.
    fn rig() -> Rig {
        let dir = tempfile::tempdir().expect("a folder");
        let home = Home::at(&dir.path().join("home")).expect("a home");
        let google = StandIn::open_shared(home.root());
        let client = dir.path().join("client.json");
        StandIn::write_client(&client);
        let opened = crate::alone("google-colab", "default", Some(&client), &home);
        let (inner, patience) = opened.expect("opened");
        assert_eq!(patience, Duration::ZERO, "it makes its calls again itself");
        let polite = Polite {
            inner,
            manners: Manners::of(&home, "google-colab", "default"),
            patience: Duration::from_secs(20),
        };
        Rig {
            home,
            google,
            polite,
            _dir: dir,
        }
    }

    impl Rig {
        /// Too many requests, for longer than a look waits. Each word that comes after the one before is over doubles
        /// the time.
        async fn held_up(&self) {
            while self.polite.manners.rest() < AT_MOST {
                tokio::time::sleep(self.polite.manners.rest()).await;
                self.polite.manners.slow_down();
            }
        }
    }

    fn a_session(now: Timestamp) -> Order {
        Order {
            tag: random::record_id(now).expect("an ID"),
            server_type: "t4".to_owned(),
            region: "colab".to_owned(),
            end: now + SignedDuration::from_hours(1),
            ..order()
        }
    }

    #[tokio::test]
    async fn a_refused_start_reaches_colab_once() {
        let rig = rig();
        let clock = crate::clock(rig.home.root());
        for (status, word) in [
            (429, "RESOURCE_EXHAUSTED"),
            (503, "UNAVAILABLE"),
            (401, "UNAUTHENTICATED"),
        ] {
            let before = rig.google.count("runtimes.create");
            let refuse = Fault::Refuse {
                status,
                word,
                reason: None,
                message: "too many",
            };
            rig.google.fail("runtimes.create", refuse);
            let refused = rig.polite.start(&a_session(clock.now())).await;
            let why = refused.expect_err("refused");
            assert_eq!(rig.google.count("runtimes.create"), before + 1, "{why}");
            // The pause after a refused start is over, and so is the time in which a lost one can still come.
            clock.sleep(SignedDuration::from_hours(1)).await;
        }
        assert_eq!(rig.google.sessions(), [] as [String; 0]);
    }

    /// What runs uses units. So neither the word that there were too many requests nor a Google that does not say
    /// whose login it is holds up an end or its proof.
    #[tokio::test]
    async fn an_end_and_its_proof_wait_for_nobody() {
        let rig = rig();
        let clock = crate::clock(rig.home.root());
        let started = rig.polite.start(&a_session(clock.now())).await;
        let id = started.expect("started").id;
        clock.sleep(SignedDuration::from_hours(1)).await;
        // The token is an old one by now, so a new one is asked about.
        rig.google.fail("tokeninfo", Fault::Silent);
        rig.held_up().await;
        let (now, began) = (clock.now(), Instant::now());
        rig.polite.end(&id, &[]).await.expect("ended");
        let is_gone = rig.polite.is_gone(&id, &[], now).await;
        assert_eq!(is_gone, Ok(true));
        assert!(rig.google.sessions().is_empty());
        // The one question about the login gets five seconds, and nothing else takes any.
        assert!(began.elapsed() < Duration::from_secs(9), "{began:?}");
        assert!(
            !rig.polite.manners.rest().is_zero(),
            "the word still stands"
        );
        // On a busy computer the end can have taken so long that a look would wait for what is left.
        rig.held_up().await;
        let look = rig.polite.everything("colab").await;
        assert_eq!(look.expect_err("a look").kind, FailureKind::RateLimited);
    }
}
