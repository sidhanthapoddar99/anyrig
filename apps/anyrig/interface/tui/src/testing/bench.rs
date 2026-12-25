//! A stage with a real engine behind it: what the screen asks for is done, on the fake provider in a home of
//! its own.

use std::{
    collections::VecDeque,
    thread,
    time::{Duration, Instant},
};

use anyrig_actions::{
    Providers,
    jobs::{Job, Jobs},
};
use anyrig_base::{clock::Clock, files, home::Home};
use anyrig_config::Place;
use anyrig_fake::{Doors, Fake, NAME};
use anyrig_inventory::{
    Inventory, Program,
    view::{ServiceView, Snapshot},
};
use anyrig_types::id::RecordId;
use crossterm::event::KeyCode::{self, Char};
use jiff::tz::TimeZone;

use super::stage::Stage;
use crate::{
    app::{
        msg::{Effect, Msg},
        work::Ask,
    },
    events::source::ask_of,
};

const PROVIDERS: Providers = Providers {
    names: &[NAME],
    title: |_| "Fake",
    is_built: |_| true,
    is_tried: |_| true,
    open: |_, _, _, home| Ok(Box::new(Fake::at(home.root()))),
    policy: |_| None,
    clock: |home| Box::new(Fake::at(home)),
    answer: std::time::Duration::from_secs(5),
    wake: |_| {},
};

const CONFIG: &str = "defaults.account = \"work\"\ncaps.day = 10\ncaps.month = 100\n\
    [accounts.work]\nprovider = \"fake\"\nprofile = \"p\"\nregion = \"nowhere-1\"\n\
    [accounts.play]\nprovider = \"fake\"\nprofile = \"q\"\nregion = \"nowhere-1\"\n";

pub(crate) struct Bench {
    pub(crate) stage: Stage,
    pub(crate) jobs: Jobs,
    // Before the folder, because the doors live in it.
    _doors: Doors,
    pub(crate) fake: Fake,
    pub(crate) inventory: Inventory,
    /// Every question that the screen asked.
    pub(crate) asked: Vec<Ask>,
    /// The screen wanted to leave.
    pub(crate) has_quit: bool,
    folder: tempfile::TempDir,
}

impl Bench {
    pub(crate) fn new(size: (u16, u16), page: &str) -> Self {
        Self::with_a_project(size, page, "")
    }

    /// The few seconds are over in which an answer is good for the next one who asks.
    pub(crate) fn a_while_later(&self) {
        let answers = self.folder.path().join("home/answers");
        for file in std::fs::read_dir(answers).expect("read") {
            std::fs::remove_file(file.expect("read").path()).expect("deleted");
        }
    }

    /// In a folder with this project file, or without one when the text is empty.
    pub(crate) fn with_a_project(size: (u16, u16), page: &str, project: &str) -> Self {
        let folder = tempfile::tempdir().expect("a folder");
        let work = folder.path().join("work");
        std::fs::create_dir(&work).expect("made");
        if !project.is_empty() {
            std::fs::write(work.join("anyrig.toml"), project).expect("written");
        }
        let place = Place::at(work, Some(folder.path().to_owned()));
        let home = Home::at(&folder.path().join("home")).expect("a home");
        files::write_private(&home.config(), CONFIG.as_bytes()).expect("written");
        let fake = Fake::at(home.root());
        let program = Program {
            version: "0.1.0".to_owned(),
            providers: vec![anyrig_inventory::view::ProviderView {
                name: NAME.to_owned(),
                title: "Fake".to_owned(),
                built: true,
                tried: true,
            }],
            newer: |_| None,
            service: |_| ServiceView::default(),
            notices: &[],
        };
        let clock = Box::new(Fake::at(home.root()));
        let inventory = Inventory::new(home.clone(), program, clock, TimeZone::UTC);
        let inventory = inventory.in_project(place.clone());
        let snapshot = inventory.read().expect("a snapshot");
        let mut bench = Self {
            stage: Stage::new(snapshot, size, page),
            jobs: Jobs::new(PROVIDERS, home, Some(place), || {}),
            _doors: fake.answer_ssh(6),
            fake,
            inventory,
            asked: Vec::new(),
            has_quit: false,
            folder,
        };
        let began = std::mem::take(&mut bench.stage.began);
        bench.act(began);
        bench.look();
        bench
    }

