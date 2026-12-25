//! What the project file in force does to a start and an extension.

use anyrig_lifecycle::Request;
use anyrig_types::{cause::Cause, money::Usd};
use jiff::SignedDuration;

use crate::{
    caps::{hours, refused},
    rig::{HOURS, Rig, request},
};

/// What the project file of these tests says, with these caps.
fn project(caps: &str) -> String {
    format!("name = \"loom\"\nproviders = [\"fake\"]\n\n[caps]\n{caps}\n")
}

fn of(project: &str) -> Request {
    Request {
        project: Some(project.to_owned()),
        ..request()
    }
}

#[tokio::test]
async fn the_cap_of_a_project_counts_its_own_servers_and_only_them() {
    let mut rig = Rig::new();
    rig.in_project(&project("day = 2"));
    let ours = rig.start(&of("loom")).await;
    let refusal = refused(&rig, &of("loom")).await;
    assert_eq!(refusal.cause, Cause::CapReached);
    assert!(
        refusal
            .message
            .contains("the cap of $2.00 for the last 24 hours, for project loom"),
        "{refusal:?}"
    );
    assert!(
        refusal.fix.contains("raise caps.day in /") && refusal.fix.contains("anyrig.toml"),
        "{refusal:?}"
    );
    // Neither an extension of its server may pass it.
    let longer = rig.life().extend(&ours, rig.end_time(HOURS + 2)).await;
    assert_eq!(longer.expect_err("no room").cause, Cause::CapReached);
    // A server of no project, or of another one, is none of its business.
    let other = rig.start(&of("weave")).await;
    let loose = rig.start(&request()).await;
    let quote = rig.life().quote(&of("weave")).await.expect("room");
    assert!(quote.rooms.iter().all(|room| room.project.is_none()));

    let limits = rig.snapshot().limits;
    let row = limits.last().expect("a row for the project");
    assert_eq!(row.project.as_deref(), Some("loom"));
    assert_eq!(row.cap, Usd::parse("2"));
    assert_eq!(row.used.checked_add(row.reserved), Some(hours(4)));
    for id in [ours, other, loose] {
        rig.life().end(&id).await.expect("ended");
    }
}

/// The file may come from anybody, so its cap is none that the person has set.
#[tokio::test]
async fn a_project_file_never_makes_room_or_stands_in_for_a_cap() {
    let mut rig = Rig::with_caps("", "");
    rig.in_project(&project("day = 1000"));
    assert_eq!(refused(&rig, &of("loom")).await.cause, Cause::NoCap);
    let mut rig = Rig::with_caps("[defaults]\nhours = 2\n[caps]\nday = 1\nhours = 2\n", "");
    rig.in_project(&project("day = 1000\nhours = 24"));
    let refusal = refused(&rig, &of("loom")).await;
    assert!(
        refusal.message.contains("caps.hours in config.toml"),
        "{refusal:?}"
    );
    let short = Request {
        time: SignedDuration::from_hours(2),
        ..of("loom")
    };
    let first = rig.start(&short).await;
    let refusal = refused(&rig, &short).await;
    assert!(
        refusal.message.contains("over all accounts together"),
        "{refusal:?}"
    );
    rig.life().end(&first).await.expect("ended");
}

#[tokio::test]
async fn the_longest_hours_of_a_project_hold_for_its_servers() {
    let mut rig = Rig::new();
    rig.in_project(&project("hours = 3"));
    let refusal = refused(&rig, &of("loom")).await;
    assert_eq!(refusal.cause, Cause::CapReached);
    assert!(
        refusal.message.contains("allows at most 3 hours"),
        "{refusal:?}"
    );
    assert!(refusal.message.contains("anyrig.toml"), "{refusal:?}");
    let short = Request {
        time: SignedDuration::from_hours(3),
        ..of("loom")
    };
    let id = rig.start(&short).await;
    let longer = rig.life().extend(&id, rig.end_time(4)).await;
    assert_eq!(longer.expect_err("too long").cause, Cause::CapReached);
    let other = rig.start(&request()).await;
    for id in [id, other] {
        rig.life().end(&id).await.expect("ended");
    }
}
