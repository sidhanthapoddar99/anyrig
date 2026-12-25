//! The same at a provider without ssh, where a program on the machine ends it and each call to the machine can keep it
//! awake.

use std::time::Instant;

use anyrig_base::clock::Clock;
use anyrig_fake::Machines;
use anyrig_store::Row;
use anyrig_types::server::{Server, ServerState};
use jiff::SignedDuration;

use super::*;

fn linked() -> (Rig, Machines) {
    let rig = Rig::new();
    let machines = rig.fake.work_over_a_link();
    (rig, machines)
}

impl Rig {
    /// Its ID here and at the provider, and its end.
    async fn started(&self) -> (RecordId, String, Timestamp) {
        let provider = self.engine.provider("fake", "p").expect("a provider");
        let at_work = begin(&self.engine).expect("a hold");
        let request = Request {
            job: None,
            ..self.request(&at_work)
        };
        let started = self.engine.life(&*provider).start(&request).await;
        let record = started.expect("it starts").record;
        let server = record.server().expect("a server");
        let provider_id = server.provider_id.clone().expect("an ID there");
        (record.id.clone(), provider_id, server.reserved_end)
    }

    /// What a look finds at this many minutes after that end.
    async fn look(&self, end: Timestamp, minutes: i64) -> Vec<Settling> {
        let then = end + SignedDuration::from_mins(minutes);
        self.fake.pass_time(then.duration_since(self.fake.now()));
        let settled = self.engine.settle(&[]).await.expect("settled");
        settled.into_iter().map(|one| one.outcome).collect()
    }

    fn server(&self, id: &RecordId) -> Server {
        match self.engine.store.get(id).expect("read") {
            Some(Row::Sound(record)) => record.server().expect("a server").clone(),
            other => panic!("{other:?}"),
        }
    }
}

#[tokio::test]
async fn a_job_brings_its_results_and_its_samples_back() {
    let (rig, _machines) = linked();
    let done = rig.job_with("mkdir out; echo x >out/y; sleep 2", true, &|_| {});
    let done = done.await.expect("it is done");
    assert_eq!((done.ran.exit_code, done.pulled.len()), (0, 1));
    assert_eq!(fs::read(rig.here().join("out/y")).expect("here"), b"x\n");
    assert!(done.ran.samples.is_some_and(|its| its.count > 0));
    assert_eq!(rig.fake.left(), []);
}

#[tokio::test]
async fn a_job_that_nobody_holds_any_more_is_ended() {
    let (rig, _machines) = linked();
    let provider = rig.engine.provider("fake", "p").expect("a provider");
    let at_work = begin(&rig.engine).expect("a hold");
    let life = rig.engine.life(&*provider);
    life.start(&rig.request(&at_work)).await.expect("it starts");
    assert_eq!(rig.engine.settle(&[]).await.expect("settled"), []);
    drop(at_work);
    let settled = rig.engine.settle(&[]).await.expect("settled");
    assert_eq!(settled.len(), 1);
    assert_eq!(settled[0].outcome, Settling::Ended);
    assert_eq!(rig.fake.left(), []);
}

/// The background service looks every few minutes. If a look woke the machine, no idle one would ever be given back.
#[tokio::test]
async fn a_look_asks_the_provider_and_never_the_machine() {
    let (rig, _machines) = linked();
    let (id, _, end) = rig.started().await;
    rig.fake.count();
    for minutes in [-50, -30, -10, -1] {
        assert_eq!(rig.look(end, minutes).await, []);
    }
    assert!(rig.fake.calls(Operation::IsGone) >= 4, "it asked each time");
    assert_eq!(rig.fake.calls(Operation::Link), 0);
    assert_eq!(rig.server(&id).state, ServerState::Proved);
}

/// The person's own command can end the program that would end the machine.
#[tokio::test]
async fn a_machine_that_does_not_end_itself_is_ended_and_one_that_does_is_closed() {
    for is_broken in [false, true] {
        let (rig, _machines) = linked();
        let (id, provider_id, end) = rig.started().await;
        if is_broken {
            rig.fake.kill_timer(&provider_id);
        } else {
            // Its program there is a real one, so it needs a moment to see what time it is.
            rig.fake.pass_time(end.duration_since(rig.fake.now()));
            let began = Instant::now();
            while !rig.fake.left().is_empty() {
                assert!(began.elapsed() < Duration::from_secs(30), "it ends itself");
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }
        // Until ten minutes after its end it may still be shutting down.
        let found = rig.look(end, 1).await;
        let late = rig.look(end, 11).await;
        if is_broken {
            assert_eq!((found, late), (vec![], vec![Settling::Ended]));
        } else {
            assert_eq!((found, late), (vec![Settling::HadEnded], vec![]));
        }
        assert_eq!(rig.server(&id).state, ServerState::Gone);
        assert_eq!(rig.fake.left(), []);
    }
}

#[tokio::test]
async fn a_machine_that_is_gone_before_its_end_is_told_as_such() {
    let (rig, _machines) = linked();
    let (id, provider_id, end) = rig.started().await;
    rig.fake.end_in_console(&provider_id);
    let found = rig.look(end, -20).await;
    assert_eq!(found, [Settling::WentEarly]);
    let server = rig.server(&id);
    assert!(server.is_end_unknown && server.gone_at.is_some_and(|gone| gone < end));
}

/// Nobody asks for each session: one list of the account says that all of them run.
#[tokio::test]
async fn one_question_is_enough_for_several_machines() {
    let (rig, _machines) = linked();
    let (first, _, end) = rig.started().await;
    let (second, _, _) = rig.started().await;
    rig.fake.count();
    assert_eq!(rig.look(end, -30).await, []);
    let asked = [
        Operation::LookMany,
        Operation::IsGone,
        Operation::Look,
        Operation::Link,
    ];
    assert_eq!(asked.map(|on| rig.fake.calls(on)), [1, 0, 0, 0]);
    // The list alone closes nothing. The one that is missing on it is asked about.
    let gone = rig.server(&first).provider_id.expect("an ID");
    rig.fake.end_in_console(&gone);
    assert_eq!(rig.look(end, -20).await, [Settling::WentEarly]);
    assert_eq!(rig.fake.calls(Operation::IsGone), 1);
    assert_eq!(rig.server(&second).state, ServerState::Proved);
}

/// A look may have to wait for its turn, also at a provider without ssh. What nothing else ends any more does not.
#[tokio::test]
async fn a_machine_that_is_due_ends_before_any_look() {
    let (rig, _machines) = linked();
    let (due, provider_id, end) = rig.started().await;
    let life_of = |hours| end + SignedDuration::from_hours(hours);
    rig.fake.kill_timer(&provider_id);
    // The others start so late that they run on well after that end.
    rig.fake.pass_time(SignedDuration::from_mins(50));
    rig.started().await;
    rig.started().await;
    slow_down(&rig.engine.home);
    let now = end + SignedDuration::from_mins(11);
    rig.fake.pass_time(now.duration_since(rig.fake.now()));
    let settled = rig.engine.settle(&[]).await.expect("settled");
    let its = settled.iter().find(|one| one.id == due.as_str());
    assert_eq!(its.expect("named").outcome, Settling::Ended);
    assert!(rig.server(&due).gone_at.expect("gone") < life_of(1));
    assert_eq!(rig.fake.left().len(), 2);
}
