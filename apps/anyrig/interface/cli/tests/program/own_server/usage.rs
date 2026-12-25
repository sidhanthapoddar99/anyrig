//! `anyrig usage`: how busy a rented server and an own one are, that a look asks no provider and changes nothing, and
//! that nobody goes to an own server without being asked. Both are this computer, so no test knows its numbers.

use std::{fs, os::unix::fs::PermissionsExt, time::Duration};

use anyrig_fake::Operation;
use anyrig_types::cause::Cause;
use jiff::SignedDuration;
use rusqlite::params;
use serde_json::{Value, json};

use super::Person;
use crate::computer::{Computer, text, wait};

const ALL: [Operation; 16] = [
    Operation::Account,
    Operation::Offers,
    Operation::MayStart,
    Operation::Everything,
    Operation::Start,
    Operation::Find,
    Operation::Look,
    Operation::Address,
    Operation::ProveEnd,
    Operation::MoveEnd,
    Operation::LastsUntil,
    Operation::NoteEnd,
    Operation::MarkProved,
    Operation::End,
    Operation::IsGone,
    Operation::Link,
];

impl Computer {
    fn calls(&self) -> Vec<usize> {
        let cloud = self.cloud();
        ALL.iter().map(|on| cloud.calls(*on)).collect()
    }

    /// How many connections its rented servers took. None is left open that somebody could use without being counted.
    fn doors_taken(&self) -> usize {
        self.doors.as_ref().map_or(0, |doors| {
            doors.cut();
            doors.taken()
        })
    }

    /// The person takes back the leave to watch.
    fn is_not_to_watch(&self) {
        let file = self.home().join("config.toml");
        let its = fs::read_to_string(&file).expect("read");
        fs::write(&file, format!("{its}\n[usage]\nwatch = false\n")).expect("written");
        assert_eq!(self.result(&["usage"])["watch"], false);
    }

    /// What is kept of the use of its servers.
    fn use_of(&self, server: &str) -> Value {
        self.result(&["usage", server])["servers"][0].take()
    }

    fn rows(&self, table: &str) -> i64 {
        let mut rows = 0;
        self.database(|its| {
            let count = format!("SELECT count(*) FROM {table}");
            rows = its.query_row(&count, [], |row| row.get(0)).expect("read");
        });
        rows
    }

    /// Somebody looked at the server every five minutes in the last two hours, and it did nothing.
    fn did_nothing(&self, server: &str) {
        let now = anyrig_base::clock::Clock::now(&self.cloud()).as_millisecond();
        self.database(|its| {
            for five in 0..=24_i64 {
                let up = 1_000_000 + five * 30_000;
                let add = "INSERT INTO looks (server, at, up, cpu_busy, cpu_all, cores, memory_used, memory_total, \
                           received, sent, gpus, gpu_busy, gpu_memory_used, gpu_memory_total) \
                           VALUES (?1, ?2, ?3, 0, ?3, 1, 5, 100, 0, 0, 0, 0, 0, 0)";
                let at = now - (24 - five) * 300_000;
                its.execute(add, params![server, at, up]).expect("written");
            }
        });
    }
}

fn nobody_knows(person: &Person, names: &[&str]) {
    for name in names {
        let its = person.use_of(name);
        assert_eq!(its["stands"]["is"], "not-known", "{its}");
        assert_eq!(its["cpu_percent"], Value::Null, "{its}");
        assert_eq!(its["words"]["cpu"], "not known", "{its}");
    }
    let shown = person.run(&["usage"]);
    let shown = text(&shown.stdout);
    assert!(
        shown.contains("not known") && !shown.contains("0%"),
        "{shown}"
    );
}

#[test]
fn a_look_reads_the_machine_asks_no_provider_and_changes_nothing() {
    let person = Person::with_a_server();
    let rented = person.up("demo", &["--for", "2h"]);
    let ends = || {
        let one = person.result(&["ps"])["servers"][0].take();
        ["state", "proved_end", "reserved_end", "still_reserved"].map(|name| one[name].clone())
    };
    let before = (ends(), person.server("homelab"));
    // Without a look nobody goes there, and nothing is a zero.
    person.cloud().count();
    person.servers.cut();
    let (calls, taken) = (person.calls(), person.servers.taken());
    let doors = person.doors_taken();
    nobody_knows(&person, &["demo", "homelab"]);
    assert_eq!(
        (person.doors_taken(), person.servers.taken()),
        (doors, taken)
    );

    let looked = person.result(&["usage", "--look"]);
    let servers = looked["servers"].as_array().expect("a list");
    assert_eq!(servers.len(), 2, "{looked}");
    for its in servers {
        assert!(its["looked_at"].is_string(), "{its}");
        assert_ne!(its["memory_total_bytes"], 0, "{its}");
        assert_ne!(
            its["stands"]["is"], "idle",
            "nobody can tell that yet: {its}"
        );
    }
    assert!(person.doors_taken() > doors && person.servers.taken() > taken);
    assert_eq!(
        person.calls(),
        calls,
        "the machines were asked, and no provider"
    );
    assert_eq!((ends(), person.server("homelab")), before);

    // By its ID alone, and only that one.
    person.servers.cut();
    let taken = person.servers.taken();
    person.result(&["usage", &rented, "--look"]);
    assert_eq!(person.servers.taken(), taken);
}

