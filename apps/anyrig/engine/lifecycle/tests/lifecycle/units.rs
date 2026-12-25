//! A cap in the provider's own units stands beside the caps in dollars.

use anyrig_types::cause::Cause;

use crate::{
    caps::refused,
    rig::{Rig, request},
};

const ROOM: &str = "[caps]\nday = 100\nmonth = 100\n";
/// The fake asks 3.6 units for an hour, so four hours are 14.4 of them.
const LEFT: u64 = 1_000_000;

#[tokio::test]
async fn a_cap_in_units_refuses_before_the_provider_is_asked_for_a_start() {
    let rig = Rig::with_caps(ROOM, "units = 14\n");
    rig.fake.pay_in_units(LEFT);
    let refusal = refused(&rig, &request()).await;
    assert_eq!(refusal.cause, Cause::CapReached);
    for said in ["14.4", "compute units", "accounts.test.units"] {
        assert!(refusal.message.contains(said), "{}", refusal.message);
    }
}

#[tokio::test]
async fn what_an_open_server_can_still_use_is_set_aside_in_units() {
    let rig = Rig::with_caps(ROOM, "units = 15\n");
    rig.fake.pay_in_units(LEFT);
    let id = rig.start(&request()).await;
    let own = rig.server(&id).own_price.expect("a price in units");
    assert_eq!(own.unit, "compute units");
    let refusal = refused(&rig, &request()).await;
    assert_eq!(refusal.cause, Cause::CapReached, "a second one has no room");
    rig.life().end(&id).await.expect("ended");
    rig.assert_settled();
}

#[tokio::test]
async fn a_cap_in_units_is_no_cap_where_nobody_says_what_a_server_uses() {
    // Here the fake is paid in dollars alone.
    let rig = Rig::with_caps(ROOM, "units = 1000\n");
    let refusal = refused(&rig, &request()).await;
    assert_eq!(refusal.cause, Cause::CannotTell);
}

#[tokio::test]
async fn a_cap_in_units_opens_no_room_in_dollars() {
    let rig = Rig::with_caps("[caps]\nday = 1\n", "units = 1000\n");
    rig.fake.pay_in_units(LEFT);
    let refusal = refused(&rig, &request()).await;
    assert_eq!(refusal.cause, Cause::CapReached);
    assert!(refusal.message.contains('$'), "{}", refusal.message);
}
