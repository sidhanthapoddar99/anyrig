//! A start gives one server with its end, or it says that something may run. Never a third thing.

use anyrig_base::manners::Manners;
use anyrig_provider_contract::{Failure, FailureKind, Provider};
use anyrig_types::money::Usd;
use base64::{Engine, engine::general_purpose::STANDARD};
use jiff::SignedDuration;

use super::{
    Bench, HOST_KEY, KEY,
    console::{Break, DSEQ, OWNER},
    tag,
};

const TIME: SignedDuration = SignedDuration::from_hours(3);

/// What goes wrong in a start.
type Breaks<'a> = &'a dyn Fn(&Bench);

async fn fails(bench: &Bench) -> Failure {
    let order = bench.order("cpu.2", TIME);
    bench.akash.start(&order).await.expect_err("no server")
}

fn is_closed(bench: &Bench) -> bool {
    bench.see(|world| {
        world
            .there
            .as_ref()
            .is_some_and(|there| there.closed.is_some())
    })
}

#[tokio::test]
async fn a_start_gives_a_server_that_ends_before_its_money_does() {
    let bench = Bench::new();
    let order = bench.order("cpu.2", TIME);
    let made = bench.akash.start(&order).await.expect("a server");
    assert_eq!(made.id, format!("{OWNER}/{DSEQ}"));
    assert_eq!((made.tag.as_ref(), made.pending), (Some(&order.tag), true));
    // The cheapest came last, at 10.5 coins a block.
    assert_eq!(made.price_per_hour, Some(Usd::from_micros(6_930)));
    let end = bench.akash.prove_end(&made.id).await.expect("an answer");
    assert!(end.expect("an end") <= order.end);
    let address = bench.akash.address(&made.id).await.expect("an answer");
    assert_eq!(address.expect("an address").port, 31022);

    bench.akash.mark_proved(&made.id).await.expect("marked");
    let found = bench.akash.find(&tag(), "anywhere").await.expect("a list");
    assert_eq!(found.len(), 1);
    assert!(!found[0].pending);
    bench.see(|world| {
        let there = world.there.as_ref().expect("a deployment");
        assert_eq!((world.creates, there.hours), (1, Some(2)));
        assert_eq!(world.keys_in_public, 0);
        // The private key goes only into the variable that is sealed.
        let key = STANDARD.encode(HOST_KEY);
        assert_eq!(there.definition.to_string().matches(&key).count(), 1);
    });
}

#[tokio::test]
async fn the_shortest_and_the_longest_time_that_are_named_hold_a_moment_later() {
    let ends = Bench::new().akash.ends();
    let longest = ends.longest.expect("there is one");
    for (time, hours) in [(ends.shortest, 1), (longest, 48)] {
        let bench = Bench::new();
        let order = bench.order("cpu.2", time);
        bench.hands.turn(SignedDuration::from_secs(5));
        let made = bench.akash.start(&order).await.expect("a server");
        let end = bench.akash.prove_end(&made.id).await.expect("an answer");
        assert!(end.expect("an end") <= order.end);
        let given = bench.see(|world| world.there.as_ref().and_then(|there| there.hours));
        assert_eq!(given, Some(hours));
    }
}

#[tokio::test]
async fn no_lease_costs_more_than_a_person_agreed_to() {
    let bench = Bench::new();
    let mut order = bench.order("cpu.2", TIME);
    // The price list says more. Two of the three bids are above this, and the third is at 10.5 coins a block.
    order.wishes.most_per_hour = Some(Usd::from_micros(7_260));
    let made = bench.akash.start(&order).await.expect("a server");
    assert_eq!(made.price_per_hour, Some(Usd::from_micros(6_930)));

    let bench = Bench::new();
    let mut order = bench.order("cpu.2", TIME);
    order.wishes.most_per_hour = Some(Usd::from_micros(6_600));
    let why = bench.akash.start(&order).await.expect_err("too dear");
    assert_eq!(why.kind, FailureKind::NoCapacity);
    assert!(is_closed(&bench));
}

#[tokio::test]
async fn a_start_whose_answer_was_lost_is_found_again_by_its_tag() {
    for (cut, count) in [(Break::CutBefore, 0), (Break::CutAfter, 1)] {
        let bench = Bench::new();
        bench.see(|world| world.breaks.push(("POST", "/v1/deployments", cut, false)));
        // The check of a try has the same start of its path, and a start does not ask for it.
        let why = fails(&bench).await;
        assert!(why.may_have_happened(), "{cut:?}: {why}");
        assert_eq!(bench.see(|world| world.creates), count);
        let found = bench.akash.find(&tag(), "anywhere").await.expect("a list");
        assert_eq!(found.len(), count as usize, "{cut:?}");
        assert!(found.iter().all(|one| one.pending));
    }
}