/// The price that a person gave their own server is theirs. It is in no sum of what idle servers cost.
#[test]
fn an_idle_server_of_the_persons_own_costs_nobody_anything() {
    let person = Person::new();
    person.adds("homelab", 0, &["--cost", "1000"]);
    let own = person.server("homelab")["id"]
        .as_str()
        .expect("an ID")
        .to_owned();
    let rented = person.up("demo", &["--for", "8h"]);
    let limits = person.result(&["cost"])["limits"].take();
    person.did_nothing(&own);
    person.did_nothing(&rented);
    let all = person.result(&["usage", "--idle"]);
    let names: Vec<_> = all["servers"].as_array().expect("a list").iter().collect();
    assert_eq!(
        (&names[0]["name"], &names[1]["name"], names.len()),
        (&json!("demo"), &json!("homelab"), 2),
        "{all}"
    );
    assert_eq!(all["idle_per_hour"], 360_000, "{all}");
    assert_eq!(all["idle_price"], "$0.36/h");
    let its = names[1];
    assert_eq!(
        (&its["idle_cost"], &its["stands"]["fix"]),
        (&Value::Null, &Value::Null)
    );
    let fix = names[0]["stands"]["fix"].as_str().expect("a way");
    assert_eq!(fix, "anyrig down demo");

    let shown = person.run(&["usage"]);
    let shown = text(&shown.stdout);
    assert!(
        shown.contains("$0.36/h") && !shown.contains("$1,000.36"),
        "{shown}"
    );
    let status = person.result(&["ps"]);
    let told = status["notices"].to_string();
    assert!(
        told.contains(&rented) && !told.contains("homelab"),
        "{status}"
    );
    // It is words. Nothing was ended, and no cap knows of it.
    assert_eq!(status["open_servers"], 1);
    assert_eq!(person.result(&["cost"])["limits"], limits);
}

/// Which server was the most idle, asked in the way of a person. Nobody looked at one of them, and the own one counts
/// in nothing, although it did nothing too.
#[test]
fn a_report_says_which_server_was_the_most_idle() {
    let person = Person::new();
    person.adds("homelab", 0, &["--cost", "1000"]);
    let own = person.server("homelab")["id"].take();
    let quiet = person.up("quiet", &["--for", "8h"]);
    person.up("dark", &["--for", "8h"]);
    let nobody = person.result(&["report", "--by", "server"]);
    assert_eq!(nobody["total"]["idle"], Value::Null, "{nobody}");
    let shown = person.run(&["report"]);
    let shown = text(&shown.stdout);
    assert!(shown.contains("stood idle is not known"), "{shown}");

    person.cloud().pass_time(SignedDuration::from_hours(3));
    person.did_nothing(&quiet);
    person.did_nothing(own.as_str().expect("an ID"));
    let words = ["report", "--by", "server", "--since", "6h", "--sort"];
    let asked = |sort| person.result(&[&words[..], &[sort]].concat());
    for sort in ["idle", "idle-cost"] {
        let report = asked(sort);
        let rows = report["rows"].as_array().expect("rows");
        let names: Vec<_> = rows.iter().map(|row| &row["name"]).collect();
        assert_eq!(names, ["quiet", "dark"], "{report}");
        let its = &rows[0]["idle"];
        assert_eq!(its["seconds"], 7200, "{its}");
        assert_eq!(
            (&its["cost"], &its["at_least"]),
            (&json!(720_000), &json!(true))
        );
        assert_eq!(rows[1]["idle"], Value::Null, "nobody looked: {report}");
        assert_eq!(report["total"]["idle"], *its, "{report}");
    }
    let shown = person.run(&[&words[..], &["idle"]].concat());
    let shown = text(&shown.stdout);
    assert!(
        shown.contains("at least 2h 00m") && shown.contains("at least $0.72"),
        "{shown}"
    );
    assert!(
        shown.contains("not known") && shown.contains("neither as idle nor as busy"),
        "{shown}"
    );
    person.refused(&[&words[..], &["lazy"]].concat(), Cause::Usage);
}

