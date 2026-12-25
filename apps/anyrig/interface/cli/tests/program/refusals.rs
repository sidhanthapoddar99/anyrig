//! Every refusal of the commands for a server's life: its cause, its exit code, and that nothing was left.

use anyrig_fake::{Operation, Trouble};
use anyrig_types::cause::Cause;
use serde_json::json;

use crate::computer::{CONFIG, Computer, PROJECT, text, write_config};

const UP: [&str; 4] = ["up", "--type", "t3.small", "--yes"];

fn up<'a>(more: &[&'a str]) -> Vec<&'a str> {
    [&UP[..], more].concat()
}

/// It is refused in JSON and in words, and the fix says this.
#[track_caller]
fn refused(computer: &Computer, words: &[&str], cause: Cause, fix: &str) {
    let error = computer.refused(words, cause);
    let said = error["fix"].as_str().expect("text");
    assert!(said.contains(fix), "{words:?}: {said}");
    assert_eq!(computer.cloud().starts(), 0, "{words:?}");
}

#[test]
fn a_start_that_was_asked_for_wrongly_says_how_to_ask() {
    let computer = Computer::ready();
    for (words, cause, fix) in [
        (vec!["up", "--yes"], Cause::Usage, "--type t3.small"),
        (
            up(&["--account", "other"]),
            Cause::Usage,
            "Use one of: work",
        ),
        (up(&["--for", "59m"]), Cause::Usage, "an hour or more"),
        (up(&["--for", "2"]), Cause::Usage, "anyrig --help"),
        (up(&["--for", "-2h"]), Cause::Usage, "anyrig --help"),
        (up(&["--max-usd", "five"]), Cause::Usage, "anyrig --help"),
        (up(&["--name", ""]), Cause::Usage, "anyrig --help"),
        (
            up(&["--name", "rec_00000000000000000000000000"]),
            Cause::Usage,
            "anyrig --help",
        ),
        (up(&["--label", "run="]), Cause::Usage, "anyrig --help"),
        (up(&["--label", "run"]), Cause::Usage, "anyrig --help"),
        (
            up(&["--label", "run=7", "--label", "run=8"]),
            Cause::Usage,
            "each label once",
        ),
        (up(&["--key", " "]), Cause::Usage, "anyrig --help"),
        (up(&["--dry-run"]), Cause::Usage, "anyrig --help"),
        (
            up(&["--region", "moon-1"]),
            Cause::WrongRegion,
            "another region",
        ),
        (
            up(&["--capacity", "spot"]),
            Cause::WrongRegion,
            "another region",
        ),
        (
            up(&["--max-usd", "1.43"]),
            Cause::CapReached,
            "raise the limit",
        ),
        (up(&["--for", "25h"]), Cause::CapReached, "caps.hours"),
    ] {
        refused(&computer, &words, cause, fix);
    }
    assert_eq!(computer.result(&["history"])["servers"], json!([]));
    assert_eq!(computer.result(&["ps"])["open_servers"], 0);
    computer.up("exactly", &["--max-usd", "1.44"]);
}

#[test]
fn a_config_that_does_not_reach_is_named() {
    for (config, cause, fix) in [
        ("", Cause::Usage, "[accounts.<name>]".to_owned()),
        (
            &CONFIG.replace("account = \"work\"", ""),
            Cause::Usage,
            "defaults.account".to_owned(),
        ),
        (
            &CONFIG.replace("region = \"nowhere-1\"", ""),
            Cause::Usage,
            "accounts.work.region".to_owned(),
        ),
        (
            &CONFIG.replace("day = 10", ""),
            Cause::NoCap,
            "caps.day".to_owned(),
        ),
        (
            &CONFIG.replace("day = 10", "day = 1"),
            Cause::CapReached,
            "caps.day".to_owned(),
        ),
        (
            &CONFIG.replace("day = 10", "dya = 1"),
            Cause::Config,
            String::new(),
        ),
    ] {
        let computer = Computer::new();
        computer.project(PROJECT);
        write_config(&computer, config);
        for words in [&UP[..], &["up", "--type", "t3.small", "--dry-run"]] {
            refused(&computer, words, cause, &fix);
        }
    }
}

/// Before anything is written, also not the database.
#[test]
fn a_provider_that_is_not_built_yet_is_refused_first() {
    let computer = Computer::ready();
    let (name, called) = if cfg!(feature = "aws") {
        ("google-cloud", "Google Cloud")
    } else {
        ("aws", "Amazon Web Services")
    };
    write_config(&computer, &CONFIG.replace("fake", name));
    computer.project(&PROJECT.replace("fake", name));
    for name in ["anyrig.db", "anyrig.db-wal", "anyrig.db-shm"] {
        let _ = std::fs::remove_file(computer.home().join(name));
    }
    for words in [
        &UP[..],
        &["up", "--type", "t3.small", "--dry-run"],
        &UP[..3],
    ] {
        let error = computer.refused(words, Cause::Unsupported);
        let message = error["message"].as_str().expect("text");
        assert!(message.contains(&format!("{called} is not built into anyrig yet")));
        assert!(!computer.home().join("anyrig.db").exists());
    }
}

#[test]
fn without_a_terminal_it_never_guesses_a_yes() {
    let computer = Computer::ready();
    let id = computer.up("demo", &[]);
    for words in [
        &["up", "--type", "t3.small"][..],
        &["extend", "demo", "--for", "1h"],
        &["down", "demo"],
    ] {
        let output = computer.run(words);
        assert_eq!(output.status.code(), Some(2), "{words:?}");
        let said = text(&output.stderr);
        assert!(
            said.contains("--yes") && said.contains("--dry-run"),
            "{said}"
        );
        assert_eq!(text(&output.stdout), "");
    }
    assert_eq!(computer.cloud().starts(), 1);
    let servers = &computer.result(&["ps"])["servers"];
    assert_eq!(
        (&servers[0]["id"], &servers[0]["proved_end"]),
        (&json!(id), &json!("2026-01-01T04:00:00Z"))
    );
}

