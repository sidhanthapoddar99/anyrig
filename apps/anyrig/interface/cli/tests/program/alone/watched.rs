//! The background service carries the jobs on while no terminal does, and nobody runs a command.

use std::fs;

use jiff::SignedDuration;
use rustix::process::{Pid, Signal, kill_process};
use serde_json::Value;

use super::{Alone, GOES_ON};
use crate::computer::{text, wait};

const MINUTE: SignedDuration = SignedDuration::from_mins(1);

impl Alone {
    /// What is written down, without a look at any server.
    fn known(&self, id: &str) -> Value {
        let all = self.computer.result(&["jobs", "--all", "--known"]);
        let all = all["jobs"].as_array().expect("a list").clone();
        let its = all.into_iter().find(|one| one["id"] == id);
        its.expect("it is known")
    }

    /// Lets the time pass that the service waits between two looks, until this is so.
    #[track_caller]
    fn comes_by_itself(&self, what: &str, mut is_so: impl FnMut() -> bool) {
        let mut looks = 0;
        wait(what, || {
            looks += 1;
            if looks % 100 == 1 {
                self.computer.cloud().pass_time(MINUTE);
            }
            is_so().then_some(())
        });
    }

    fn seen(&self, id: &str) {
        self.comes_by_itself("a look at the job", || {
            self.known(id)["state"] == "running" && self.known(id)["seen_at"] != Value::Null
        });
    }

    fn log(&self) -> String {
        fs::read_to_string(self.computer.home().join("service/log")).unwrap_or_default()
    }

    /// Kills the service, as the system does when its memory runs out.
    fn kills_the_service(&self) {
        for id in self.computer.services() {
            let id = Pid::from_raw(i32::try_from(id).expect("an ID")).expect("an ID");
            let _ = kill_process(id, Signal::KILL);
        }
        wait("its end", || {
            self.computer.services().is_empty().then_some(())
        });
    }
}

/// From the start until its files are here and its server is gone, over a server that was taken back.
#[test]
fn a_job_goes_on_and_comes_to_its_end_while_nobody_is_there() {
    let alone = Alone::watched();
    let bucket = alone.bucket("saves");
    let more = ["--save", "work", "--save-to", "saves", "--pull", "work"];
    let id = alone.start(&[&GOES_ON[..], &more, &["--end"]].concat());
    alone.seen(&id);
    alone.comes_by_itself("a save", || {
        let files = alone.files(&bucket);
        files.iter().any(|one| one.ends_with("/whole"))
    });
    alone.seen(&id);
    alone.takes_back();
    alone.comes_by_itself("the next server", || alone.began().len() == 2);
    assert_eq!(alone.servers().len(), 1);
    alone.ends_with(0);
    let work = alone.computer.work().join("work");
    alone.comes_by_itself("its files", || work.exists());
    alone.comes_by_itself("the end of its server", || alone.servers().is_empty());
    alone.comes_by_itself("the end of its saves", || alone.files(&bucket).is_empty());
    assert_eq!(alone.known(&id)["state"], "ended");
    let over = format!("Job {id} is ended");
    alone.comes_by_itself("its last line in the log", || alone.log().contains(&over));
    let log = alone.log();
    assert!(
        log.contains(&format!("Job {id} goes on on server")),
        "{log}"
    );
    assert!(
        !log.contains("ANYRIG_SAVED"),
        "no word of the command: {log}"
    );
    assert_eq!(alone.waits(&id).0, 0);
    assert_eq!(alone.computer.cloud().starts(), 2);
}

/// The service dies anywhere while it starts the next server. Another program takes it up, and there is one server.
#[test]
fn a_service_that_is_killed_while_it_goes_on_leaves_one_server_at_most() {
    for step in [
        "job.server-lost",
        "job.next-recorded",
        "start.asked",
        "start.marked",
        "job.next-started",
        "job.asked",
        "job.begun",
    ] {
        let alone = Alone::watched();
        let id = alone.start(&[&GOES_ON[..], &["--save", "work", "--end"]].concat());
        alone.computer.cloud().pass_time(MINUTE * 10);
        alone.comes_by_itself("a save here", || {
            let saves = alone.computer.result(&["jobs", "saves", &id]);
            saves["saves"][0]["is_whole"] == true
        });
        alone.kills_the_service();
        alone.takes_back();
        let words = ["service", "run"];
        let mut service = alone
            .computer
            .will_wait("--default-signal=INT,HUP", step, &words);
        service.arrives();
        service.process.kill().expect("killed");
        service.process.wait().expect("ended");
        assert!(alone.servers().len() <= 1, "{step}");
        // The next service that anybody starts carries it on.
        alone.computer.run(&["jobs"]);
        alone.comes_by_itself("its second beginning", || {
            assert!(alone.servers().len() <= 1, "{step}");
            alone.began().len() == 2
        });
        alone.lets_it_end();
        alone.comes_by_itself("the end of its server", || alone.servers().is_empty());
        assert_eq!(alone.waits(&id).0, 3, "{step}");
        assert_eq!(alone.began().len(), 2, "{step}");
    }
}

/// An open job is something to watch, also when no rented server is. The service goes once it is over.
#[test]
fn the_service_stays_for_a_job_that_waits_for_its_next_server() {
    let mut computer = crate::computer::watched(crate::computer::Computer::ready);
    computer.lingers = 1;
    let alone = Alone::with(computer);
    let id = alone.start(&GOES_ON);
    alone.seen(&id);
    alone.computer.cloud().run_out_of_spot(false);
    alone.takes_back();
    alone.comes_by_itself("a try for the next server", || {
        alone.log().contains("no Spot server")
    });
    assert_eq!(alone.known(&id)["state"], "waiting");
    std::thread::sleep(std::time::Duration::from_millis(1500));
    assert_eq!(alone.computer.services().len(), 1);
    alone.computer.cloud().run_out_of_spot(true);
    // The pause after a try that gave none, and no more: the hours of the next server count from its start, and a clock
    // that ran on would end it before the job has begun there.
    alone.computer.cloud().pass_time(MINUTE * 10);
    alone.comes_by_itself("the next server", || alone.began().len() == 2);
    let said = alone.computer.run(&["service"]);
    assert!(text(&said.stdout).contains("job"), "{said:?}");
    alone.computer.result(&["jobs", "stop", &id]);
    alone.computer.result(&["down", "demo"]);
    wait("the end of the service", || {
        alone.computer.services().is_empty().then_some(())
    });
}
