//! What the bytes of a copy cost on their way. They count before the first one is sent, and where nobody knows their
//! price, a person reads that.

use anyrig_fake::ELSEWHERE;
use anyrig_types::{cause::Cause, money::Usd};
use serde_json::{Value, json};

use super::{Keeps, LARGE};
use crate::computer::{CONFIG, write_config};

/// What a GiB to the internet costs here: a dollar.
const EACH: Usd = Usd::from_micros(1_000_000);
/// The large file at that price, rounded up.
const LARGE_COSTS: u64 = 62_501;

impl Keeps {
    /// A provider that says what its traffic costs.
    fn with_a_price() -> Self {
        let keeps = Self::new();
        keeps.computer.cloud().costs_beside(Usd::ZERO, EACH);
        keeps.make("one", &[]);
        keeps
    }

    /// A server that lies in another region than the bucket.
    fn far(&self, more: &[&str]) {
        self.computer.cloud().go_wide();
        let words = [&["--region", ELSEWHERE], more].concat();
        self.computer.up("demo", &words);
    }

    fn cost_of_the_bucket(&self) -> u64 {
        let its = &self.open("bucket")[0]["cost_so_far"];
        its.as_u64().expect("an amount")
    }

    /// The most that the server can cost.
    fn server(&self) -> u64 {
        let all = self.computer.result(&["ps"]);
        let its = &all["servers"][0]["most_it_can_cost"];
        its.as_u64().unwrap_or_else(|| panic!("no amount: {all}"))
    }

    fn copies(&self, from: &str, to: &str) -> Value {
        self.computer.result(&["bucket", "copy", from, to])
    }

    /// Where a file that was not there goes.
    fn new_place(&self, name: &str) -> String {
        self.here(name).to_str().expect("text").to_owned()
    }
}

#[test]
fn what_leaves_a_bucket_costs_and_what_goes_into_it_from_here_does_not() {
    let keeps = Keeps::with_a_price();
    let from = keeps.write_large("data/model");
    let sent = keeps.copies(&from, "bucket:one/model");
    assert_eq!(sent["traffic"], json!(0), "{sent}");
    let before = keeps.cost_of_the_bucket();
    let back = keeps.copies("bucket:one/model", &keeps.new_place("back"));
    assert_eq!(back["traffic"], json!(LARGE_COSTS), "{back}");
    assert_eq!(keeps.cost_of_the_bucket() - before, LARGE_COSTS);
}

#[test]
fn a_price_that_nobody_knows_is_said_and_is_no_price_of_nothing() {
    let keeps = Keeps::new();
    keeps.make("one", &[]);
    let from = keeps.write("data/a", "text");
    keeps.copies(&from, "bucket:one/a");
    let to = keeps.new_place("back");
    let words = ["bucket", "copy", "bucket:one/a", &to, "--yes"];
    let said = keeps.computer.run(&words);
    let said = String::from_utf8(said.stdout).expect("text");
    assert!(
        said.contains("Nobody says what all of its traffic costs"),
        "{said}"
    );
    let again = keeps.copies("bucket:one/a", &keeps.new_place("again"));
    assert_eq!(again["traffic"], Value::Null, "{again}");
}

/// The caps refuse it before a byte has left, and a file that is there already costs nothing more.
#[test]
fn a_fetch_that_the_caps_have_no_room_for_fetches_nothing() {
    let keeps = Keeps::with_a_price();
    let from = keeps.write_large("data/model");
    keeps.copies(&from, "bucket:one/model");
    write_config(&keeps.computer, &CONFIG.replace("day = 10", "day = 0.05"));
    let to = keeps.new_place("back");
    let fetch = ["bucket", "copy", "bucket:one/model", &to, "--yes"];
    keeps.computer.refused(&fetch, Cause::CapReached);
    assert!(!keeps.here("back").exists());
    write_config(&keeps.computer, CONFIG);
    assert!(keeps.computer.run(&fetch).status.success());
}

/// Nobody knows how much of it had left, so all of it counts.
#[test]
fn a_fetch_that_is_killed_counts_as_all_that_could_have_left() {
    let keeps = Keeps::with_a_price();
    let from = keeps.write_large("data/model");
    keeps.copies(&from, "bucket:one/model");
    let before = keeps.cost_of_the_bucket();
    let to = keeps.new_place("back");
    let fetch = ["bucket", "copy", "bucket:one/model", &to, "--yes"];
    drop(keeps.computer.until("keep.fetch-counted", &fetch));
    assert_eq!(keeps.cost_of_the_bucket() - before, LARGE_COSTS);
    keeps.settles();
    assert_eq!(keeps.cost_of_the_bucket() - before, LARGE_COSTS);
}

