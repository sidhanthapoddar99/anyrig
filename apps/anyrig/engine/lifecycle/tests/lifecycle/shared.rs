//! One limit over several servers, whether an end was asked for, and a server that is given to somebody.

use anyrig_base::clock::Clock;
use anyrig_lifecycle::{HandOver, Request, Size, Stop};
use anyrig_store::Shared;
use anyrig_types::cause::Cause;
use jiff::SignedDuration;

use crate::{
    caps::hours,
    races::{together, wait_for},
    rig::{HOURS, Rig, request},
};

const KEYS: &str = "fleet:one:";

fn member(number: usize) -> Request {
    Request {
        key: Some(format!("{KEYS}{number}:1")),
        ..request()
    }
}

fn under(shared: &Shared, request: Request) -> Request {
    Request {
        shared: Some(shared.clone()),
        ..request
    }
}

/// Room for two servers of four hours under a limit of the servers with these keys.
fn for_two(rig: &Rig) -> Shared {
    Shared {
        whose: "fleet one".to_owned(),
        keys: KEYS.to_owned(),
        most: hours(9),
        since: Some(rig.fake.now()),
    }
}

/// The limit as a fleet writes it down.
fn write_down(rig: &Rig, shared: &Shared) {
    let since = shared.since.map_or(0, |since| since.as_millisecond());
    let row = format!(
        "INSERT INTO fleets (id, kind, name, open, changed_at, body, keys, most, since)
         VALUES ('one', 'fleet', 'one', 1, 0, '{{}}', '{}', {}, {since})",
        shared.keys,
        shared.most.micros()
    );
    let written = rig.store.write(|change| {
        change.tables().execute(&row, []).expect("a row");
        Ok(())
    });
    written.expect("written down");
}

/// The members of a fleet start at the same moment, and no two of them may find the same room.
#[test]
fn starts_at_the_same_moment_keep_to_the_limit_that_they_share() {
    let rig = Rig::new();
    let shared = for_two(&rig);
    let results = together(&rig, 4, |rig, which| {
        let request = under(&shared, member(which));
        let start = wait_for(rig.life().start(&request));
        start.map(|started| started.record.id)
    });
    let (up, refused): (Vec<_>, Vec<_>) = results.into_iter().partition(Result::is_ok);
    assert_eq!(up.len(), 2);
    for why in refused.into_iter().filter_map(Result::err) {
        assert_eq!(why.cause, Cause::CapReached, "{why:?}");
        assert!(why.message.contains("fleet one"), "{why:?}");
    }
    assert_eq!(
        rig.fake.starts(),
        2,
        "the provider heard only of those with room"
    );
    for id in up.into_iter().filter_map(Result::ok) {
        wait_for(rig.life().end(&id)).expect("ended");
    }
    rig.assert_settled();
}

/// A group is made as large as the limit has room for, and one that comes later takes the place of one that is gone,
/// under the same name and only with what that one gave back.
#[tokio::test]
async fn a_group_keeps_to_the_limit_and_a_later_server_takes_a_place_in_it() {
    let rig = Rig::new();
    let shared = for_two(&rig);
    let life = rig.life();
    let whole = Size {
        count: 3,
        at_least: 2,
    };
    let request = under(&shared, member(1));
    let stop = Stop::default();
    let group = life.start_group(&request, Some(whole), &stop);
    let group = group.await.expect("two have room");
    assert_eq!(group.servers.len(), 2);
    let why = group.why_not_all.expect("why there is no third");
    assert!(why.message.contains("fleet one"), "{why:?}");
    let place = group.servers[1].server().and_then(|its| its.group.clone());
    let later = Request {
        place: place.clone(),
        ..under(&shared, member(2))
    };
    let refused = life.start(&later).await.expect_err("both still count");
    assert_eq!(refused.cause, Cause::CapReached);
    life.end(&group.servers[1].id).await.expect("ended");
    let second = life.start(&later).await.expect("there is room again");
    assert_eq!(second.record.name, group.servers[1].name);
    assert_eq!(
        second.record.server().and_then(|its| its.group.clone()),
        place
    );
    assert_eq!(second.record.labels, group.servers[1].labels);
    for id in [&group.servers[0].id, &second.record.id] {
        life.end(id).await.expect("ended");
    }
    rig.assert_settled();
}

/// Another server takes nothing of the limit, and an extension is held to it as a start is.
#[tokio::test]
async fn only_the_servers_with_these_keys_count_and_a_later_end_counts_too() {
    let rig = Rig::new();
    let shared = for_two(&rig);
    let other = rig.start(&request()).await;
    let life = rig.life();
    let first = life.start(&under(&shared, member(1))).await;
    let first = first.expect("there is room").record.id;
    write_down(&rig, &shared);
    let far = rig.end_time(HOURS * 3);
    let plan = life.quote_extension(&first, far);
    let longer = life.extend(&first, far).await;
    for refused in [plan, longer] {
        let refused = refused.expect_err("no room for so long");
        assert_eq!(refused.cause, Cause::CapReached);
        assert!(refused.message.contains("fleet one"), "{refused:?}");
    }
    assert_eq!(rig.server(&first).proved_end, Some(rig.end_time(HOURS)));
    for id in [&other, &first] {
        life.end(id).await.expect("ended");
    }
    rig.assert_settled();
}

/// Only a server that nobody ended counts as lost, and a lost one may be replaced without a question.
#[tokio::test]
async fn an_end_that_somebody_asked_for_is_written_down() {
    let rig = Rig::new();
    let (ended, lost) = (rig.start(&member(1)).await, rig.start(&member(2)).await);
    rig.life().end(&ended).await.expect("ended");
    let asked = rig.store.ends_asked().expect("read");
    assert!(asked.contains(ended.as_str()));
    assert!(!asked.contains(lost.as_str()));
    rig.life().end(&lost).await.expect("ended");
}

/// A server of a pool changes its name and keeps its end, its key and its money.
#[tokio::test]
async fn a_server_that_is_given_away_keeps_its_end_and_only_one_gets_it() {
    let rig = Rig::new();
    let id = rig.start(&member(1)).await;
    let before = rig.server(&id);
    let to = HandOver {
        name: "mine".to_owned(),
        ..HandOver::default()
    };
    let life = rig.life();
    let record = life.hand_over(&id, &to, |_| Ok(())).await.expect("given");
    assert_eq!(record.name, "mine");
    assert_eq!(rig.server(&id), before);
    let taken = anyrig_types::cause::Refusal::new(Cause::Busy, "taken", "ask again");
    let second = HandOver {
        name: "theirs".to_owned(),
        ..HandOver::default()
    };
    let refused = life.hand_over(&id, &second, |_| Err(taken.clone())).await;
    assert_eq!(refused.expect_err("somebody has it").cause, Cause::Busy);
    let names: Vec<_> = rig
        .records()
        .into_iter()
        .map(|record| record.name)
        .collect();
    assert!(
        !names.contains(&"theirs".to_owned()),
        "a refusal changes nothing"
    );
    rig.fake.pass_time(SignedDuration::from_mins(5));
    life.end(&id).await.expect("ended");
    rig.assert_settled();
}
