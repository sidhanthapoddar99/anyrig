//! A program that is killed at any step of a job, also in the middle of going on. Whoever looks next finds all of it:
//! never two servers for one job, never a server that nobody finds, and the command begins no second time by itself.

use std::{collections::BTreeSet, fs};

use jiff::SignedDuration;
use serde_json::{Value, json};

use super::{Alone, GOES_ON};

const MINUTE: SignedDuration = SignedDuration::from_mins(1);

/// Every step of a start, up to a server that is in order.
const OF_A_START: [&str; 9] = [
    "start.recorded",
    "start.proof-written",
    "start.keys-made",
    "start.asked",
    "start.id-written",
    "start.pending",
    "start.answered",
    "start.proved",
    "start.marked",
];

impl Alone {
    fn is_killed(&self, step: &str, words: &[&str]) {
        drop(self.computer.until(step, words));
        self.has_one_at_most(step);
    }

    #[track_caller]
    fn has_one_at_most(&self, step: &str) {
        let servers = self.servers();
        assert!(servers.len() <= 1, "{step}: {servers:?}");
    }

    /// Whoever comes next starts something of their own, which first settles what a killed program left.
    pub(super) fn somebody_starts_another(&self) {
        let other = self.computer.up("other", &[]);
        self.computer.result(&["down", &other]);
        self.computer.a_while_later();
    }

    /// Looks again and again, as the service does, until the job is in this state.
    #[track_caller]
    fn comes_to(&self, id: &str, state: &str, step: &str) -> Value {
        let mut shown = Value::Null;
        // A provider may still make what a program asked for that died in that moment. Only the end of that server's
        // time says that it never came, so it can take hours.
        for pause in [[MINUTE; 12], [MINUTE * 30; 12]].concat() {
            self.computer.a_while_later();
            shown = self.show(id);
            self.has_one_at_most(step);
            if shown["job"]["state"] == state {
                return shown;
            }
            self.computer.cloud().pass_time(pause);
        }
        panic!("{step}: {shown}");
    }

    fn jobs(&self) -> Vec<Value> {
        let all = self.computer.result(&["jobs", "--all"]);
        all["jobs"].as_array().expect("a list").clone()
    }
}

/// Before the job is written down, its server is of no use to anybody and ends.
#[test]
fn a_start_that_is_killed_before_there_is_a_job_leaves_no_server() {
    for step in OF_A_START {
        let alone = Alone::new();
        let script = alone.script();
        alone.is_killed(step, &Alone::words(&["--end"], &script));
        alone.somebody_starts_another();
        assert_eq!(alone.servers(), [] as [String; 0], "{step}");
        // One that the provider may still make counts until its own end.
        alone.computer.cloud().pass_time(MINUTE * 60 * 5);
        alone.somebody_starts_another();
        alone.is_over();
        assert_eq!(alone.jobs(), [] as [Value; 0], "{step}");
        assert_eq!(alone.began().len(), 0, "{step}");
    }
}

/// From then on the job looks after its server, and it runs once.
#[test]
fn a_start_that_is_killed_once_there_is_a_job_is_finished_by_the_next_look() {
    for step in ["job.recorded", "job.server-taken", "job.asked", "job.begun"] {
        let alone = Alone::new();
        let script = alone.script();
        alone.is_killed(step, &Alone::words(&["--end"], &script));
        let id = alone.only();
        alone.comes_to(&id, "running", step);
        alone.begins();
        // The start is long over, so nothing ends the server because of it.
        alone.somebody_starts_another();
        assert_eq!(alone.servers().len(), 1, "{step}");
        alone.lets_it_end();
        assert_eq!(alone.waits(&id).0, 3, "{step}");
        assert_eq!(alone.began().len(), 1, "{step}");
        alone.is_over();
    }
}

