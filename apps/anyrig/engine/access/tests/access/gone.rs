//! What happens to a rented server while a command or a connection counts on it.

use anyrig_access::{Access, Ends, LIMITS, boot};
use anyrig_base::{clock::Clock, random, stop::Asked};
use anyrig_provider_contract::{Keys, Order, Provider};
use anyrig_types::cause::Cause;
use jiff::SignedDuration;

use crate::rig::{Heard, Rig};

/// The server is gone, and another one has its address now. It even takes the same login, so only its host
/// key tells the two apart.
#[tokio::test]
async fn another_server_at_the_address_is_never_used() {
    let rig = Rig::new().await;
    rig.run(&["true"]).await;
    let server = rig.record.server().expect("a server");
    let id = server.provider_id.as_deref().expect("its ID");
    let before = rig.fake.address(id).await.expect("asked");
    rig.fake.end_in_console(id);
    let stranger = random::record_id(rig.fake.now()).expect("an ID");
    let made = Access::new(&rig.home, &stranger, LIMITS).make_keys().await;
    let keys = Keys {
        login: rig.more.login.clone(),
        host: made.expect("keys").host,
    };
    let other = Order {
        tag: stranger.clone(),
        name: "other".to_owned(),
        project: None,
        server_type: server.server_type.clone(),
        region: server.region.clone(),
        capacity: server.capacity,
        end: server.reserved_end,
        boot: boot(&stranger, &keys, None, false),
        keys,
        wishes: anyrig_provider_contract::Wishes::default(),
    };
    let other = rig.fake.start(&other).await.expect("started");
    // The connection went with its server.
    rig.doors.cut();
    assert_eq!(rig.fake.address(&other.id).await.expect("asked"), before);
    let runs = rig.runs().len();
    let refusal = rig.try_run(&["true"]).await.expect_err("another server");
    assert_eq!(refusal.cause, Cause::HostKey, "{refusal:?}");
    assert_eq!(rig.runs().len(), runs);
}

/// The server's own end is another story than a broken cable.
#[tokio::test]
#[cfg_attr(
    not(target_os = "linux"),
    ignore = "only Linux can end what still runs on the played server"
)]
async fn a_command_that_its_server_took_along_says_so() {
    let rig = Rig::new().await;
    let words = ["sh", "-c", "echo before; sleep 100; echo after"];
    let asked = Asked::default();
    let out = Heard::default();
    let ends = Ends {
        out: out.end(),
        ..Ends::default()
    };
    let end = async {
        out.hears("before\n").await;
        rig.fake.pass_time(SignedDuration::from_hours(3));
        rig.doors.cut();
    };
    let (ran, ()) = tokio::join!(rig.run_with(&words, None, ends, &asked), end);
    let refusal = ran.expect_err("nobody saw its end");
    assert_eq!(refusal.cause, Cause::ConnectionLost);
    assert!(refusal.message.contains("to end by itself"), "{refusal:?}");
}
