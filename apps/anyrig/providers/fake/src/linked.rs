//! The fake cloud when no ssh reaches its machines: what it answers then, and what a test can do to it.

use std::{
    path::{Path, PathBuf},
    sync::Mutex,
    time::Duration,
};

use anyrig_provider_contract::{
    Amount, Failure, FailureKind, More, Worth,
    link::{Limits, Link, SignIn},
};
use anyrig_types::{id::RecordId, money::Usd};
use jiff::{SignedDuration, civil::date};

use crate::{
    DISK_PRICE, Fake,
    cloud::Cloud,
    link::{self, FakeLink, Machine, is_the_timer},
};

/// What its account pays with then, and what one of them is worth.
pub const UNITS: &str = "compute units";
pub const UNIT: Usd = Usd::from_micros(100_000);

/// The ID that a machine for this record has. Nothing else goes into it, so it says whose the machine is.
pub(crate) fn id_of(tag: &RecordId) -> String {
    format!("anyrig-{tag}")
}

/// The machines without ssh. Their programs run on this computer for real, and none of them may outlive the test.
#[must_use = "the machines stop when this is dropped"]
pub struct Machines(PathBuf);

impl Drop for Machines {
    fn drop(&mut self) {
        for one in std::fs::read_dir(&self.0).into_iter().flatten().flatten() {
            Machine::of(&self.0, &one.file_name().to_string_lossy()).shut();
        }
    }
}

impl Fake {
    /// From now on no ssh reaches its machines. Each has an ID made out of its record's, nobody says when it
    /// started, a program inside ends it, and the account pays in units. The machines run for as long as the result
    /// lives.
    pub fn work_over_a_link(&self) -> Machines {
        std::fs::create_dir_all(self.machines()).expect("a folder for the machines");
        self.with(|cloud| cloud.is_linked = true);
        Machines(self.machines())
    }

    /// From now on nobody says what its units are worth.
    pub fn hide_worth(&self) {
        self.with(|cloud| cloud.hides_worth = true);
    }

    /// From now on it answers only after somebody has signed in.
    pub fn ask_for_login(&self) {
        self.with(|cloud| cloud.asks_for_login = true);
    }

    /// What an account may have at once and start in an hour and in a day, and how many hours a machine may run.
    pub fn limit(&self, at_once: u32, an_hour: u32, a_day: u32, hours: u32) {
        self.with(|cloud| cloud.allows = [at_once, an_hour, a_day, hours].map(Some));
    }

    /// Every connection to a machine breaks, and none is made any more until [`Fake::mend_links`].
    pub fn cut_links(&self) {
        link::set(&self.machines(), false, true);
    }

    /// No connection to a machine says a word any more, and none ends.
    pub fn silence_links(&self) {
        link::set(&self.machines(), true, false);
    }

    pub fn mend_links(&self) {
        link::set(&self.machines(), false, false);
    }

    /// No program begins on a machine for as long as this holds. Those that run go on, and files are still taken.
    pub fn hold_programs(&self, is_held: bool) {
        link::hold(&self.machines(), is_held);
    }

    /// The programs on a machine take it that they have waited for this much longer in all. Its clock stays that of the cloud.
    pub fn pass_on(&self, id: &str, by: Duration) {
        self.machine(id).pass(by);
    }

    /// Whether the cloud says that it has not finished with a start.
    pub fn leave_a_start_open(&self, is_open: bool) {
        self.with(|cloud| cloud.is_start_open = is_open);
    }

    /// Somebody ends the program that ends the machine.
    pub fn kill_timer(&self, id: &str) {
        let _ = self.machine(id).stop(is_the_timer);
    }

    /// The home of whoever works on a linked machine.
    pub fn home_on(&self, id: &str) -> PathBuf {
        self.machine(id).home()
    }

    /// A program in here is found on a linked machine before the system's own.
    pub fn programs_on(&self, id: &str) -> PathBuf {
        self.machine(id).programs()
    }

