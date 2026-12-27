//! What a job does when a step fails and then works, on the fake provider.

use std::{cell::RefCell, fs, os::unix::fs::PermissionsExt, path::Path};

use anyrig_base::{files, home::Home};
use anyrig_fake::{Doors, Fake, Operation, TYPE, Trouble};
use anyrig_lifecycle::Request;

use super::*;
use crate::{
    Settling,
    start::{How, Wanted as Start},
    testing::{PROVIDERS, slow_down},
};

/// What a provider without ssh does with a job and with its server. Only Linux can play its machines.
#[cfg(target_os = "linux")]
mod linked;

struct Rig {
    // Before the folder, because the doors live in it.
    #[cfg_attr(
        not(target_os = "linux"),
        expect(dead_code, reason = "they stay open for as long as this")
    )]
    doors: Doors,
    fake: Fake,
    engine: Engine,
    folder: tempfile::TempDir,
}

impl Rig {
    fn new() -> Self {
        let folder = tempfile::tempdir().expect("a folder");
        let home = Home::at(&folder.path().join("home")).expect("a home");
        let config = "defaults.account = \"work\"\ncaps.day = 10\n[accounts.work]\nprovider = \
                      \"fake\"\nprofile = \"p\"\nregion = \"nowhere-1\"\n";
        files::write_private(&home.config(), config.as_bytes()).expect("written");
        let config = anyrig_config::Config::read(&home.config(), PROVIDERS.names).expect("read");
        let fake = Fake::at(home.root());
        Self {
            doors: fake.answer_ssh(2),
            fake,
            engine: Engine::open(PROVIDERS, home, config).expect("an engine"),
            folder,
        }
    }

    fn here(&self) -> &Path {
        self.folder.path()
    }

    /// What this job asks for.
    fn request(&self, job: &AtWork) -> Request {
        let start = Start {
            account: None,
            server_type: Some(TYPE.to_owned()),
            region: None,
            how: How::OnDemand,
            time: None,
            traffic_out_gib: None,
            max_usd: None,
            key: None,
            name: None,
            description: None,
            project: None,
            labels: Vec::new(),
            size: None,
            from: None,
        };
        let (_, request) = start.request(&self.engine.config).expect("a request");
        Request {
            job: Some(job.id.clone()),
            ..request
        }
    }

    /// Runs this in a job that brings `out` back, and tells `hears` of each stage by its name.
    async fn job(&self, script: &str, hears: &dyn Fn(&str)) -> Result<Finished, Refusal> {
        self.job_with(script, false, hears).await
    }

    async fn job_with(
        &self,
        script: &str,
        samples: bool,
        hears: &dyn Fn(&str),
    ) -> Result<Finished, Refusal> {
        let engine = &self.engine;
        let provider = engine.provider("fake", "p").expect("a provider");
        let at_work = begin(engine).expect("a hold");
        let started = engine.life(&*provider).start(&self.request(&at_work)).await;
        let work = Work {
            push: None,
            command: ["sh", "-c", script].map(OsString::from).to_vec(),
            folder: None,
            samples,
            pulls: Work::wishes(&["out".into()], Some(self.here())).expect("free"),
            keeps: false,
        };
        let job = OneShot {
            engine,
            provider: &*provider,
            work: &work,
            asked: &Asked::default(),
            hears: &|stage| {
                hears(match stage {
                    Stage::Pushing(_) => "push",
                    Stage::Running => "run",
                    Stage::Pulling(..) => "pull",
                    Stage::News(_) => "news",
                    Stage::Again(_) => "again",
                    Stage::Ending => "end",
                });
            },
        };
        let id = started.expect("it starts").record.id;
        job.finish(&id, Ends::default()).await
    }
}

/// Lets nobody write into the folder, or lets them again.
fn close(folder: &Path, is_closed: bool) {
    let mode = if is_closed { 0o500 } else { 0o700 };
    fs::set_permissions(folder, fs::Permissions::from_mode(mode)).expect("changed");
}

