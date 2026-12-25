//! What is left, with the rate beside the dollars, and a warning in time.

use std::collections::BTreeMap;

use anyrig_fake::UNITS;
use anyrig_money::{
    CreditState, CreditView, Credits, NewCredit, Source, add_credit, fetch::How, remove_credit,
};
use anyrig_types::{cause::Cause, money::Usd};
use jiff::{SignedDuration, Timestamp};

use crate::rig::{ACCOUNT, Rig};

fn read(rig: &Rig) -> Credits {
    rig.at_desk(|desk, book| Credits::read(desk, book, BTreeMap::new()).expect("read"))
}

fn named<'a>(credits: &'a Credits, id: &str) -> &'a CreditView {
    let mut all = credits.accounts[0].credits.iter();
    all.find(|one| one.id == id).expect(id)
}

fn new(amount: &str, expires: &str) -> NewCredit {
    NewCredit {
        account: ACCOUNT.to_owned(),
        name: "Mine".to_owned(),
        amount: amount.to_owned(),
        unit: String::new(),
        expires: expires.to_owned(),
    }
}

#[tokio::test]
async fn dollars_of_a_unit_stand_with_their_rate_and_an_unknown_worth_is_not_zero() {
    let rig = Rig::new();
    rig.fake.pay_in_units(1_520_000);
    rig.ask(How::IfOld).balances().await.expect("asked");
    let credits = read(&rig);
    let units = named(&credits, "units");
    assert_eq!(units.left.in_dollars(), Some(Usd::from_micros(152_000_000)));
    for said in ["1,520", UNITS, "$152.00", "the fake's price list"] {
        assert!(units.left.text().contains(said), "{}", units.left.text());
    }
    let wallet = named(&credits, "wallet");
    assert_eq!(wallet.left.in_dollars(), None);
    assert!(!wallet.left.text().contains('$'), "{}", wallet.left.text());
}

#[tokio::test]
async fn a_part_that_expired_leaves_the_rest_live() {
    let rig = Rig::new();
    for (left, days) in [(0, 1), (200_000, 30), (400_000, 61)] {
        rig.fake.pay_in_units(left);
        rig.ask(How::Again).balances().await.expect("asked");
        rig.pass(24 * days);
    }
    // The first 200 came 91 days ago, and the other 200 go at the end of the 28th day from now.
    let credits = read(&rig);
    let units = named(&credits, "units");
    assert_eq!(units.state, CreditState::Live);
    assert!(units.at_most, "a part of the last reading is over");
    assert_eq!(units.days_left, Some(28), "{}", units.expires_text);
    let warns = |one: &String| one.contains("200 compute units");
    assert!(credits.warnings.iter().any(warns), "{credits:?}");
}

#[tokio::test]
async fn a_balance_of_another_account_is_refused_like_its_bill() {
    let rig = Rig::new();
    rig.ran("one", 5);
    rig.fake.switch_account("another");
    let why = rig.ask(How::IfOld).balances().await;
    assert_eq!(why.expect_err("refused").cause, Cause::NotOurs);
    assert!(read(&rig).accounts[0].read_at.is_none());
}

#[tokio::test]
async fn it_warns_a_month_before_and_not_earlier() {
    for (days, warns) in [(29, true), (31, false)] {
        let rig = Rig::new();
        let now = Timestamp::from_second(1_767_225_600).expect("the fake's first moment");
        let expires = now + SignedDuration::from_hours(24 * days + 1);
        rig.fake
            .give_credit(Usd::from_micros(50_000_000), Some(expires));
        rig.ask(How::IfOld).balances().await.expect("asked");
        let told = read(&rig)
            .warnings
            .iter()
            .any(|one| one.contains("Startup"));
        assert_eq!(told, warns, "{days} days");
    }
}

#[tokio::test]
async fn a_credit_that_a_person_entered_is_theirs_to_remove() {
    let rig = Rig::new();
    let done = rig.at_desk(|desk, _| add_credit(desk, &new("300", "2026-06-30")));
    let id = done.expect("kept").id;
    let credits = read(&rig);
    let mine = named(&credits, id.as_str());
    assert_eq!(mine.source, Source::Entered);
    assert_eq!(mine.left.in_dollars(), Some(Usd::from_micros(300_000_000)));
    // One that the provider tells cannot be taken away here.
    rig.ask(How::IfOld).balances().await.expect("asked");
    let why = rig.at_desk(|desk, _| remove_credit(desk, "credit-1"));
    assert_eq!(
        why.expect_err("it is the provider's").cause,
        Cause::NotFound
    );
    rig.at_desk(|desk, _| remove_credit(desk, id.as_str()))
        .expect("removed");
    let still = read(&rig);
    let mut all = still.accounts[0].credits.iter();
    assert!(!all.any(|one| one.id == id.as_str()));
}

#[test]
fn a_credit_that_cannot_be_right_is_refused() {
    let rig = Rig::new();
    let mut elsewhere = new("300", "");
    elsewhere.account = "nobody".to_owned();
    for wrong in [
        new("", ""),
        new("-5", ""),
        new("0", ""),
        new("1e9", ""),
        new("300", "2026-02-30"),
        new("300", "2025-12-31"),
        elsewhere,
    ] {
        let why = rig.at_desk(|desk, _| add_credit(desk, &wrong));
        assert_eq!(why.expect_err("refused").cause, Cause::Usage, "{wrong:?}");
    }
}