    /// The clock of a linked machine is off by this much from now on.
    pub fn set_machine_clock_off(&self, id: &str, by: SignedDuration) {
        self.machine(id).set_clock_off(by.as_secs());
    }

    pub(crate) fn is_linked(&self) -> bool {
        self.with(|cloud| cloud.is_linked)
    }

    pub(crate) fn machines(&self) -> PathBuf {
        self.file.with_file_name("fake-machines")
    }

    pub(crate) fn machine(&self, id: &str) -> Machine {
        Machine::of(&self.machines(), id)
    }

    pub(crate) fn link_to(&self, id: &str) -> Box<dyn Link> {
        Box::new(FakeLink {
            fake: self.clone(),
            id: id.to_owned(),
            running: Mutex::new(Vec::new()),
        })
    }

    pub(crate) fn its_limits(&self) -> Limits {
        let [at_once, starts_an_hour, starts_a_day, hours] = self.with(|cloud| cloud.allows);
        Limits {
            at_once,
            starts_an_hour,
            starts_a_day,
            longest: hours.map(|hours| SignedDuration::from_hours(hours.into())),
        }
    }

    fn signed_in(&self) -> PathBuf {
        self.file.with_file_name("fake-signed-in")
    }

    pub(crate) fn has_signed_in(&self) -> Result<(), Failure> {
        if !self.with(|cloud| cloud.asks_for_login) || self.signed_in().exists() {
            return Ok(());
        }
        let why = "fake: nobody has signed in";
        Err(Failure::new(FailureKind::NoLogin, why).with_fix("Sign in: anyrig login fake"))
    }

    /// A sign-in that asks one question, as a real one would.
    pub(crate) fn its_sign_in(&self) -> SignIn {
        let ask = "printf 'fake: the password? ' && read -r word && test -n \"$word\" && : >\"$FAKE_SIGNED_IN\"";
        SignIn {
            program: PathBuf::from("/bin/sh"),
            args: ["-c", ask].map(str::to_owned).to_vec(),
            env: vec![(
                "FAKE_SIGNED_IN".to_owned(),
                self.signed_in().display().to_string(),
            )],
        }
    }
}

impl Cloud {
    /// What it says of an offer beside its price, which is `micros` for an hour.
    pub(crate) fn more(&self, micros: u64) -> More {
        More {
            own_price: (self.is_linked || self.purse.units.is_some())
                .then(|| self.in_units(micros)),
            after_end_per_hour: self.tells_after_end.then_some(DISK_PRICE),
            most_servers: self
                .market
                .and_then(|market| market.sells_once.then_some(1)),
            least: self.beside.map(|(least, _)| least),
            traffic_out_per_gib: self.beside.map(|(_, traffic)| traffic),
            ..More::default()
        }
    }

    /// What a price in dollars is in units, at the fake's own rate.
    pub(crate) fn in_units(&self, micros: u64) -> Amount {
        self.units(micros * 1000 / UNIT.micros())
    }

    pub(crate) fn units(&self, thousandths: u64) -> Amount {
        let worth = Worth {
            each: UNIT,
            from: "the fake's price list".to_owned(),
            as_of: Some(date(2026, 1, 1)),
        };
        Amount::Units {
            name: UNITS.to_owned(),
            thousandths,
            worth: (!self.hides_worth).then_some(worth),
        }
    }

    /// A machine that something inside has ended is gone from this moment on.
    pub(crate) fn look_at_machines(&mut self, all: &Path) {
        let now = self.now;
        for server in self.linked().filter(|server| server.gone_at.is_none()) {
            if Machine::of(all, &server.id).is_off() {
                server.end = Some(now);
            }
        }
    }

    /// Nothing goes on running on a machine that is gone.
    pub(crate) fn shut_machines(&mut self, all: &Path) {
        for server in self.linked().filter(|server| server.gone_at.is_some()) {
            Machine::of(all, &server.id).shut();
        }
    }
}
