//! No start and no extension passes a cap, and a refusal says which one and why.

use anyrig_fake::{Operation, PRICE, Trouble};
use anyrig_lifecycle::{Outcome, Request};
use anyrig_types::{
    cause::{Cause, Refusal},
    money::Usd,
    record::Body,
    server::ServerState,
};
use jiff::{SignedDuration, Timestamp, tz::TimeZone};

use crate::rig::{ACCOUNT, HOURS, Rig, request};

/// Room for one server of four hours, which cost 1.44, and not for two.
const FOR_ONE: &str = "[caps]\nday = 2\n";

fn for_hours(hours: i64) -> Request {
    Request {
        time: SignedDuration::from_hours(hours),
        ..request()
    }
}

/// A refusal before anything was written or the provider was asked.
pub(crate) async fn refused(rig: &Rig, request: &Request) -> Refusal {
    let (records, starts) = (rig.records(), rig.fake.starts());
    let refusal = rig
        .life()
        .start(request)
        .await
        .expect_err("it passes a cap");
    assert_eq!(rig.records(), records, "a refusal writes nothing");
    assert_eq!(rig.fake.starts(), starts, "the provider was not asked");
    refusal
}

pub(crate) fn hours(hours: u64) -> Usd {
    Usd::from_micros(PRICE.micros() * hours)
}

#[tokio::test]
async fn each_cap_refuses_alone_and_says_everything_about_itself() {
    for (before, behind, key, named) in [
        (
            "[caps]\nday = CAP\n",
            "",
            "caps.day",
            "for the last 24 hours, over all accounts together",
        ),
        (
            "[caps]\nmonth = CAP\n",
            "",
            "caps.month",
            "for this month, over all accounts together",
        ),
        (
            "",
            "day = CAP\n",
            "accounts.test.day",
            "for the last 24 hours, on account test",
        ),
        (
            "",
            "month = CAP\n",
            "accounts.test.month",
            "for this month, on account test",
        ),
    ] {
        let rig = Rig::with_caps(
            &before.replace("CAP", "1.439999"),
            &behind.replace("CAP", "1.439999"),
        );
        let refusal = refused(&rig, &request()).await;
        assert_eq!(refusal.cause, Cause::CapReached);
        assert_eq!(
            refusal.message,
            format!(
                "It could cost $1.44, and $1.439999 is left of the cap of $1.439999 {named}: $0.00 is spent \
                 and $0.00 is set aside for servers that still run"
            )
        );
        assert!(
            refusal.fix.contains(&format!("raise {key} in")),
            "{}",
            refusal.fix
        );

        let rig = Rig::with_caps(
            &before.replace("CAP", "1.44"),
            &behind.replace("CAP", "1.44"),
        );
        let id = rig.start(&request()).await;
        rig.life().end(&id).await.expect("ended");
        rig.assert_settled();
    }
}

#[tokio::test]
async fn of_several_caps_the_one_with_the_least_room_is_named() {
    let rig = Rig::with_caps(
        "[caps]\nday = 1.2\nmonth = 1.1\n",
        "day = 0.9\nmonth = 1.3\n",
    );
    let refusal = refused(&rig, &request()).await;
    assert!(refusal.fix.contains("accounts.test.day"), "{refusal:?}");
}

#[tokio::test]
async fn a_start_asks_for_a_cap_that_covers_it() {
    let other = "\n[accounts.other]\nprovider = \"fake\"\nprofile = \"other\"\nday = 0.01\n";
    for behind in ["", other] {
        let rig = Rig::with_caps("", behind);
        let refusal = refused(&rig, &request()).await;
        assert_eq!(refusal.cause, Cause::NoCap);
        assert!(refusal.fix.contains("accounts.test.month"), "{refusal:?}");
        // A limit for this one server is no cap.
        let limited = Request {
            max_usd: Some(hours(HOURS.unsigned_abs())),
            ..request()
        };
        assert_eq!(refused(&rig, &limited).await.cause, Cause::NoCap);
    }
    // The cap of another account never stops it, and one over all accounts is enough.
    let rig = Rig::with_caps(FOR_ONE, other);
    let id = rig.start(&request()).await;
    assert_eq!(
        refused(&rig, &request()).await.cause,
        Cause::CapReached,
        "an account without a cap of its own is still under the one over all"
    );
    rig.life().end(&id).await.expect("ended");
}

