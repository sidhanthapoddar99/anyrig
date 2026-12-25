//! What still bills without a server: one list, each thing in it once, at the one price that every other page shows.

use anyrig_fake::{Operation, Trouble};
use serde_json::{Value, json};

use super::{DAY, Keeps, images::SETUP};
use crate::computer::{CONFIG, write_config};

fn still(keeps: &Keeps) -> Value {
    let still = keeps.computer.result(&["cost", "--still-billing"]);
    keeps.computer.a_while_later();
    still
}

/// The kind, the provider's own ID and the price of each.
fn things(still: &Value) -> Vec<(String, String, Value)> {
    let word = |one: &Value, name: &str| one[name].as_str().unwrap_or("nothing").to_owned();
    let all = still["things"].as_array().expect("a list").iter();
    let all = all.map(|one| (word(one, "kind"), word(one, "id"), one["per_month"].clone()));
    let mut all: Vec<_> = all.collect();
    all.sort_by(|a, b| (&a.0, &a.1).cmp(&(&b.0, &b.1)));
    all
}

/// The same of the first one in its own list.
fn by_its_list(keeps: &Keeps, what: &str) -> (String, String, Value) {
    let one = keeps.open(what).remove(0);
    let id = one["provider_id"].as_str().expect("an ID").to_owned();
    (what.to_owned(), id, one["per_month"].clone())
}

#[test]
fn each_thing_stands_there_once_and_at_the_price_of_its_own_list() {
    let keeps = Keeps::new();
    // Two logins that open one account.
    let second = "[accounts.again]\nprovider = \"fake\"\nprofile = \"other\"\nregion = \"nowhere-1\"\n\n[caps]";
    write_config(&keeps.computer, &CONFIG.replace("[caps]", second));
    keeps.make("files", &[]);
    keeps.computer.up("demo", &["--for", "2h"]);
    let make = ["snapshot", "make", "demo", "--name", "disk"];
    keeps.computer.result(&make);
    let cloud = keeps.computer.cloud();
    let bucket = keeps.place("bucket", "files");
    let kept = || ["bucket", "snapshot"].map(|what| by_its_list(&keeps, what));
    // The disk of a server that runs is in the price of the server.
    let now = still(&keeps);
    assert_eq!(things(&now), kept(), "{now}");
    assert_eq!(now["at_least"], false, "{now}");
    let sum = |now: &Value| {
        let all = things(now)
            .into_iter()
            .filter_map(|(_, _, price)| price.as_u64());
        json!(all.sum::<u64>())
    };
    assert_eq!(now["per_month"], sum(&now));

    // Its server is gone and nobody has looked yet, so its record still counts the server with its disk.
    cloud.let_disks_stay();
    cloud.end_in_console(&cloud.held()[0].id);
    assert_eq!(things(&still(&keeps)), kept());
    // The disk that somebody else's server left bills on, and nothing else of it.
    cloud.end_in_console(&cloud.start_by_hand("theirs"));
    let after = still(&keeps);
    let all = things(&after);
    let kinds: Vec<_> = all.iter().map(|one| one.0.as_str()).collect();
    assert_eq!(kinds, ["bucket", "disk", "snapshot"], "{after}");
    assert_eq!(after["per_month"], sum(&after));

    // What no list shows any more goes on counting, as in every cap.
    cloud.hide_kept(&bucket);
    assert_eq!(things(&still(&keeps)), all);
}

/// The account shows an image and the snapshot that it is made of. The price of the image is that of both.
#[test]
fn an_image_and_the_snapshot_below_it_are_one_thing() {
    let keeps = Keeps::with_a_recipe(SETUP);
    keeps.computer.result(&["image", "build", "tools"]);
    let shown = keeps.computer.result(&["ps", "--all"]);
    let shown = shown["everything"][0]["things"].as_array().expect("a list");
    let kinds: Vec<_> = shown.iter().map(|one| &one["kind"]).collect();
    assert_eq!(kinds.len(), 2, "{shown:?}");
    assert!(shown.iter().all(|one| one["whose"] == "ours"), "{shown:?}");
    keeps.computer.a_while_later();
    let now = still(&keeps);
    assert_eq!(things(&now), [by_its_list(&keeps, "image")], "{now}");
}

/// Somebody else's snapshot has no price in any list of anyrig's, and it is still one that bills.
#[test]
fn a_price_that_nobody_knows_makes_the_sum_the_least() {
    let keeps = Keeps::new();
    keeps.make("files", &[]);
    let cloud = keeps.computer.cloud();
    let theirs = cloud.keep_snapshot(3 << 30);
    for trouble in [Trouble::NoPrice, Trouble::FreeOfCharge] {
        cloud.make_trouble(Operation::KeptPrice, trouble);
        let now = still(&keeps);
        let one = things(&now).into_iter().find(|one| one.1 == theirs);
        assert_eq!(one.expect("it is there").2, Value::Null, "{now}");
        assert_eq!(
            (&now["not_priced"], &now["at_least"]),
            (&json!(1), &json!(true))
        );
        // anyrig's own price stands in its record, so nobody has to be asked for it.
        assert_eq!(now["per_month"], keeps.open("bucket")[0]["per_month"]);
        cloud.forget_troubles();
    }
    let now = still(&keeps);
    assert_eq!(
        (&now["not_priced"], &now["at_least"]),
        (&json!(0), &json!(false))
    );
}

/// In a report it stands with what it did cost, and not with what it bills.
#[test]
fn what_is_kept_is_in_the_report_and_in_its_file() {
    let keeps = Keeps::new();
    keeps.make("files", &[]);
    let cloud = keeps.computer.cloud();
    cloud.pass_time(DAY * 4);
    let so_far = keeps.open("bucket")[0]["cost_so_far"].clone();
    let report = keeps.computer.result(&["cost", "--by", "server"]);
    let total = &report["total"];
    assert_eq!(
        (&total["kept"], &total["kept_cost"]),
        (&json!(1), &so_far),
        "{report}"
    );
    assert_eq!((&total["cost"], &total["servers"]), (&so_far, &json!(0)));
    assert_eq!(report["rows"][0]["name"], "bucket files", "{report}");
    assert!(report["rows"][0]["kept_id"].is_string());
}