#[tokio::test]
async fn a_start_that_cannot_go_on_leaves_nothing_open() {
    let nobody = |bench: &Bench| bench.see(|world| world.has_bids = false);
    let no_limit = |bench: &Bench| bench.see(|world| world.forgets_limit = true);
    let bad_document = |bench: &Bench| {
        let what = Break::Say(422, "provider_manifest_invalid");
        bench.see(|world| world.breaks.push(("POST", "/v1/leases", what, false)));
    };
    let undelivered = |bench: &Bench| {
        let what = Break::Say(502, "manifest_not_delivered");
        bench.see(|world| world.breaks.push(("POST", "/v1/leases", what, true)));
    };
    let dropped = |bench: &Bench| bench.see(|world| world.drops_leases = true);
    let cases: [(&str, Breaks<'_>); 5] = [
        ("nobody bids", &nobody),
        ("the limit is not there", &no_limit),
        ("the document is wrong", &bad_document),
        ("the document does not arrive", &undelivered),
        ("the lease is closed at once", &dropped),
    ];
    for (name, breaks) in cases {
        let bench = Bench::new();
        breaks(&bench);
        let why = fails(&bench).await;
        assert!(!why.may_have_happened(), "{name}: {why}");
        let had_lease =
            bench.see(|world| world.there.as_ref().is_some_and(|its| its.lease.is_some()));
        assert_eq!(why.has_run, had_lease, "only a lease bills: {name}: {why}");
        assert_eq!(had_lease, name.starts_with("the lease"), "{name}");
        assert!(is_closed(&bench), "{name}");
    }
}

#[tokio::test]
async fn a_deployment_that_cannot_be_closed_is_said_to_run() {
    let bench = Bench::new();
    bench.see(|world| {
        world.has_bids = false;
        world
            .breaks
            .push(("DELETE", "/v1/deployments", Break::Say(500, ""), true));
    });
    let why = fails(&bench).await;
    assert!(why.may_have_happened());
    assert!(why.message.contains(DSEQ), "{why}");
    assert!(!is_closed(&bench));
}

#[tokio::test]
async fn a_lost_lease_is_never_made_twice() {
    for cut in [Break::CutBefore, Break::CutAfter] {
        let bench = Bench::new();
        bench.see(|world| world.breaks.push(("POST", "/v1/leases", cut, false)));
        let order = bench.order("cpu.2", TIME);
        let made = bench.akash.start(&order).await.expect("a server");
        assert_eq!(
            made.price_per_hour,
            Some(Usd::from_micros(6_930)),
            "{cut:?}"
        );
    }
}

#[tokio::test]
async fn a_provider_that_does_not_answer_makes_way_for_the_next() {
    let bench = Bench::new();
    let gone = Break::Say(502, "provider_unreachable");
    bench.see(|world| world.breaks.push(("POST", "/v1/leases", gone, false)));
    let order = bench.order("cpu.2", TIME);
    let made = bench.akash.start(&order).await.expect("a server");
    assert_eq!(made.price_per_hour, Some(Usd::from_micros(13_530)));
}

#[tokio::test]
async fn nothing_is_asked_for_that_cannot_be_paid_or_held() {
    let poor = Bench::new();
    poor.see(|world| world.credits = "5100000");
    let why = fails(&poor).await;
    assert_eq!(why.kind, FailureKind::NotSetUp);
    assert_eq!(poor.see(|world| world.creates), 0);

    // An answer that says nothing is no sign of a server when none was asked for.
    let mute = Bench::new();
    let what = Break::Say(418, "");
    mute.see(|world| {
        world
            .breaks
            .push(("GET", "/v1/wallet-balances", what, true))
    });
    assert!(!fails(&mute).await.may_have_happened());
    assert_eq!(mute.see(|world| world.creates), 0);

    let bench = Bench::new();
    for (server_type, time) in [
        ("cpu.2", SignedDuration::from_mins(68)),
        ("cpu.2", SignedDuration::from_hours(50)),
        ("cpu.3", TIME),
        ("rtx4090-24g.1", TIME),
    ] {
        let order = bench.order(server_type, time);
        let why = bench.akash.start(&order).await.expect_err(server_type);
        assert!(!why.may_have_happened(), "{server_type}: {why}");
        assert!(!format!("{why:?}").contains(KEY));
    }
    let mut order = bench.order("cpu.3", SignedDuration::from_mins(5));
    order.wishes.image = Some("mine".to_owned());
    let all = bench.akash.may_start(&order).await.expect_err("refused");
    assert_eq!(all.len(), 3, "{all:?}");
    assert_eq!(bench.see(|world| world.creates), 0);
}

#[test]
fn opening_it_reads_no_login_and_asks_nobody() {
    let settings = crate::Settings {
        profile: "work".to_owned(),
        place: anyrig_http::Place::Real,
        home: "/nonexistent".into(),
        clock: Box::new(anyrig_base::clock::SystemClock),
        manners: Manners::default(),
    };
    let akash = crate::open(settings);
    let akash = akash.as_ref().map(|akash| (akash.name(), akash.profile()));
    assert_eq!(
        akash.map_err(|why| &why.message),
        Ok(("akash", Some("work")))
    );
}

/// The Console publishes no number, so nothing is counted before a request. A refusal is heard by everybody, and the
/// start does not go out again.
#[tokio::test]
async fn too_many_requests_to_a_start_are_told_and_it_goes_out_once() {
    let bench = Bench::new();
    let what = Break::Say(429, "too many");
    bench.see(|world| world.breaks.push(("POST", "/v1/deployments", what, false)));
    assert!(bench.pace().rest().is_zero());
    assert_eq!(fails(&bench).await.kind, FailureKind::RateLimited);
    assert!(!bench.pace().rest().is_zero());
    assert_eq!(
        bench.see(|world| world.creates),
        0,
        "the second try would have made one"
    );
}
