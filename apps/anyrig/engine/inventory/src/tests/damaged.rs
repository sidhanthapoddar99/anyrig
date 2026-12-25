use anyrig_types::record::{Said, Statement};

use super::*;
use crate::view::Limit;

/// Within every sum and every cap.
const TODAY: &str = "2026-12-01T19:00:00Z";
/// Within the 30 days that are shown, and before both caps.
const LAST_WEEK: &str = "2026-11-24T10:00:00Z";
const LONG_AGO: &str = "2026-10-01T10:00:00Z";

fn gone(rig: &Rig, at: &str) -> RecordId {
    rig.server("past", at, at, Some((at, "3")))
}

fn cannot_tell(limits: &[Limit]) -> Vec<bool> {
    let all: Vec<_> = limits.iter().map(|limit| limit.at_least).collect();
    for limit in limits {
        assert!(!limit.at_least || limit.left.is_none(), "{limit:?}");
    }
    all
}

#[test]
fn a_past_server_that_cannot_be_read_leaves_no_cap_whole_and_says_so() {
    for of_its_reservation in [false, true] {
        let rig = Rig::new(CONFIG);
        let id = gone(&rig, TODAY);
        let id = if of_its_reservation {
            rig.reservation(&id)
        } else {
            id
        };
        assert_eq!(cannot_tell(&rig.read().limits), [false; 4]);
        rig.damage(&id, "body = '{}'");
        let snapshot = rig.read();
        assert_eq!(cannot_tell(&snapshot.limits), [true; 4]);
        assert!(snapshot.spending.at_least && !snapshot.spending.open_at_least);
        assert_eq!(snapshot.open_servers, 0);
        assert_eq!(snapshot.problems.len(), 1);
        let refusal = &snapshot.problems[0].refusal;
        assert_eq!(refusal.cause, Cause::RecordDamaged);
        assert!(refusal.message.contains("what it cost is not known"));
    }
}

#[test]
fn a_damaged_record_counts_only_as_long_as_its_time_does() {
    let rig = Rig::new(CONFIG);
    let id = gone(&rig, LAST_WEEK);
    rig.damage(&id, "body = '{}'");
    let snapshot = rig.read();
    assert_eq!(cannot_tell(&snapshot.limits), [false; 4]);
    assert!(snapshot.spending.at_least);
    assert_eq!(snapshot.problems.len(), 1);

    let rig = Rig::new(CONFIG);
    let id = gone(&rig, LONG_AGO);
    rig.damage(&id, "body = '{}'");
    rig.damage(&rig.reservation(&id), "body = '{}'");
    let snapshot = rig.read();
    assert!(!snapshot.spending.at_least && snapshot.problems.is_empty());
}

#[test]
fn a_time_that_cannot_be_read_never_looks_old() {
    let rig = Rig::new(CONFIG);
    rig.damage(
        &gone(&rig, LONG_AGO),
        "body = '{}', changed_at = -9223372036854775808",
    );
    assert_eq!(cannot_tell(&rig.read().limits), [true; 4]);
}

#[test]
fn a_command_that_cannot_be_read_costs_nothing() {
    let rig = Rig::new(CONFIG);
    let server = gone(&rig, TODAY);
    let run = rig.write(
        "tests",
        TODAY,
        Body::Run(Run {
            server,
            command: vec!["true".to_owned()],
            ended_at: Some(at(TODAY)),
            folder: None,
            exit_code: Some(0),
            sampled: None,
        }),
    );
    rig.damage(&run, "body = '{}'");
    let snapshot = rig.read();
    assert_eq!(cannot_tell(&snapshot.limits), [false; 4]);
    assert!(!snapshot.spending.at_least && snapshot.problems.is_empty());
}