/// The same when somebody else starts a server first, who knows nothing of the job. The server may be gone then, and
/// so the job never ran. It says so, and does not run twice.
#[test]
fn a_start_beside_a_job_that_nobody_finished_leaves_one_truth() {
    for step in ["job.recorded", "job.server-taken", "job.asked", "job.begun"] {
        let alone = Alone::new();
        let script = alone.script();
        alone.is_killed(step, &Alone::words(&["--end"], &script));
        alone.somebody_starts_another();
        alone.lets_it_end();
        let id = alone.only();
        let (code, answer) = alone.waits(&id);
        let ran = alone.began().len();
        assert!(
            (code, ran) == (3, 1) || (code, ran) == (58, 0),
            "{step}: {code}, {ran}: {answer}"
        );
        alone.is_over();
    }
}

#[test]
fn an_end_of_a_job_that_is_killed_anywhere_is_finished_with_all_of_its_files() {
    for step in [
        "job.seen",
        "job.fetched",
        "pull.recorded",
        "pull.unpacked",
        "pull.placed",
        "job.file-here",
        "job.file-named",
        "end.recorded",
        "end.asked",
        "end.gone",
        "end.closed",
        "job.server-ended",
    ] {
        let alone = Alone::new();
        let id = alone.start(&["--end", "--pull", "work"]);
        alone.lets_it_end();
        alone.is_killed(step, &["jobs", "wait", &id]);
        let (code, answer) = alone.waits(&id);
        assert_eq!(code, 3, "{step}: {answer}");
        let work = alone.computer.work().join("work");
        assert_eq!(fs::read_to_string(work).expect("it came"), "1\n", "{step}");
        assert_eq!(alone.output(&id), "began at 0\n", "{step}");
        assert_eq!(alone.began().len(), 1, "{step}");
        let here = fs::read_dir(alone.computer.work()).expect("read");
        let here: BTreeSet<_> = here.flatten().map(|one| one.file_name()).collect();
        assert_eq!(
            here.len(),
            2,
            "{step}: only that and the project file: {here:?}"
        );
        alone.is_over();
    }
}

/// Its saves are of no use any more once it ended well, and what is left in a bucket bills on.
#[test]
fn saves_whose_deleting_is_killed_are_deleted_by_the_next_look() {
    for step in ["job.server-ended", "keep.saves-seen", "job.saves-deleted"] {
        let alone = Alone::new();
        let bucket = alone.bucket("saves");
        let id = alone.start(&["--save", "work", "--save-to", "saves", "--end"]);
        alone.saves(&id, 1);
        assert_ne!(alone.files(&bucket), [] as [String; 0]);
        alone.ends_with(0);
        alone.is_killed(step, &["jobs", "wait", &id]);
        alone.comes_to(&id, "ended", step);
        assert_eq!(alone.waits(&id).0, 0, "{step}");
        assert_eq!(alone.files(&bucket), [] as [String; 0], "{step}");
        alone.is_over();
    }
}

/// The heart of it: the server was taken back, and the program that starts the next one dies anywhere.
#[test]
fn going_on_that_is_killed_anywhere_never_has_two_servers_and_loses_none() {
    let steps = ["job.server-lost", "job.next-recorded"]
        .into_iter()
        .chain(OF_A_START)
        .chain(["job.next-started", "job.asked", "job.begun"]);
    for step in steps {
        let alone = Alone::new();
        let more = ["--save", "work", "--end"];
        let id = alone.start(&[&GOES_ON[..], &more].concat());
        alone.computer.cloud().pass_time(MINUTE * 10);
        alone.computer.a_while_later();
        alone.show(&id);
        alone.takes_back();
        alone.is_killed(step, &["jobs", "show", &id]);
        alone.goes_on_once(&id, step);
    }
}