#[tokio::test]
async fn a_login_that_no_account_names_starts_nothing() {
    let rig = Rig::with_caps(FOR_ONE, "");
    let stray = Request {
        profile: "stray".to_owned(),
        ..request()
    };
    let refusal = refused(&rig, &stray).await;
    assert_eq!(refusal.cause, Cause::Usage);
    assert!(refusal.fix.contains("profile = \"stray\""), "{refusal:?}");
}

#[tokio::test]
async fn no_start_and_no_extension_ends_later_than_the_longest_hours() {
    let rig = Rig::with_caps("[caps]\nday = 1000\nhours = 6\n", "");
    let second = SignedDuration::from_secs(1);
    let too_long = Request {
        time: SignedDuration::from_hours(6) + second,
        ..request()
    };
    let refusal = refused(&rig, &too_long).await;
    assert_eq!(refusal.cause, Cause::CapReached);
    assert_eq!(
        refusal.message,
        "It would end in 6h 01m, and caps.hours in config.toml allows at most 6 hours from now"
    );
    assert!(refusal.fix.contains("raise caps.hours"), "{refusal:?}");
    let days = Request {
        time: SignedDuration::from_mins(24 * 60 + 30),
        ..request()
    };
    let refusal = refused(&rig, &days).await;
    assert!(refusal.message.contains("in 24h 30m,"), "{refusal:?}");
    let id = rig.start(&for_hours(6)).await;
    // The hours count from now, so a server that is asked for again and again may run on.
    for _ in 0..6 {
        rig.fake.pass_time(SignedDuration::from_hours(5));
        let records = rig.records();
        let too_late = rig.life().extend(&id, rig.end_time(6) + second).await;
        let refusal = too_late.expect_err("a second too long");
        assert_eq!(refusal.cause, Cause::CapReached);
        assert!(refusal.message.contains("at most 6 hours"), "{refusal:?}");
        assert_eq!(rig.records(), records, "a refusal writes nothing");
        let extended = rig.life().extend(&id, rig.end_time(6)).await;
        extended.expect("six hours from now");
    }
    rig.life().end(&id).await.expect("ended");
    rig.assert_settled();
}

#[tokio::test]
async fn an_account_counts_only_its_own_servers() {
    let mut rig = Rig::with_caps("", "day = 2\n");
    rig.configure(&format!(
        "{ACCOUNT}day = 2\n\n[accounts.other]\nprovider = \"fake\"\nprofile = \"other\"\nday = 2\n"
    ));
    let other = Request {
        profile: "other".to_owned(),
        ..request()
    };
    let first = rig.start(&request()).await;
    assert_eq!(refused(&rig, &request()).await.cause, Cause::CapReached);
    let second = rig.start(&other).await;
    assert_eq!(refused(&rig, &other).await.cause, Cause::CapReached);
    for id in [first, second] {
        rig.life().end(&id).await.expect("ended");
    }
}

#[tokio::test]
async fn starts_on_both_sides_of_midnight_count_together() {
    let rig = Rig::with_caps(FOR_ONE, "");
    let minutes = SignedDuration::from_mins;
    rig.fake.pass_time(minutes(23 * 60 + 55));
    let id = rig.start(&request()).await;
    rig.fake.pass_time(minutes(10));
    let refusal = refused(&rig, &request()).await;
    assert_eq!(
        refusal.message,
        "It could cost $1.44, and $0.56 is left of the cap of $2.00 for the last 24 hours, over all \
         accounts together: $0.36 is spent and $1.08 is set aside for servers that still run"
    );
    // What it did not use comes back, except for its first hour.
    rig.life().end(&id).await.expect("ended");
    let id = rig.start(&request()).await;
    let refusal = refused(&rig, &for_hours(1)).await;
    assert!(refusal.message.contains("$0.20 is left"), "{refusal:?}");
    rig.life().end(&id).await.expect("ended");
    // A day later the last one of the first server's ten minutes still counts, and then none of them.
    rig.fake.pass_time(minutes(24 * 60 - 1));
    let used = rig.snapshot().limits[0].used;
    assert_eq!(used.less(hours(1)).micros(), hours(1).micros() / 10);
    rig.fake.pass_time(minutes(1));
    assert_eq!(rig.snapshot().limits[0].used, Usd::ZERO);
}