#[test]
fn records_of_a_newer_anyrig_are_one_problem_that_an_update_solves() {
    let rig = Rig::new(CONFIG);
    for body in [
        "json_set(body, '$.version', 2)",
        "'{\"version\":2,\"kind\":\"bucket\"}'",
    ] {
        rig.damage(&gone(&rig, TODAY), &format!("body = {body}"));
    }
    let snapshot = rig.read();
    assert_eq!(cannot_tell(&snapshot.limits), [true; 4]);
    assert_eq!(snapshot.problems.len(), 1);
    let refusal = &snapshot.problems[0].refusal;
    assert!(refusal.message.starts_with("2 records"), "{refusal:?}");
    assert!(refusal.fix.contains("anyrig update"), "{refusal:?}");
}

#[test]
fn an_open_server_that_cannot_be_read_still_counts() {
    let rig = Rig::new(CONFIG);
    let id = rig.server(
        "build",
        "2026-12-01T18:00:00Z",
        "2026-12-01T22:00:00Z",
        None,
    );
    rig.damage(&id, "body = 'x', changed_at = 1000");
    let snapshot = rig.read();
    assert!(snapshot.servers.is_empty());
    assert_eq!(snapshot.open_servers, 1);
    assert_eq!(snapshot.accounts[0].open_servers, 1);
    assert!(snapshot.spending.open_at_least && snapshot.spending.at_least);
    assert_eq!(cannot_tell(&snapshot.limits), [true; 4]);
    let refusal = &snapshot.problems[0].refusal;
    assert!(refusal.message.contains("i-1 at aws"), "{refusal:?}");
    assert!(refusal.fix.contains("i-1"), "{refusal:?}");

    // It was ended from what was left of its record. What it cost is still missing.
    Store::open(rig.inventory.home())
        .and_then(|store| store.write(|write| write.close_damaged(&id, at(NOW))))
        .expect("closed");
    let snapshot = rig.read();
    assert_eq!(snapshot.open_servers, 0);
    assert!(!snapshot.spending.open_at_least);
    assert_eq!(cannot_tell(&snapshot.limits), [true; 4]);
}

#[test]
fn one_bad_letter_hides_no_other_server() {
    for column in ["body", "profile", "account_id", "owner", "provider_id"] {
        let rig = Rig::new(CONFIG);
        let id = gone(&rig, TODAY);
        rig.server(
            "build",
            "2026-12-01T18:00:00Z",
            "2026-12-01T22:00:00Z",
            None,
        );
        rig.damage(
            &id,
            &format!("body = 'x', {column} = CAST(x'41FF42' AS TEXT)")
                .replace("body = 'x', body", "body"),
        );
        let snapshot = rig.read();
        assert_eq!(snapshot.servers.len(), 1, "{column}");
        assert_eq!(snapshot.open_servers, 1);
        assert!(snapshot.spending.at_least);
    }
}

/// Writes down what somebody read in the provider's bill.
fn say(rig: &Rig, of: &RecordId, until: &str, amounts: &[&str]) -> RecordId {
    let said = amounts.iter().map(|amount| Said {
        amount: usd(amount),
        by: "somebody".to_owned(),
        at: at(NOW),
    });
    let statement = Statement {
        of: of.to_string(),
        until: at(until),
        said: said.collect(),
    };
    rig.write("cost", NOW, Body::Statement(statement))
}

fn used(limits: &[Limit]) -> Vec<Usd> {
    limits.iter().map(|limit| limit.used).collect()
}