/// The bucket and the server are at the same provider. In one region nothing is charged between them, and from another
/// one the server sends to the internet.
#[test]
fn a_server_in_the_region_of_the_bucket_sends_for_nothing_and_one_elsewhere_does_not() {
    let near = Keeps::with_a_price();
    near.computer.up("demo", &[]);
    let make = format!("head -c {LARGE} /dev/zero > model");
    let made = |keeps: &Keeps| {
        let words = ["exec", "demo", "--", "sh", "-c", &make];
        assert!(keeps.computer.run(&words).status.success());
    };
    made(&near);
    let sent = near.copies("server:demo:model", "bucket:one/model");
    assert_eq!(sent["traffic"], json!(0), "{sent}");

    let far = Keeps::with_a_price();
    far.far(&[]);
    made(&far);
    let (server, bucket) = (far.server(), far.cost_of_the_bucket());
    let sent = far.copies("server:demo:model", "bucket:one/model");
    // Once out of the server, and once more out of the bucket, because a file in pieces is read back whole.
    assert_eq!(sent["traffic"], json!(LARGE_COSTS * 2), "{sent}");
    assert_eq!(far.server() - server, LARGE_COSTS);
    assert_eq!(far.cost_of_the_bucket() - bucket, LARGE_COSTS);
}

/// What a server sends counts against its caps, and not a byte of a refused copy leaves it.
#[test]
fn a_server_sends_nothing_that_its_caps_have_no_room_for() {
    let keeps = Keeps::with_a_price();
    keeps.far(&["--for", "1h"]);
    let make = "head -c 134217728 /dev/zero > model";
    let words = ["exec", "demo", "--", "sh", "-c", make];
    assert!(keeps.computer.run(&words).status.success());
    let before = keeps.server();
    // $0.125 for the way there and as much where it is read back, beside the $0.36 of the server. Each of the two alone
    // would fit.
    write_config(&keeps.computer, &CONFIG.replace("day = 10", "day = 0.55"));
    let copy = [
        "bucket",
        "copy",
        "server:demo:model",
        "bucket:one/model",
        "--yes",
    ];
    let why = keeps.computer.refused(&copy, Cause::CapReached);
    assert!(why["message"].to_string().contains("$0.25"), "{why}");
    assert_eq!(keeps.files("one"), [] as [String; 0]);
    assert_eq!(keeps.server(), before);
}

/// What was announced with the start is set aside already, so the copy takes it from there and nothing twice.
#[test]
fn traffic_that_was_announced_is_not_counted_a_second_time() {
    let keeps = Keeps::with_a_price();
    keeps.far(&["--traffic-out", "1G"]);
    let make = "head -c 1048576 /dev/zero > model";
    let words = ["exec", "demo", "--", "sh", "-c", make];
    assert!(keeps.computer.run(&words).status.success());
    let before = keeps.server();
    keeps.copies("server:demo:model", "bucket:one/model");
    assert_eq!(keeps.server(), before);
}

/// What a copy sent beyond the announced traffic stays counted when the end moves, and it is not in there twice.
#[test]
fn a_later_end_keeps_the_traffic_of_a_copy_and_counts_it_once() {
    let keeps = Keeps::with_a_price();
    keeps.far(&["--for", "2h"]);
    let make = "head -c 1048576 /dev/zero > model";
    let words = ["exec", "demo", "--", "sh", "-c", make];
    assert!(keeps.computer.run(&words).status.success());
    let hours = keeps.server();
    keeps.copies("server:demo:model", "bucket:one/model");
    let before = keeps.server();
    assert_eq!(before - hours, 977);
    let longer = ["extend", "demo", "--for", "1h", "--yes"];
    keeps.computer.result(&longer);
    assert_eq!(keeps.server() - before, 360_000);
    let now = keeps.server();
    drop(keeps.computer.until("extend.reserved", &longer));
    assert_eq!(keeps.server() - now, 360_000);
    // The hours stay set aside, and asking again takes nothing twice.
    keeps.settles();
    keeps.computer.result(&longer);
    assert_eq!(keeps.server() - now, 360_000);
}

#[test]
fn the_size_of_the_large_file_is_what_its_price_was_worked_out_from() {
    let exact = LARGE * EACH.micros();
    assert_eq!(exact.div_ceil(1 << 30), LARGE_COSTS);
}