    pub(crate) fn write_project(&self, text: &str) {
        std::fs::write(self.folder.path().join("work/anyrig.toml"), text).expect("written");
    }

    fn snapshot(&self) -> Snapshot {
        self.inventory.read().expect("a snapshot")
    }

    /// The screen gets the time, the numbers and the work as they are now.
    pub(crate) fn look(&mut self) {
        let messages = [
            Msg::Tick(self.fake.now()),
            Msg::Read(Ok(Box::new(self.snapshot()))),
            Msg::Jobs(self.jobs.list()),
        ];
        for message in messages {
            let effects = self.stage.app.take(message);
            self.act(effects);
        }
    }

    /// Does what the screen asks for, and gives it the answers.
    pub(crate) fn act(&mut self, effects: Vec<Effect>) {
        let mut waits = VecDeque::from(effects);
        while let Some(effect) = waits.pop_front() {
            match effect {
                Effect::Ask { number, ask } => {
                    self.asked.push((*ask).clone());
                    let answer = Box::new(ask_of(&self.inventory, &self.jobs, *ask));
                    waits.extend(self.stage.app.take(Msg::Heard { number, answer }));
                }
                Effect::Quit => self.has_quit = true,
                _ => {}
            }
        }
    }

    pub(crate) fn key(&mut self, code: KeyCode) {
        let effects = self.stage.key(code);
        self.act(effects);
    }

    pub(crate) fn keys(&mut self, letters: &str) {
        for letter in letters.chars() {
            self.key(Char(letter));
        }
    }

    pub(crate) fn click(&mut self, words: &str) {
        let effects = self.stage.click(words);
        self.act(effects);
    }

    /// Waits until nothing is at work, and shows that.
    pub(crate) fn done(&mut self) -> Job {
        let began = Instant::now();
        while self.jobs.is_at_work() {
            assert!(began.elapsed() < Duration::from_secs(30));
            thread::sleep(Duration::from_millis(5));
        }
        self.look();
        self.jobs.list().remove(0)
    }

    /// Opens the page that a start is asked for on, and fills in what the fake needs.
    pub(crate) fn fill(&mut self, name: &str) {
        self.key(KeyCode::Down);
        self.key(KeyCode::Enter);
        self.keys("t3.small");
        self.key(KeyCode::Enter);
        self.down_to_the_time();
        self.key(KeyCode::Enter);
        self.keys("2h");
        self.key(KeyCode::Enter);
        // Past what it sends to the internet.
        self.key(KeyCode::Down);
        self.key(KeyCode::Enter);
        self.keys(name);
        self.key(KeyCode::Enter);
        self.key(KeyCode::End);
    }

    /// From the row after the type.
    pub(crate) fn down_to_the_time(&mut self) {
        for _ in 0..5 {
            self.key(KeyCode::Down);
        }
    }

    /// A server that runs, started without the screen.
    pub(crate) fn started(&mut self, name: &str) -> RecordId {
        let form = anyrig_actions::form::Form {
            server_type: "t3.small".to_owned(),
            time: "2h".to_owned(),
            name: name.to_owned(),
            ..Default::default()
        };
        let quote = self.jobs.quote_start(&form).expect("a price");
        let key = format!("bench-{}", self.fake.starts());
        self.jobs
            .start(&key, &form, quote.most, quote.project)
            .expect("it begins");
        let job = self.done();
        self.jobs.forget(&key).expect("it is done");
        self.look();
        job.servers[0].clone()
    }

    /// How often the screen asked for something that changes a server.
    pub(crate) fn orders(&self) -> usize {
        let is_order = |ask: &&Ask| {
            matches!(
                ask,
                Ask::Start { .. } | Ask::Longer { .. } | Ask::End { .. }
            )
        };
        self.asked.iter().filter(is_order).count()
    }
}