/// Not only once: each program that takes it up dies one step later than the one before.
#[test]
fn going_on_that_is_killed_again_and_again_still_comes_to_its_end() {
    let alone = Alone::new();
    let id = alone.start(&[&GOES_ON[..], &["--save", "work", "--end"]].concat());
    alone.computer.cloud().pass_time(MINUTE * 10);
    alone.computer.a_while_later();
    alone.show(&id);
    alone.takes_back();
    for step in [
        "job.server-lost",
        "job.next-recorded",
        "start.pending",
        "start.proved",
        "job.next-started",
        "job.asked",
    ] {
        alone.computer.a_while_later();
        alone.is_killed(step, &["jobs", "show", &id]);
        alone.computer.cloud().pass_time(MINUTE);
    }
    alone.goes_on_once(&id, "all of them");
}

impl Alone {
    /// The job runs again from its save, on one more server, and ends there.
    #[track_caller]
    pub(super) fn goes_on_once(&self, id: &str, step: &str) {
        self.comes_to(id, "running", step);
        self.begins_again(2);
        assert_eq!(self.servers().len(), 1, "{step}");
        self.lets_it_end();
        let (code, answer) = self.waits(id);
        assert_eq!(code, 3, "{step}: {answer}");
        let began = self.began();
        assert_eq!(began.len(), 2, "{step}: {began:?}");
        assert!(began[1].ends_with(" 1"), "{step}: from its save: {began:?}");
        // No server saw it twice.
        let homes: BTreeSet<_> = began.iter().collect();
        assert_eq!(homes.len(), 2, "{step}: {began:?}");
        self.is_over();
    }
}

/// A server was asked for, the program died, and nobody wants the job any more.
#[test]
fn a_stop_between_two_servers_ends_the_one_that_was_already_asked_for() {
    for step in OF_A_START {
        let alone = Alone::new();
        let id = alone.start(&GOES_ON);
        alone.show(&id);
        alone.takes_back();
        alone.is_killed(step, &["jobs", "show", &id]);
        alone.computer.a_while_later();
        // It holds also when nobody can say yet whether that server came.
        alone.computer.json(&["jobs", "stop", &id]);
        alone.comes_to(&id, "stopped", step);
        alone.is_over();
        assert_eq!(alone.began().len(), 1, "{step}");
    }
}

/// Once somebody has asked for the stop it holds, whoever brings it to its end.
#[test]
fn a_stop_that_is_killed_is_finished_by_the_next_look() {
    for step in ["job.stop-asked", "job.stopped"] {
        let alone = Alone::new();
        let id = alone.start(&[&GOES_ON[..], &["--end"]].concat());
        alone.is_killed(step, &["jobs", "stop", &id]);
        alone.comes_to(&id, "stopped", step);
        alone.is_over();
        assert_eq!(alone.computer.cloud().starts(), 1, "{step}");
        // The command is gone and does not only seem so.
        let shown = alone.show(&id);
        assert_eq!(shown["line"]["state"], "stopped", "{shown}");
    }
}

/// While one program starts the next server, another one that looks only says what is known.
#[test]
fn two_programs_at_once_start_one_server() {
    for step in ["job.next-recorded", "start.asked", "job.next-started"] {
        let alone = Alone::new();
        let id = alone.start(&[&GOES_ON[..], &["--end"]].concat());
        alone.show(&id);
        alone.takes_back();
        let first = alone.computer.until(step, &["jobs", "show", &id]);
        for _ in 0..2 {
            alone.computer.a_while_later();
            alone.show(&id);
            alone.computer.result(&["jobs"]);
            alone.has_one_at_most(step);
        }
        assert!(first.finish().status.success(), "{step}");
        alone.comes_to(&id, "running", step);
        alone.begins_again(2);
        assert_eq!(alone.computer.cloud().starts(), 2, "{step}");
        alone.lets_it_end();
        assert_eq!(alone.waits(&id).0, 3);
        assert_eq!(alone.began().len(), 2, "{step}");
        assert_eq!(alone.computer.result(&["ps"])["servers"], json!([]));
    }
}