/// The folder here takes nothing at first, as a full disk or a broken connection would.
#[tokio::test]
async fn a_pull_that_fails_is_tried_again_before_anything_ends() {
    let rig = Rig::new();
    let stages = RefCell::new(Vec::new());
    let hears = |stage: &str| {
        stages.borrow_mut().push(stage.to_owned());
        match stage {
            "run" => close(rig.here(), true),
            "again" => close(rig.here(), false),
            _ => {}
        }
    };
    let done = rig.job("mkdir out; echo x >out/y", &hears).await;
    let done = done.expect("it comes back in the end");
    assert_eq!(*stages.borrow(), ["run", "pull", "again", "pull", "end"]);
    assert_eq!(done.pulled.len(), 1);
    assert_eq!(done.runs_until(), None);
    assert_eq!(rig.fake.left(), []);
}

#[tokio::test]
async fn a_pull_that_never_works_leaves_the_server_to_its_own_end() {
    let rig = Rig::new();
    let hears = |stage: &str| {
        if stage == "run" {
            close(rig.here(), true);
        }
    };
    let refusal = rig.job("mkdir out; echo x >out/y", &hears).await;
    close(rig.here(), false);
    let refusal = refusal.expect_err("nothing came back");
    assert_eq!(refusal.cause, Cause::CopyBroken);
    assert!(
        refusal.message.contains("The server stays up"),
        "{refusal:?}"
    );
    assert_eq!(rig.fake.left().len(), 1);
    // The hold of the job is free by now, and still no recovery ends the server.
    let settled = rig.engine.settle(&[]).await.expect("settled");
    assert!(settled.is_empty(), "{settled:?}");
    assert_eq!(rig.fake.left().len(), 1);
}

#[tokio::test]
async fn an_end_that_fails_is_tried_again() {
    let rig = Rig::new();
    let hears = |stage: &str| {
        if stage == "end" {
            rig.fake.make_trouble(Operation::End, Trouble::NotAllowed);
        }
    };
    let done = rig.job("mkdir out", &hears).await;
    assert_eq!(done.expect("it ends").cost, Usd::parse("0.36"));
    assert_eq!(rig.fake.left(), []);
}

/// Its server costs money and nobody needs it any more, so its end is no mere look.
#[tokio::test]
async fn the_server_of_a_dead_job_is_ended_even_while_the_provider_asks_to_slow_down() {
    let rig = Rig::new();
    let provider = rig.engine.provider("fake", "p").expect("a provider");
    let at_work = begin(&rig.engine).expect("a hold");
    let life = rig.engine.life(&*provider);
    let started = life.start(&rig.request(&at_work)).await;
    let id = started.expect("it starts").record.id;
    slow_down(&rig.engine.home);
    let looks = async || {
        let settled = rig.engine.settle(&[]).await.expect("settled");
        let [one] = settled.as_slice() else {
            panic!("{settled:?}");
        };
        assert_eq!(one.id, id.as_str());
        one.outcome
    };
    assert_eq!(looks().await, Settling::NoAnswer, "the job is at work");
    assert_eq!(rig.fake.left().len(), 1);
    drop(at_work);
    assert_eq!(looks().await, Settling::Ended);
    assert_eq!(rig.fake.left(), []);
}

/// A command can run for hours, and the address of a rented container can change at any time before each step.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn each_step_goes_to_the_address_that_the_server_has_now() {
    let rig = Rig::new();
    rig.fake.be_a_market(anyrig_fake::Market::default());
    let hears = |stage: &str| {
        if stage == "end" {
            return;
        }
        let server = &rig.engine.store.list(true).expect("records").sound;
        let server = server.iter().find(|one| one.server().is_some());
        let access = anyrig_access::Access::new(
            &rig.engine.home,
            &server.expect("a server").id,
            anyrig_access::LIMITS,
        );
        let nobody = anyrig_provider_contract::Address {
            host: "127.0.0.1".to_owned(),
            port: 9,
            user: "nobody".to_owned(),
        };
        access.point_at(&nobody).expect("written");
        rig.doors.cut();
    };
    let done = rig.job("mkdir out; echo x >out/y", &hears).await;
    let done = done.expect("both steps found it");
    assert_eq!(done.pulled.len(), 1);
    assert_eq!(rig.fake.left(), []);
}