#[test]
fn what_the_provider_refuses_keeps_its_cause_and_leaves_nothing() {
    for (operation, trouble, cause) in [
        (Operation::Offers, Trouble::Offline, Cause::Unreachable),
        (
            Operation::Offers,
            Trouble::TooManyRequests,
            Cause::RateLimited,
        ),
        (Operation::Account, Trouble::NoLogin, Cause::NoLogin),
        (
            Operation::Account,
            Trouble::LoginExpired,
            Cause::LoginExpired,
        ),
        (Operation::Start, Trouble::NotAllowed, Cause::NotAllowed),
        (Operation::Start, Trouble::QuotaFull, Cause::QuotaFull),
        (Operation::Start, Trouble::NoCapacity, Cause::NoCapacity),
        (Operation::Start, Trouble::NoTimer, Cause::EndNotProved),
    ] {
        let computer = Computer::ready();
        match trouble {
            // It is asked again and again, so once would not be enough.
            Trouble::TooManyRequests => computer.cloud().be_crowded(1),
            _ => computer.cloud().make_trouble(operation, trouble),
        }
        let (code, answer) = computer.json(&UP);
        assert_eq!(answer["error"]["cause"], cause.name(), "{trouble:?}");
        assert_eq!(code, i32::from(cause.exit_code()));
        assert_eq!(computer.cloud().left(), [], "{trouble:?}");
        let listed = computer.result(&["ps"]);
        assert_eq!(
            (&listed["servers"], &listed["problems"]),
            (&json!([]), &json!([]))
        );
    }
}

#[test]
fn an_end_and_an_extension_name_one_server_or_are_refused() {
    let computer = Computer::ready();
    let first = computer.up("twin", &["--label", "run=7"]);
    let second = computer.up("twin", &["--label", "run=7"]);
    for (words, cause, says) in [
        (
            vec!["down", "twin", "--yes"],
            Cause::Usage,
            vec![&first, &second],
        ),
        (
            vec!["extend", "twin", "--for", "1h", "--yes"],
            Cause::Usage,
            vec![&first, &second],
        ),
        (
            vec!["down", "--label", "run=7", "--yes"],
            Cause::Usage,
            vec![&first, &second],
        ),
        (
            vec!["down", "--label", "run=8", "--yes"],
            Cause::NotFound,
            vec![],
        ),
        (
            vec!["down", "--label", "run=", "--yes"],
            Cause::Usage,
            vec![],
        ),
        (vec!["down", "", "--yes"], Cause::Usage, vec![]),
        (vec!["down", "--yes"], Cause::Usage, vec![]),
        (
            vec!["down", "twin", "--many", "--yes"],
            Cause::Usage,
            vec![],
        ),
        (
            vec!["down", "twin", "--label", "run=7", "--yes"],
            Cause::Usage,
            vec![],
        ),
        (vec!["down", "other", "--yes"], Cause::NotFound, vec![]),
        (
            vec!["down", "rec_00000000000000000000000000", "--yes"],
            Cause::NotFound,
            vec![],
        ),
        (
            vec!["extend", "other", "--for", "1h", "--yes"],
            Cause::NotFound,
            vec![],
        ),
        (vec!["extend", &first, "--yes"], Cause::Usage, vec![]),
        (
            vec!["extend", &first, "--for", "0h", "--yes"],
            Cause::Usage,
            vec![],
        ),
        (
            vec!["extend", &first, "--for", "30h", "--yes"],
            Cause::CapReached,
            vec![],
        ),
    ] {
        let error = computer.refused(&words, cause);
        let message = error["message"].as_str().expect("text");
        for id in says {
            assert!(message.contains(id.as_str()), "{words:?}: {message}");
        }
    }
    assert_eq!(computer.cloud().left().len(), 2, "nothing was ended");

    let ended = computer.result(&["down", "--label", "run=7", "--many"]);
    assert_eq!(ended["servers"].as_array().map(Vec::len), Some(2));
    assert_eq!(computer.cloud().left(), []);
    let again = computer.result(&["down", "--label", "run=7"]);
    assert_eq!(again["servers"][0]["outcome"], "already-gone");
    computer.refused(&["extend", &first, "--for", "1h", "--yes"], Cause::NotFound);
}

#[test]
fn one_end_that_fails_stops_no_other() {
    let computer = Computer::ready();
    for name in ["one", "two", "three"] {
        computer.up(name, &["--label", "run=7"]);
    }
    computer
        .cloud()
        .make_trouble(Operation::End, Trouble::NotAllowed);
    let (code, answer) = computer.json(&["down", "--label", "run=7", "--many"]);
    assert_eq!(code, i32::from(Cause::NotAllowed.exit_code()));
    let left = &computer.result(&["ps"])["servers"];
    assert_eq!(
        left.as_array().map(Vec::len),
        Some(1),
        "the other two are gone"
    );
    let message = answer["error"]["message"].as_str().expect("text");
    let id = left[0]["id"].as_str().expect("an ID");
    assert!(
        message.contains(&format!("({id}) is not confirmed as gone")),
        "{message}"
    );
    assert_eq!(message.matches(" is gone").count(), 2, "{message}");
    computer.result(&["down", "--label", "run=7"]);
    assert_eq!(computer.cloud().left(), []);
}