/// The service looks at the use with the look that it takes anyhow, and only at what is rented.
#[test]
fn the_service_sees_what_is_rented_and_nobody_when_a_person_says_so() {
    let mut computer = Computer::watched();
    computer.lingers = 1;
    let person = Person::on(computer);
    person.adds("homelab", 0, &[]);
    person.servers.cut();
    let own = person.servers.taken();
    person.up("demo", &["--for", "8h"]);
    let looked = || person.use_of("demo")["looked_at"].clone();
    // Its first look can come before the server has proved its end.
    person.cloud().pass_time(SignedDuration::from_mins(6));
    let first = wait("a look", || looked().is_string().then(looked));
    person.cloud().pass_time(SignedDuration::from_mins(6));
    wait("the next one", || (looked() != first).then_some(()));
    assert_eq!(person.servers.taken(), own);
    assert_eq!(person.use_of("homelab")["looked_at"], Value::Null);

    person.is_not_to_watch();
    let last = looked();
    let its_last = || person.result(&["service"])["work"][0]["last"].take();
    for _ in 0..2 {
        let before = its_last();
        assert!(before.is_string(), "{before}");
        person.cloud().pass_time(SignedDuration::from_mins(6));
        wait("a look of the service", || {
            (its_last() != before).then_some(())
        });
    }
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(looked(), last, "the person switched it off");
    person.result(&["down", "demo"]);
}

/// Nothing grows without end, also where nobody watches: the next command tidies up.
#[test]
fn old_looks_go_also_when_nobody_watches() {
    let person = Person::with_a_server();
    let rented = person.up("demo", &["--for", "2h"]);
    person.did_nothing(&rented);
    person.is_not_to_watch();
    person
        .cloud()
        .pass_time(SignedDuration::from_hours(24 * 31));
    assert_eq!(person.rows("looks"), 25);
    assert!(
        person
            .run(&["exec", "homelab", "--", "true"])
            .status
            .success()
    );
    assert_eq!(person.rows("looks"), 0);
    assert!(person.rows("use_hours") >= 2);
    let idle = person.use_of(&rented)["idle_in_all"].take();
    assert_eq!(idle["seconds"], 7200, "{idle}");
}

/// The samples of a run and what it used say the same, and nobody looked beside them. The time in the cloud stands still
/// here, so none of it is compared.
#[test]
fn a_run_shows_the_same_numbers_wherever_it_is_shown() {
    let person = Person::with_a_server();
    let ran = person.result_of(&["exec", "homelab", "--sample", "--", "sleep", "3.3"]);
    let id = ran["id"].as_str().expect("an ID");
    let samples = person.result(&["samples", id]);
    let used = person.result(&["usage", id])["used"].take();
    let seen = samples["samples"].as_array().expect("a list");
    assert!(seen.len() >= 2, "{samples}");
    assert_eq!(used["every_second"], true);
    let most = seen
        .iter()
        .filter_map(|one| one["memory_bytes"].as_u64())
        .max();
    if used["memory_peak_mib"].is_u64() {
        let mib = most.expect("known").div_ceil(1 << 20);
        assert_eq!(used["memory_peak_mib"], mib, "{used}");
    }
    assert_eq!(person.rows("looks"), 0);
    let status = person.result(&["usage", "homelab"])["servers"][0].take();
    let last = seen.last().expect("one");
    assert_eq!(
        status["cpu_percent"], last["cpu_percent"],
        "{status} {last}"
    );
}

/// What a server says is hostile until it is checked.
#[test]
fn an_answer_that_no_server_can_give_is_no_number() {
    let person = Person::with_a_server();
    person.result(&["usage", "homelab", "--look"]);
    let before = person.use_of("homelab");
    let rows = person.rows("looks");
    let df = person.servers.programs().join("df");
    fs::write(
        &df,
        "#!/bin/sh\necho head\necho 'd 99999999999999999999 5 1'\nprintf 'd 5 \\033[31m9 1\\n'\n",
    )
    .expect("written");
    fs::set_permissions(&df, fs::Permissions::from_mode(0o755)).expect("set");
    person.servers.cut();
    let its = person.result(&["usage", "homelab", "--look"])["servers"][0].take();
    assert!(its["silent_since"].is_string(), "{its}");
    let why = its["silent_why"].as_str().expect("a reason");
    assert!(
        why.len() < 400 && !why.contains(char::is_control),
        "{why:?}"
    );
    assert_eq!(person.rows("looks"), rows, "nothing of it is kept");
    assert_eq!(its["disk_total_bytes"], before["disk_total_bytes"]);
    person.refused(&["usage", "nobody"], Cause::NotFound);
}
