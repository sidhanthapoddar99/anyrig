//! The life of a session, and its end when nobody is there.

use std::fs;

use anyrig_base::clock::Clock;
use anyrig_lifecycle::{Ended, Outcome};
use anyrig_types::{cause::Cause, money::Usd, server::ServerState};
use jiff::SignedDuration;
use tokio::time::{Duration, Instant, sleep};

use crate::rig::{HOURS, Rig};

#[tokio::test]
async fn a_session_is_started_worked_on_extended_and_ended() {
    let mut rig = Rig::new();
    let id = rig.start("t4").await;
    let server = rig.server(&id);
    assert_eq!(server.state, ServerState::Proved);
    assert!(server.is_linked && server.own_price.is_some());
    // The timer there goes by whole seconds.
    let proved = server.proved_end.expect("proved");
    let early = server.reserved_end.duration_since(proved);
    assert!((0..1000).contains(&early.as_millis()), "{early:?}");
    assert_eq!(rig.recover().await, [Outcome::Fine]);

    rig.forget();
    let here = rig.folder().join("work");
    fs::create_dir(&here).expect("made");
    fs::write(here.join("words"), "one two three\n").expect("written");
    let pushed = rig.push(&id, &here).await.expect("pushed");
    assert_eq!(pushed.files, 1);
    let count = ["sh", "-c", "wc -w <words >count; cat words; exit 3"];
    let (code, out) = rig.exec(&id, &count).await.expect("it ran");
    assert_eq!((code, out.as_str()), (3, "one two three\n"));
    let there = rig.folder().join("back");
    rig.pull(&id, "count", &there).await.expect("pulled");
    let count = fs::read_to_string(there).expect("pulled");
    assert_eq!(count.trim(), "3");

    // Nothing stays open there between two commands, so an idle session looks idle.
    assert_eq!(rig.google().kernels(&rig.session()), 0);

    let later = proved + SignedDuration::from_hours(1);
    let longer = rig.life().extend(&id, later).await.expect("extended");
    let proved = longer.record.server().and_then(|server| server.proved_end);
    assert_eq!(proved, Some(later));
    // It outlives its first end.
    rig.clock.pass(SignedDuration::from_mins(HOURS * 60 + 10));
    sleep(Duration::from_millis(500)).await;
    assert_eq!(rig.recover().await, [Outcome::Fine]);
    assert_eq!(rig.exec(&id, &["true"]).await.expect("it ran").0, 0);

    assert_eq!(rig.life().end(&id).await.expect("ended"), Ended::Now);
    rig.assert_settled();
    let server = rig.server(&id);
    assert!(!server.is_end_unknown && server.gone_at < Some(later));
    assert_eq!(rig.creates(), 1);
    let why = rig.exec(&id, &["true"]).await.expect_err("it is gone");
    assert_eq!(why.cause, Cause::NotFound, "{why:?}");
}

/// A unit can be worth less to a person than its list price. The provider knows only that one, and a start that holds
/// the two against each other would never go through.
#[tokio::test]
async fn a_start_goes_by_the_persons_own_rate() {
    let mut rig = Rig::new();
    let id = rig.start("t4").await;
    let listed = rig.server(&id).price_per_hour;
    rig.life().end(&id).await.expect("ended");
    rig.config.rates.colab_unit = Usd::parse("0.01");
    let id = rig.start("t4").await;
    assert!(rig.server(&id).price_per_hour < listed);
    rig.life().end(&id).await.expect("ended");
    rig.assert_settled();
}

/// Waits until the program inside has ended its session. Nobody here asks for that.
async fn ends_by_itself(rig: &Rig) {
    let began = Instant::now();
    while !rig.google().sessions().is_empty() {
        assert!(began.elapsed() < Duration::from_secs(20), "it runs on");
        sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test]
async fn a_session_ends_itself_while_no_anyrig_runs() {
    let rig = Rig::new();
    let id = rig.start("t4").await;
    let asked = rig.google().asked().len();
    rig.clock.pass(SignedDuration::from_mins(HOURS * 60 - 5));
    sleep(Duration::from_millis(500)).await;
    assert_eq!(rig.google().sessions().len(), 1, "it is not over yet");
    rig.clock.pass(SignedDuration::from_mins(6));
    ends_by_itself(&rig).await;
    let from_inside = rig.google().asked().split_off(asked);
    assert!(
        from_inside.iter().all(|asked| asked == "unassign"),
        "{from_inside:?}"
    );
    assert_eq!(rig.recover().await, [Outcome::HadEnded]);
    rig.assert_settled();
    // Nobody saw it go, so its cost is what it can be at most.
    let server = rig.server(&id);
    assert!(server.is_end_unknown && server.gone_at >= Some(server.reserved_end));
}

/// The person's own command killed what ends the session. The next command after its end does it.
#[tokio::test]
async fn a_session_without_its_timer_is_ended_by_the_next_command() {
    let rig = Rig::new();
    let id = rig.start("t4").await;
    rig.google().kill_programs(&rig.session());
    rig.clock
        .pass(SignedDuration::from_hours(HOURS) + SignedDuration::from_mins(5));
    sleep(Duration::from_millis(300)).await;
    assert_eq!(rig.google().sessions().len(), 1);
    assert_eq!(
        rig.recover().await,
        [Outcome::Fine],
        "it may still shut down"
    );
    rig.clock.pass(SignedDuration::from_mins(10));
    assert_eq!(rig.recover().await, [Outcome::Ended]);
    rig.assert_settled();
    assert!(rig.server(&id).gone_at <= Some(rig.clock.now()));
}

#[tokio::test]
async fn a_session_that_google_took_away_is_told_as_gone_before_its_end() {
    let rig = Rig::new();
    let id = rig.start("t4").await;
    rig.clock.pass(SignedDuration::from_mins(30));
    rig.google().take_away(&rig.session());
    let why = rig.exec(&id, &["true"]).await.expect_err("it is gone");
    assert!(why.message.contains("not there any more"), "{why:?}");
    assert!(why.fix.contains("anyrig ps"), "{why:?}");
    assert_eq!(rig.recover().await, [Outcome::WentEarly]);
    rig.assert_settled();
    assert!(rig.server(&id).is_end_unknown);
    // Nothing starts another one by itself.
    assert_eq!(rig.creates(), 1);
}