#[tokio::test]
async fn a_month_begins_at_midnight_there_also_when_the_clocks_change_that_day() {
    let mut rig = Rig::with_caps("[caps]\nmonth = 0.72\n", "");
    rig.zone = TimeZone::get("America/New_York").expect("a zone");
    let go_to = |rig: &Rig, time: &str| {
        let to: Timestamp = time.parse().expect("a time");
        rig.fake.pass_time(to.duration_since(rig.end_time(0)));
    };
    // Midnight on the first of November is four in the morning in UTC, and five from two o'clock on.
    for start in ["2026-11-01T03:00:00Z", "2026-11-01T04:00:00Z"] {
        go_to(&rig, start);
        let id = rig.start(&for_hours(1)).await;
        rig.fake.pass_time(SignedDuration::from_hours(1));
        assert_eq!(rig.recover().await, [Outcome::HadEnded], "{id}");
    }
    go_to(&rig, "2026-11-20T12:00:00Z");
    let refusal = refused(&rig, &for_hours(2)).await;
    assert!(refusal.message.contains("$0.36 is spent"), "{refusal:?}");
    let id = rig.start(&for_hours(1)).await;
    rig.life().end(&id).await.expect("ended");
    assert_eq!(refused(&rig, &for_hours(1)).await.cause, Cause::CapReached);
    go_to(&rig, "2026-12-01T04:59:59Z");
    assert_eq!(refused(&rig, &for_hours(1)).await.cause, Cause::CapReached);
    go_to(&rig, "2026-12-01T05:00:00Z");
    let id = rig.start(&for_hours(2)).await;
    rig.life().end(&id).await.expect("ended");
}

#[tokio::test]
async fn a_server_that_is_not_confirmed_gone_still_counts() {
    let rig = Rig::with_caps(FOR_ONE, "");
    let id = rig.start(&request()).await;
    for _ in 0..30 {
        rig.fake.make_trouble(Operation::End, Trouble::Hangs);
    }
    rig.life().end(&id).await.expect_err("it hangs");
    assert_eq!(rig.server(&id).state, ServerState::Ending);
    let refusal = refused(&rig, &request()).await;
    assert!(
        refusal.message.contains("$1.08 is set aside"),
        "{refusal:?}"
    );
    // It goes on billing, also past what was set aside for it.
    rig.fake.pass_time(SignedDuration::from_hours(10));
    let refusal = refused(&rig, &for_hours(1)).await;
    assert!(refusal.message.contains("$0.00 is left"), "{refusal:?}");
    rig.fake.finish_deletions();
    assert_eq!(rig.recover().await, [Outcome::Ended]);
    rig.assert_settled();

    let rig = Rig::with_caps(FOR_ONE, "");
    rig.life().start(&request()).await.expect("started");
    rig.fake.let_disks_stay();
    rig.fake.pass_time(SignedDuration::from_hours(HOURS + 1));
    assert_eq!(rig.fake.left(), [], "it ended by itself and left its disk");
    assert_eq!(refused(&rig, &for_hours(1)).await.cause, Cause::CapReached);
    assert_eq!(rig.recover().await, [Outcome::Ended]);
    rig.assert_settled();
}

#[tokio::test]
async fn a_start_whose_answer_was_lost_still_counts() {
    let rig = Rig::with_caps(FOR_ONE, "");
    let late = Trouble::ShowsUpLate { minutes: 5 };
    rig.fake.make_trouble(Operation::Start, late);
    let refusal = rig.life().start(&request()).await.expect_err("not known");
    assert_eq!(refusal.cause, Cause::CannotTell);
    for minutes in [0, 60] {
        rig.fake.pass_time(SignedDuration::from_mins(minutes));
        let refusal = refused(&rig, &request()).await;
        assert!(
            refusal.message.contains("$1.44 is set aside"),
            "{refusal:?}"
        );
    }
    assert_eq!(rig.recover().await, [Outcome::Ended]);
    rig.assert_settled();
}

