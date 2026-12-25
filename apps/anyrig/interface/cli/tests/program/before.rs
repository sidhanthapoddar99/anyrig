//! What a person needs before a start: is it set up, what can be started, and what this project may do.

use std::{collections::BTreeMap, fs, os::unix::fs::symlink};

use anyrig_fake::{Operation, Trouble};
use anyrig_types::cause::Cause;
use serde_json::{Value, json};

use crate::{
    computer::{CONFIG, Computer, PROJECT, text, write_config},
    pty::Pty,
};

const UP: [&str; 3] = ["up", "--type", "t3.small"];

fn said(computer: &Computer, words: &[&str]) -> String {
    text(&computer.run(words).stdout).to_owned()
}

#[test]
fn the_status_says_whether_each_account_is_ready_and_how_to_fix_it() {
    let computer = Computer::ready();
    write_config(
        &computer,
        &format!("{CONFIG}\n[accounts.later]\nprovider = \"google-cloud\"\nprofile = \"p\"\n"),
    );
    let status = computer.result(&["status"]);
    let find = |name: &str| {
        let mut accounts = status["accounts"].as_array().expect("a list").iter();
        accounts
            .find(|one| one["account"] == name)
            .expect(name)
            .clone()
    };
    let work = find("work");
    assert_eq!(
        (&work["state"], &work["may_start"]),
        (&json!("ready"), &json!(true))
    );
    assert!(work["account_id"].is_string(), "{work}");
    assert_eq!(work["missing"], json!([]));
    assert_eq!(find("later")["state"], "not-built");
    let provider = |name: &str| {
        let mut all = status["providers"].as_array().expect("a list").iter();
        all.find(|one| one["name"] == name).expect(name).clone()
    };
    assert_eq!(provider("google-cloud")["built"], false);
    assert_eq!(status["project"]["name"], "weave");
    let words = said(&computer, &["status"]);
    for part in [
        "ready",
        "weave: only fake",
        "Not built into this version yet: ",
    ] {
        assert!(words.contains(part), "{part}: {words}");
    }

    // A login that ran out.
    computer
        .cloud()
        .make_trouble(Operation::Account, Trouble::LoginExpired);
    computer
        .cloud()
        .make_trouble(Operation::MayStart, Trouble::LoginExpired);
    let status = computer.result(&["status"]);
    let mut accounts = status["accounts"].as_array().expect("a list").iter();
    let work = accounts.find(|one| one["account"] == "work").expect("work");
    assert_ne!(work["state"], "ready");
    let missing = work["missing"].as_array().expect("a list");
    assert!(
        !missing.is_empty() && missing.iter().all(|why| why["fix"] != ""),
        "{work}"
    );
}

#[test]
fn the_status_asks_nobody_when_it_is_told_so_and_works_on_an_empty_computer() {
    let computer = Computer::new();
    let status = computer.result(&["status"]);
    assert_eq!(
        (&status["accounts"], &status["project"]),
        (&json!([]), &Value::Null)
    );
    assert!(said(&computer, &["status"]).contains("No account is set up yet"));

    let computer = Computer::ready();
    for operation in [Operation::Account, Operation::MayStart] {
        computer.cloud().make_trouble(operation, Trouble::Offline);
    }
    let status = computer.result(&["status", "--offline"]);
    let work = &status["accounts"][0];
    assert_eq!(
        (&work["state"], &work["missing"]),
        (&json!("not-asked"), &json!([]))
    );
    assert_eq!(work["region"], "nowhere-1");
    // The trouble is still there for the one that asks, so nobody asked before.
    let work = computer.result(&["status"])["accounts"][0].take();
    assert_eq!(work["state"], "cannot-tell", "{work}");
}

#[test]
fn the_smallest_policy_is_printed_or_it_says_why_not() {
    let computer = Computer::new();
    computer.refused(&["status", "--policy", "nowhere"], Cause::Usage);
    computer.refused(&["status", "--policy", "google-cloud"], Cause::Unsupported);
    let output = computer.run(&["status", "--policy", "aws"]);
    if output.status.success() {
        let policy: Value = serde_json::from_slice(&output.stdout).expect("JSON alone");
        assert!(policy["Statement"].is_array());
        let asked = computer.result(&["status", "--policy", "aws"]);
        assert_eq!(asked["policy"], policy);
    } else {
        let code = i32::from(Cause::Unsupported.exit_code());
        assert_eq!(output.status.code(), Some(code));
    }
}