#[test]
fn what_a_person_said_is_counted_and_every_cap_can_be_told_again() {
    for of_its_reservation in [false, true] {
        let rig = Rig::new(CONFIG);
        let id = gone(&rig, TODAY);
        let broken = if of_its_reservation {
            rig.reservation(&id)
        } else {
            id.clone()
        };
        rig.damage(&broken, "body = '{}'");
        let fix = &rig.read().problems[0].refusal.fix;
        assert!(
            fix.contains(&format!("anyrig cost {id} <dollars>")),
            "{fix}"
        );

        // The highest one counts, in whatever order they stand there.
        let statement = say(&rig, &id, TODAY, &["2.5", "1"]);
        let snapshot = rig.read();
        assert_eq!(cannot_tell(&snapshot.limits), [false; 4]);
        assert_eq!(used(&snapshot.limits), [usd("2.5"); 4]);
        assert_eq!(snapshot.problems.len(), 0, "{:?}", snapshot.problems);
        let spending = &snapshot.spending;
        assert!(!spending.at_least);
        assert_eq!(
            (spending.month, spending.days[29].cost),
            (usd("2.5"), usd("2.5"))
        );
        assert_eq!(snapshot.accounts[0].month, usd("2.5"));
        assert_eq!(spending.by_account[0].name, "main");
        assert_eq!(spending.by_account[0].cost, usd("2.5"));

        // Without what was said it is not known again, and it can be said again.
        rig.damage(&statement, "body = '{}'");
        let snapshot = rig.read();
        assert_eq!(cannot_tell(&snapshot.limits), [true; 4]);
        assert_eq!(snapshot.problems.len(), 1);
        say(&rig, &id, TODAY, &["3"]);
        assert_eq!(cannot_tell(&rig.read().limits), [false; 4]);
    }
}

#[test]
fn a_said_cost_ages_like_any_other_and_counts_everywhere_when_its_account_is_not_known() {
    let rig = Rig::new(CONFIG);
    let id = gone(&rig, LAST_WEEK);
    rig.damage(&id, "body = '{}'");
    say(&rig, &id, LAST_WEEK, &["2"]);
    let snapshot = rig.read();
    assert_eq!(used(&snapshot.limits), [Usd::ZERO; 4]);
    assert!(!snapshot.spending.at_least);
    let days = snapshot.spending.days.iter().map(|day| day.cost);
    assert_eq!(anyrig_caps::sum(days), Ok(usd("2")));

    let rig = Rig::new(CONFIG);
    let id = gone(&rig, TODAY);
    rig.damage(&id, "body = '{}', profile = 'nobody'");
    say(&rig, &id, TODAY, &["2"]);
    let snapshot = rig.read();
    assert_eq!(used(&snapshot.limits), [usd("2"); 4]);
    assert_eq!(snapshot.spending.by_account[0].name, "aws nobody");
}

/// What was set aside for an open server is needed, and once it is gone nobody misses it.
#[test]
fn a_lost_reservation_is_a_problem_while_a_server_misses_it() {
    let rig = Rig::new(CONFIG);
    let id = rig.server(
        "build",
        "2026-12-01T18:00:00Z",
        "2026-12-01T22:00:00Z",
        None,
    );
    let reservation = rig.reservation(&id);
    rig.damage(&reservation, "body = '{}'");
    let snapshot = rig.read();
    assert!(snapshot.spending.open_at_least);
    assert_eq!(cannot_tell(&snapshot.limits), [true; 4]);
    assert_eq!(snapshot.problems.len(), 1);

    let store = Store::open(rig.inventory.home()).expect("a store");
    let mut records = store.list(true).expect("read").sound;
    let mut record = records.remove(0);
    if let Body::Server(server) = &mut record.body {
        server.state = ServerState::Gone;
        server.gone_at = Some(at(NOW));
    }
    store.write(|write| write.put(&record)).expect("closed");
    let snapshot = rig.read();
    assert!(!snapshot.spending.open_at_least && snapshot.spending.at_least);
    assert_eq!(snapshot.problems.len(), 1);
    let fix = &snapshot.problems[0].refusal.fix;
    assert!(fix.contains(&format!("anyrig cost {id} ")), "{fix}");
    say(&rig, &id, NOW, &["2"]);
    let snapshot = rig.read();
    assert_eq!(cannot_tell(&snapshot.limits), [false; 4]);
    assert!(snapshot.problems.is_empty(), "{:?}", snapshot.problems);
    assert_eq!(snapshot.servers[0].cost_so_far, Some(usd("2")));
}
