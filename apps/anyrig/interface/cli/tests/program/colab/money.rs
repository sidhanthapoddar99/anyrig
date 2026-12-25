//! What Google Colab says about money: units that are left, and no bill at all.

use super::*;

#[test]
fn a_provider_without_a_bill_says_so_and_never_shows_an_empty_one() {
    let lab = Lab::new();
    let its = &lab.computer;
    assert!(lab.at_a_terminal(&["login", "lab"]).ended().success());
    let why = its.refused(&["cost", "--billed"], Cause::Unsupported);
    let words = why["message"].as_str().expect("text");
    assert!(words.contains("no bill"), "{why}");
}

#[test]
fn its_units_stand_with_their_rate_and_say_what_an_hour_used() {
    let lab = Lab::new();
    let its = &lab.computer;
    assert!(lab.at_a_terminal(&["login", "lab"]).ended().success());
    let credits = its.result(&["credits"]);
    let units = &credits["accounts"][0]["credits"][0]["left"];
    assert_eq!(units["unit"], "compute units", "{credits}");
    assert!(units["worth"]["from"].is_string(), "{credits}");
    lab.up();
    its.result(&["down", "demo"]);
    let report = its.result(&["report"]);
    let used = &report["total"]["units"][0];
    assert_eq!(used["unit"], "compute units", "{report}");
    assert_eq!(used["at_least"], false, "{report}");
    // A T4 takes 1.76 units an hour, and a begun hour counts whole.
    assert_eq!(used["amount"], "1.76", "{report}");
}