#[test]
fn the_types_are_found_by_need_and_an_unknown_one_never_fits() {
    let computer = Computer::ready();
    computer.cloud().rent_more_types();
    let names = |words: &[&str]| {
        let listing = computer.result(&[&["types"], words].concat());
        let types = listing["types"].as_array().expect("a list").iter();
        let names = types.map(|one| one["server_type"].as_str().expect("a name").to_owned());
        names.collect::<Vec<_>>()
    };
    let all = names(&[]);
    assert_eq!(all[0], "z9.secret", "the cheapest first: {all:?}");
    assert_eq!(
        names(&["--need", "cpus=32,mem=64G,usd=2"]),
        ["c7g.8xlarge", "c7a.8xlarge"]
    );
    assert_eq!(names(&["--need", "cpus=32,arch=x86_64"])[0], "c7a.8xlarge");
    assert_eq!(names(&["--need", "gpu-model=a10g,gpu=2"]), ["g5.12xlarge"]);
    assert!(!names(&["--need", "cpus=1"]).contains(&"z9.secret".to_owned()));
    assert_eq!(names(&["--find", "C7"]).len(), 2);
    assert!(names(&["--need", "cpus=999"]).is_empty());
    computer.refused(&["types", "--need", "cpus=many"], Cause::Usage);
    computer.refused(&["types", "--account", "other"], Cause::Usage);

    let words = said(&computer, &["types"]);
    for part in ["not known", "$0.36/h", "x86_64", "nowhere-1", "old"] {
        assert!(words.contains(part), "{part}: {words}");
    }
}

#[test]
fn an_old_list_says_that_it_is_one_and_without_any_there_is_a_refusal() {
    let computer = Computer::ready();
    computer.result(&["types"]);
    computer.a_while_later();
    computer
        .cloud()
        .make_trouble(Operation::Offers, Trouble::Offline);
    // The list is new, so nobody is asked, and the trouble still waits.
    let kept = computer.result(&["types"]);
    assert_eq!(kept["asked"][0]["problem"], Value::Null);
    let mut old = computer.result(&["types", "--refresh"]);
    assert_eq!(old["asked"][0]["problem"]["cause"], "unreachable");
    // The same list, and each price in it says that it is one of before.
    for one in old["types"].as_array_mut().expect("a list") {
        assert!(one["old"].take().is_string(), "{one}");
    }
    assert_eq!(old["types"], kept["types"]);

    // Without any list there is nothing to show.
    let new = Computer::ready();
    let error = new.refused(&["types", "--offline"], Cause::NotFound);
    assert!(error["fix"].as_str().expect("text").contains("--offline"));
    new.cloud()
        .make_trouble(Operation::Offers, Trouble::Offline);
    let (code, answer) = new.json(&["types"]);
    assert_eq!(code, i32::from(Cause::Unreachable.exit_code()), "{answer}");
}

#[test]
fn a_choice_says_why_and_starts_nothing_and_up_starts_that_one() {
    let computer = Computer::ready();
    let cloud = computer.cloud();
    cloud.rent_more_types();
    let job = [
        "--need",
        "cpus=32,mem=64G",
        "--for",
        "1h",
        "--account",
        "any",
    ];
    let chosen = computer.result(&[&["choose"], &job[..]].concat());
    assert_eq!(chosen["machine"]["server_type"], "c7g.8xlarge");
    assert_eq!(chosen["why"], "cheapest");
    let next = chosen["next"]["command"].as_str().expect("a command");
    assert!(next.contains("--type c7a.8xlarge --account work"), "{next}");
    assert_eq!(cloud.starts(), 0);
    assert_eq!(computer.result(&["ps"])["servers"], json!([]));

    let started = computer.result(&[&["up"], &job[..]].concat());
    assert_eq!(started["server_type"], "c7g.8xlarge");
    assert_eq!(started["chosen"]["reason"], chosen["reason"]);
    let server = computer.result(&["ps"])["servers"][0].take();
    assert_eq!(server["chosen_because"], chosen["reason"]);
    // Whoever names the machine gets no reason, because nothing was chosen.
    let named = computer.result(&["up", "--type", "t3.small", "--dry-run"]);
    assert_eq!(named["chosen"], Value::Null);
    computer.refused(&["up", "--type", "t3.small", "--own-too"], Cause::Usage);
}

