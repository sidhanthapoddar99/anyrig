//! How long the kept list counts, for whoever looks around and for a start.

use anyrig_provider_contract::Provider;
use jiff::SignedDuration;

use super::Bench;
use crate::rental::sdl::ANYWHERE;

/// Whoever looks around gets a list of the last ten minutes, and a start one of the last five. Whoever wants a new one
/// always asks.
#[tokio::test]
async fn a_start_takes_a_newer_list_than_a_look_around() {
    for (minutes, asks) in [
        (4, [false, false, true]),
        (6, [false, true, true]),
        (11, [true, true, true]),
    ] {
        for (which, asks) in asks.into_iter().enumerate() {
            let bench = Bench::new();
            let first = bench.akash.offers(ANYWHERE).await.expect("a list");
            let then = bench.hands.read();
            bench.hands.turn(SignedDuration::from_mins(minutes));
            let now = bench.hands.read();
            let its = match which {
                0 => bench.akash.offers(ANYWHERE).await,
                1 => bench.akash.offers_of(ANYWHERE, "cpu.2", None).await,
                _ => bench.akash.offers_anew(ANYWHERE).await,
            };
            let its = its.expect("a list");
            let wanted = if asks { now } else { then };
            assert!(
                its.iter().all(|one| one.as_of == wanted),
                "{minutes} minutes, {which}"
            );
            assert_eq!(its.len(), if which == 1 { 1 } else { first.len() });
        }
    }
}
