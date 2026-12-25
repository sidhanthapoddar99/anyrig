//! Units, prices and the balance.

use anyrig_base::clock::Clock;
use anyrig_provider_contract::{Amount, FailureKind};
use anyrig_types::money::Usd;
use jiff::SignedDuration;

use crate::rig::Rig;

fn thousandths(amount: Option<&Amount>) -> Option<u64> {
    match amount? {
        Amount::Units { thousandths, .. } => Some(*thousandths),
        Amount::Usd(_) => None,
    }
}

#[tokio::test]
async fn the_types_are_those_that_the_account_may_ask_for() {
    let rig = Rig::new();
    let offers = rig.colab.offers("colab").await.expect("the types");
    let names: Vec<_> = offers.iter().map(|one| one.server_type.as_str()).collect();
    let known = [
        "cpu",
        "cpu-highmem",
        "t4",
        "t4-highmem",
        "l4",
        "a100",
        "a100-highmem",
        "g4",
    ];
    assert_eq!(names, known);
    let a100 = offers
        .iter()
        .find(|one| one.server_type == "a100")
        .expect("it");
    assert_eq!(a100.price_per_hour, Usd::from_micros(1_308_690));
    assert_eq!(thousandths(a100.more.own_price.as_ref()), Some(13_100));
    let gpus = a100.specs.gpus.as_ref().expect("a card");
    assert_eq!((gpus.count, gpus.memory_mib), (1, Some(40_960)));
    assert_eq!(a100.specs.cpus, None);
}

#[tokio::test]
async fn the_balance_is_what_googles_command_prints() {
    let rig = Rig::new();
    rig.stand_in.has_units(1183.2);
    rig.stand_in.colab_prints_a_notice();
    let billing = rig.colab.billing().expect("a balance");
    let balances = billing.balances().await.expect("read");
    let [balance] = balances.as_slice() else {
        panic!("{balances:?}");
    };
    assert_eq!(thousandths(Some(&balance.left)), Some(1_183_200));
    assert_eq!(thousandths(balance.per_hour.as_ref()), Some(0));
    assert_eq!(balance.expires, None);
}

#[tokio::test]
async fn a_start_that_the_units_do_not_last_for_never_reaches_google() {
    let rig = Rig::new();
    // Two hours of a T4 can use 3.52, and a tenth to spare makes it 3.88.
    rig.stand_in.has_units(3.8);
    let why = rig
        .colab
        .start(&rig.order("t4"))
        .await
        .expect_err("refused");
    assert_eq!(why.kind, FailureKind::QuotaFull);
    rig.stand_in.has_units(0.0);
    let why = rig
        .colab
        .start(&rig.order("cpu"))
        .await
        .expect_err("refused");
    assert_eq!(why.kind, FailureKind::QuotaFull);
    assert_eq!(rig.stand_in.count("runtimes.create"), 0);
    rig.stand_in.has_units(4.0);
    rig.start("t4").await;
}

#[tokio::test]
async fn a_later_end_needs_the_units_for_it_too() {
    let rig = Rig::new();
    let machine = rig.start("t4").await;
    let since = machine.started_at.expect("the moment of the request");
    let until = |hours: i64| rig.hands.now() + SignedDuration::from_hours(hours);
    rig.stand_in.has_units(10.0);
    let may = rig.colab.may_extend(&machine.id, since, until(4)).await;
    assert_eq!(may, Ok(()));
    let why = rig.colab.may_extend(&machine.id, since, until(6)).await;
    let why = why.expect_err("too few units");
    assert_eq!(why.kind, FailureKind::QuotaFull, "{why}");
    // Colab takes more than the table says, and that counts.
    rig.stand_in.uses("T4", 3.0);
    let why = rig.colab.may_extend(&machine.id, since, until(4)).await;
    assert_eq!(why.expect_err("too few units").kind, FailureKind::QuotaFull);
    rig.stand_in.has_units(1000.0);
    let why = rig.colab.may_extend(&machine.id, since, until(13)).await;
    assert_eq!(why.expect_err("too long").kind, FailureKind::Unsupported);
    let mut old = rig.stand_in.sessions();
    rig.stand_in.take_away(&old.remove(0));
    let why = rig.colab.may_extend(&machine.id, since, until(2)).await;
    why.expect_err("it is gone");
}

#[tokio::test]
async fn a_session_that_only_the_balance_shows_stops_a_start() {
    let rig = Rig::new();
    rig.stand_in.counts_unseen(1.19);
    let why = rig.colab.start(&rig.order("t4")).await;
    let why = why.expect_err("one is left over");
    assert_eq!(why.kind, FailureKind::QuotaFull);
    assert!(why.message.contains("1.19"), "{why}");
    assert_eq!(rig.stand_in.count("runtimes.create"), 0);
    rig.stand_in.counts_unseen(0.0);
    rig.start("t4").await;
}

#[tokio::test]
async fn a_plan_that_nobody_asked_for_yet_counts_as_the_longest() {
    let rig = Rig::new();
    let longest = || rig.colab.ends().longest;
    assert_eq!(longest(), Some(SignedDuration::from_hours(24)));
    rig.start("t4").await;
    assert_eq!(longest(), Some(SignedDuration::from_hours(12)));
}