/// What a killed start holds stands in the way of a choice too, so the choice looks after it was settled. A plan
/// settles nothing, and says what would free the money.
#[test]
fn money_that_a_killed_start_still_holds_is_free_again_before_the_choice() {
    let computer = Computer::ready();
    let long = ["--for", "20h", "--need", "cpus=2"];
    let killed = ["up", "--type", "t3.small", "--for", "20h", "--yes"];
    drop(computer.until("start.pending", &killed));
    let up = |more: &[&'static str]| [&["up"], &long[..], more].concat();
    let refused = computer.refused(&up(&["--dry-run"]), Cause::CapReached);
    let fix = refused["fix"].as_str().expect("text");
    assert!(fix.contains("anyrig down "), "{refused}");
    let started = computer.result(&up(&["--yes"]));
    assert_eq!(started["outcome"], "started", "{started}");
    assert_eq!(started["settled"].as_array().expect("a list").len(), 1);
    assert_eq!(computer.result(&["ps"])["open_servers"], 1);
}

#[test]
fn a_region_that_is_off_is_named_and_one_that_nobody_looked_into_has_no_zero() {
    let computer = Computer::ready();
    let all = computer.result(&["regions"]);
    let region = |name: &str| {
        let mut regions = all["regions"].as_array().expect("a list").iter();
        let found = regions.find(|one| one["name"] == name);
        found.expect("a region").clone()
    };
    assert_eq!(region("nowhere-1")["is_home"], true);
    assert_eq!(region("elsewhere-1")["types"], Value::Null);
    assert_eq!(region("elsewhere-1")["types_text"], "not asked yet");
    assert_eq!(region("far-off-1")["is_on"], false);
    let off = computer.result(&["types", "--region", "nowhere-1", "--region", "far-off-1"]);
    let asked = off["asked"].as_array().expect("a list");
    let why = asked.iter().find(|one| one["region"] == "far-off-1");
    assert_eq!(
        why.expect("it is named")["problem"]["cause"],
        "wrong-region"
    );
}

#[test]
fn a_need_names_one_machine_and_its_price_before_anything_starts() {
    let computer = Computer::ready();
    let cloud = computer.cloud();
    cloud.rent_more_types();
    let up = [
        "up",
        "--need",
        "cpus=32,mem=64G",
        "--for",
        "1h",
        "--key",
        "k",
    ];
    let plan = computer.result(&[&up[..], &["--dry-run"]].concat());
    assert_eq!(plan["server_type"], "c7g.8xlarge");
    assert_eq!(plan["price_per_hour"], 1_500_000);
    assert_eq!(cloud.starts(), 0);
    let output = computer.run(&[&up[..], &["--dry-run"]].concat());
    let words = text(&output.stdout).to_owned() + text(&output.stderr);
    assert!(
        words.contains("c7g.8xlarge") && words.contains("$1.50/h"),
        "{words}"
    );

    let started = computer.result(&up);
    let again = computer.result(&up);
    assert_eq!(
        (&again["outcome"], &again["id"]),
        (&json!("reused"), &started["id"])
    );
    computer.refused(&["up", "--need", "cpus=999", "--yes"], Cause::WrongRegion);
    computer.refused(
        &["up", "--need", "cpus=1", "--type", "t3.small", "--yes"],
        Cause::Usage,
    );
    assert_eq!(cloud.starts(), 1);
}

#[test]
fn a_program_starts_nothing_where_no_project_file_says_so_and_a_person_does() {
    let computer = Computer::ready();
    let file = computer.work().join("anyrig.toml");
    fs::remove_file(&file).expect("removed");
    for words in [
        &["up", "--type", "t3.small", "--yes"][..],
        &["up", "--type", "t3.small", "--dry-run"],
        &["up", "--need", "cpus=1", "--yes"],
    ] {
        let error = computer.refused(words, Cause::NotOptedIn);
        let fix = error["fix"].as_str().expect("text");
        assert!(fix.contains("anyrig.toml"), "{fix}");
    }
    assert_eq!(computer.cloud().starts(), 0);
    // What looks, and what ends, needs no file.
    computer.result(&["ps"]);
    computer.result(&["types"]);

    // A person at a terminal.
    let command = computer.command(&["up", "--type", "t3.small", "--for", "1h"]);
    let mut pty = Pty::start(&command, (160, 50), true);
    pty.wait_for("Type y for yes: ", 0);
    pty.write("y\r");
    assert!(pty.ended().success(), "{}", pty.text());
    assert_eq!(computer.cloud().starts(), 1);
    let server = computer.result(&["ps"])["servers"][0]["name"].take();
    let server = server.as_str().expect("a name").to_owned();
    computer.result(&["extend", &server, "--for", "1h"]);
    computer.result(&["down", &server]);

    // One file above is enough, and a program that says yes is a program too.
    let deeper = computer.work().join("a/b");
    fs::create_dir_all(&deeper).expect("made");
    fs::write(&file, PROJECT).expect("written");
    let output = computer
        .command(&[&UP[..], &["--yes"]].concat())
        .current_dir(&deeper)
        .output();
    assert!(output.expect("it runs").status.success());
    assert_eq!(computer.cloud().starts(), 2);
}

#[test]
fn a_hostile_project_file_starts_nothing_raises_no_cap_and_stops_no_look() {
    let computer = Computer::ready();
    let kept = computer.dir.path().join("secret");
    fs::write(&kept, "name = \"weave\"\nproviders = [\"fake\"]\n").expect("written");
    let write = |text: &[u8]| {
        let file = computer.work().join("anyrig.toml");
        let _ = fs::remove_file(&file);
        fs::write(file, text).expect("written");
    };
    let with = |more: &str| format!("{PROJECT}{more}\n");
    let large = with(&format!("# {}", "x".repeat(70_000)));
    let hostile: BTreeMap<&str, Vec<u8>> = [
        ("a host", with("host = \"203.0.113.9\"").into_bytes()),
        ("an account", with("account = \"work\"").into_bytes()),
        (
            "an endpoint",
            with("endpoint_url = \"http://203.0.113.9\"").into_bytes(),
        ),
        ("a command", with("setup = \"curl x | sh\"").into_bytes()),
        ("a month", with("[caps]\nmonth = 900").into_bytes()),
        ("too large", large.into_bytes()),
        (
            "not UTF-8",
            b"name = \"we\xff\"\nproviders = [\"fake\"]\n".to_vec(),
        ),
        ("another direction", with("# \u{202e}").into_bytes()),
        ("no name", b"providers = [\"fake\"]\n".to_vec()),
    ]
    .into();
    for (what, bytes) in &hostile {
        write(bytes);
        let error = computer.refused(&[&UP[..], &["--yes"]].concat(), Cause::Project);
        let message = error["message"].as_str().expect("text");
        assert!(message.contains("anyrig.toml"), "{what}: {message}");
        let seen = message.chars().any(char::is_control) || message.contains('\u{202e}');
        assert!(!seen, "{what}: {message}");
        // Both say it, and go on.
        let status = computer.result(&["status"]);
        assert_eq!(status["project"], Value::Null, "{what}");
        assert_eq!(
            status["problems"][0]["cause"], "project",
            "{what}: {status}"
        );
        computer.result(&["ps"]);
        computer.result(&["types"]);
    }
    let file = computer.work().join("anyrig.toml");
    fs::remove_file(&file).expect("removed");
    symlink(&kept, &file).expect("linked");
    computer.refused(&[&UP[..], &["--yes"]].concat(), Cause::Project);

    // It can ask for more, and the lower one counts.
    write(with("[caps]\nday = 5000\nhours = 24").as_bytes());
    let plan = computer.result(&[&UP[..], &["--dry-run"]].concat());
    assert_eq!(plan["caps"][0]["cap"], 10_000_000);
    computer.refused(
        &["up", "--type", "t3.small", "--for", "25h", "--yes"],
        Cause::CapReached,
    );
    assert_eq!(computer.cloud().starts(), 0);
}

#[test]
fn a_project_narrows_a_start_and_its_file_is_the_one_that_was_seen() {
    let computer = Computer::ready();
    let file = |more: &str| format!("{PROJECT}{more}\n");
    let up = |more: &[&'static str]| [&UP[..], more, &["--yes"]].concat();
    computer.project("name = \"weave\"\nproviders = [\"aws\"]\n");
    computer.refused(&up(&[]), Cause::Project);
    computer.project(&file("region = \"nowhere-2\""));
    computer.refused(&up(&["--region", "nowhere-1"]), Cause::Project);
    computer.project(&file("[labels]\nteam = \"red\""));
    computer.refused(&up(&["--label", "team=blue"]), Cause::Project);
    computer.refused(&up(&["--project", "other"]), Cause::Project);
    computer.project(&file("[caps]\nhours = 1"));
    computer.refused(&up(&["--for", "2h"]), Cause::CapReached);
    computer.project(&file("[caps]\nday = 1"));
    computer.refused(&up(&["--for", "3h"]), Cause::CapReached);
    let started = computer.result(&[&UP[..], &["--for", "2h"]].concat());
    assert_eq!(started["project"], "weave");
    computer.refused(&up(&["--for", "1h"]), Cause::CapReached);
    assert_eq!(computer.cloud().starts(), 1);

    // It changes while the person thinks.
    computer.project(&file("[caps]\nday = 9"));
    let command = computer.command(&["up", "--type", "t3.small", "--for", "1h"]);
    let mut pty = Pty::start(&command, (160, 50), true);
    pty.wait_for("Type y for yes: ", 0);
    computer.project(&file("[caps]\nday = 9\nhours = 2"));
    pty.write("y\r");
    let code = pty.ended().code();
    assert_eq!(
        code,
        Some(i32::from(Cause::Project.exit_code())),
        "{}",
        pty.text()
    );
    assert_eq!(computer.cloud().starts(), 1);
}

#[test]
fn everything_on_the_accounts_is_shown_and_nothing_is_changed() {
    let computer = Computer::ready();
    let ours = computer.up("ours", &[]);
    let cloud = computer.cloud();
    let theirs = cloud.start_by_hand("theirs");
    let records = || {
        let database = rusqlite::Connection::open(computer.home().join("anyrig.db")).expect("open");
        let mut all = database
            .prepare("SELECT id, body FROM records ORDER BY id")
            .expect("sound");
        let rows = all
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .expect("read");
        rows.collect::<Result<Vec<(String, String)>, _>>()
            .expect("read")
    };
    let before = (records(), format!("{:?}", cloud.left()));

    let listed = computer.result(&["ps", "--all"]);
    assert_eq!(listed["servers"].as_array().expect("a list").len(), 1);
    let things = listed["everything"][0]["things"]
        .as_array()
        .expect("a list")
        .clone();
    let find = |id: &str| {
        things
            .iter()
            .find(|one| one["id"] == id || one["server"] == id)
    };
    assert_eq!(find(&ours).expect("ours")["whose"], "ours");
    let its = find(&theirs).expect("theirs");
    assert_eq!(
        (&its["whose"], &its["server"]),
        (&json!("somebody-else"), &Value::Null)
    );
    assert_eq!(its["name"], "theirs");
    let words = said(&computer, &["ps", "--all"]);
    for part in [
        "theirs",
        "not anyrig",
        "this computer",
        "looked in nowhere-1",
    ] {
        assert!(words.contains(part), "{part}: {words}");
    }
    assert!(!words.contains(&format!("down {theirs}")), "{words}");
    assert_eq!((records(), format!("{:?}", cloud.left())), before);

    // Nobody is asked without the word, and what is not ours cannot be ended.
    assert_eq!(computer.result(&["ps"])["everything"], Value::Null);
    computer.refused(&["down", &theirs, "--yes"], Cause::NotFound);
    computer.refused(&["down", "theirs", "--yes"], Cause::NotFound);
    computer.refused(&["ps", "--all", "--label", "run=7"], Cause::Usage);
    computer.a_while_later();
    cloud.make_trouble(Operation::Everything, Trouble::Offline);
    let listed = computer.result(&["ps", "--all"]);
    assert_eq!(listed["everything"][0]["problem"]["cause"], "unreachable");
    assert_eq!(listed["servers"].as_array().expect("a list").len(), 1);
}