#[tokio::test]
async fn a_start_that_the_provider_refused_takes_nothing() {
    let rig = Rig::with_caps(FOR_ONE, "");
    rig.fake.make_trouble(Operation::Start, Trouble::NoCapacity);
    rig.life().start(&request()).await.expect_err("none free");
    let id = rig.start(&request()).await;
    rig.life().end(&id).await.expect("ended");
}

#[tokio::test]
async fn an_extension_takes_only_what_it_adds_and_a_refused_one_changes_nothing() {
    let rig = Rig::with_caps(FOR_ONE, "");
    let id = rig.start(&request()).await;
    rig.fake.pass_time(SignedDuration::from_hours(2));
    let end = rig.end_time(HOURS - 2);
    let refusal = rig
        .life()
        .extend(&id, end + SignedDuration::from_hours(2))
        .await
        .expect_err("two hours more are too many");
    assert_eq!(refusal.cause, Cause::CapReached);
    assert_eq!(
        refusal.message,
        "It could cost $0.72, and $0.56 is left of the cap of $2.00 for the last 24 hours, over all \
         accounts together: $0.72 is spent and $0.72 is set aside for servers that still run"
    );
    let server = rig.server(&id);
    assert_eq!((server.proved_end, server.reserved_end), (Some(end), end));
    assert_eq!(rig.fake.left()[0].end, Some(end));
    assert_eq!(reserved(&rig), [hours(4)]);

    let later = end + SignedDuration::from_hours(1);
    rig.life().extend(&id, later).await.expect("one hour fits");
    assert_eq!(reserved(&rig), [hours(5)]);
    assert_eq!(rig.fake.left()[0].end, Some(later));
    rig.life().end(&id).await.expect("ended");
    rig.assert_settled();
}

fn reserved(rig: &Rig) -> Vec<Usd> {
    rig.records()
        .into_iter()
        .filter_map(|record| match record.body {
            Body::Reservation(its) => Some(its.amount),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn a_server_that_lived_ten_minutes_shows_one_hour_before_and_after_it_is_gone() {
    let rig = Rig::with_caps("[caps]\nday = 0.36\n", "");
    let short = Request {
        time: SignedDuration::from_hours(1),
        ..request()
    };
    let id = rig.start(&short).await;
    assert_eq!(reserved(&rig), [hours(1)]);
    rig.fake.pass_time(SignedDuration::from_mins(10));
    let taken = || {
        let snapshot = rig.snapshot();
        let (server, day) = (&snapshot.servers[0], &snapshot.limits[0]);
        (server.cost_so_far, day.used, day.reserved, day.left)
    };
    let all = (Some(hours(1)), hours(1), Usd::ZERO, Some(Usd::ZERO));
    assert_eq!(taken(), all);
    rig.life().end(&id).await.expect("ended");
    assert_eq!(taken(), all);
    assert_eq!(rig.spent(), hours(1));
    rig.assert_settled();
}

#[tokio::test]
async fn an_end_asks_for_no_cap() {
    let mut rig = Rig::new();
    let id = rig.start(&request()).await;
    rig.configure("[caps]\nday = 0.01\n");
    let refusal = rig
        .life()
        .extend(&id, rig.end_time(HOURS + 1))
        .await
        .expect_err("its account is gone from the config");
    assert_eq!(refusal.cause, Cause::Usage);
    rig.life().end(&id).await.expect("ended");
    rig.assert_settled();
}

#[tokio::test]
async fn a_refused_start_leaves_no_file() {
    let rig = Rig::with_caps("[caps]\nday = 2\n", "");
    let files = || {
        let lock = rig.home.lock("any");
        let folder = lock.parent().expect("a folder");
        std::fs::read_dir(folder).expect("read").count()
    };
    let id = rig.life().start(&request()).await.expect("room").record.id;
    let before = files();
    for _ in 0..3 {
        refused(&rig, &request()).await;
    }
    assert_eq!(files(), before);
    rig.life().end(&id).await.expect("ended");
}
