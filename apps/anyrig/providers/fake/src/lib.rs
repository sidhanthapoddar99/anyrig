//! A provider that exists only on this computer. It costs nothing and it fails on command: it loses
//! answers, starts late, starts half, does not finish a deletion, or plays a trick with names and tags.
//!
//! Its whole cloud is one file, so a test can kill anyrig and then ask what the cloud still holds. Its
//! clock moves only when a test moves it, or when anyrig waits.
//!
//! Its servers are this computer: a test answers ssh for them with the system's own `sshd`.

mod allowance;
mod billing;
mod by_hand;
mod cloud;
mod container;
mod disk;
mod doors;
mod ends;
mod inside;
mod keeping;
mod link;
mod linked;
mod links;
mod market;
mod own;
mod provider;
mod registry;
mod trouble;
mod types;

use std::path::{Path, PathBuf};

use anyrig_base::{clock::Clock, files, lock::Lock};
use anyrig_provider_contract::{Address, Failure};
use anyrig_types::{id::RecordId, money::Usd};
use async_trait::async_trait;
use jiff::{SignedDuration, Timestamp};

use cloud::Cloud;
pub use cloud::Market;
pub use doors::{Doors, PROMPT};
pub use ends::HeldEnds;
pub use linked::{Machines, UNIT, UNITS};
pub use links::Links;
pub use own::{Agent, OwnServers, Setup};
pub use trouble::{Operation, Trouble};

pub const NAME: &str = "fake";
pub const REGION: &str = "nowhere-1";
/// A second region. It rents nothing before [`Fake::go_wide`].
pub const ELSEWHERE: &str = "elsewhere-1";
/// A region that is not turned on for the account.
pub const OFF: &str = "far-off-1";
/// The one type it rents, and its price for an hour, disk included. It is the type that the help's examples
/// ask for, so that a test can follow them word for word.
pub const TYPE: &str = "t3.small";
pub const PRICE: Usd = Usd::from_micros(360_000);
/// What a disk alone costs for an hour, once its server has ended and left it.
pub const DISK_PRICE: Usd = Usd::from_micros(10_000);
/// What each GiB of a server's disk above the usual one adds to an hour.
pub const MORE_DISK: Usd = Usd::from_micros(500);
/// What a GiB costs in a month in a bucket, a snapshot or an image.
pub const KEPT_PRICE: Usd = Usd::from_micros(50_000);
/// The password of its container registry. A test looks for it wherever it must not be.
pub const REGISTRY_PASSWORD: &str = "fake-registry-password";

/// What its bill has for the traffic of each server with a tag, whatever it sent.
pub const TRAFFIC: Usd = Usd::from_micros(45_000);
/// What a credit pays of each month's bill.
pub const BILL_CREDIT: Usd = Usd::from_micros(200_000);
/// What one question about the bill costs.
pub const PRICE_OF_ASKING: Usd = Usd::from_micros(20_000);

const FILE: &str = "fake-cloud.json";

#[derive(Clone, Debug)]
pub struct Fake {
    file: PathBuf,
    /// The login that it was opened with, and nothing for a test that looks from outside.
    profile: Option<String>,
}

/// What a test sees when it looks at the cloud from outside.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Left {
    pub id: String,
    pub tag: Option<RecordId>,
    /// When it ends by itself, if anything makes it.
    pub end: Option<Timestamp>,
}

/// A server as somebody has to describe it who answers for this cloud in the words of a real one.
#[derive(Clone, Debug)]
pub struct Held {
    pub id: String,
    pub tag: Option<RecordId>,
    pub pending: bool,
    pub name: String,
    /// Its own disk first, when it still exists, and then those that somebody attached later.
    pub disks: Vec<String>,
    pub started_at: Timestamp,
    pub gone_at: Option<Timestamp>,
    pub server_type: String,
    pub project: Option<String>,
    /// The end that its start asked for.
    pub planned_end: Option<Timestamp>,
    /// Its end was accepted and is not over.
    pub is_ending: bool,
    pub address: Option<Address>,
}

/// The folder for the folders of tests, by its whole path. On a Mac it stands behind a link, and a played server
/// names what it holds by the whole one.
pub fn temporary() -> PathBuf {
    let folder = std::env::temp_dir();
    folder.canonicalize().unwrap_or(folder)
}

impl Fake {
    /// Whether a cloud was made in the folder `folder`.
    pub fn is_at(folder: &Path) -> bool {
        folder.join(FILE).exists()
    }

    /// The cloud in the folder `folder`, made when it is missing.
    pub fn at(folder: &Path) -> Self {
        let fake = Self {
            file: folder.join(FILE),
            profile: None,
        };
        let _lock = fake.lock();
        if !fake.file.exists() {
            fake.save(&Cloud::new());
        }
        fake
    }

    /// The same cloud, for a program that opens it with this login. Every login sees every server, and only the
    /// records say whose it is.
    #[must_use]
    pub fn with_login(mut self, profile: &str) -> Self {
        self.profile = Some(profile.to_owned());
        self
    }

    fn lock(&self) -> Lock {
        Lock::wait(&self.file.with_extension("lock")).expect("the fake cloud's lock")
    }

    fn doors(&self) -> PathBuf {
        self.file.with_file_name("fake-doors")
    }

    fn save(&self, cloud: &Cloud) {
        Doors::tell_time(&self.doors(), cloud.now.as_second());
        link::tell_time(&self.machines(), cloud.now.as_second());
        let text = serde_json::to_vec_pretty(cloud).expect("the fake cloud is JSON");
        files::write_private(&self.file, &text).expect("the fake cloud can be written");
    }

    /// Reads the cloud, lets `act` change it, and writes it back, as one step for every program at once.
    fn with<T>(&self, act: impl FnOnce(&mut Cloud) -> T) -> T {
        let _lock = self.lock();
        let bytes = files::read_private(&self.file)
            .expect("the fake cloud can be read")
            .expect("it exists");
        let mut cloud: Cloud = serde_json::from_slice(&bytes).expect("the fake cloud is JSON");
        // What went on inside the machines since the last call. One can have ended itself.
        cloud.look_at_machines(&self.machines());
        cloud.settle();
        let result = act(&mut cloud);
        cloud.look_at_machines(&self.machines());
        cloud.settle();
        cloud.shut_machines(&self.machines());
        self.save(&cloud);
        result
    }

    /// Answers ssh for this cloud's servers, for as long as the result lives. Up to `most` of them can run at
    /// once. Without this no server ever gets an address, so no start succeeds.
    pub fn answer_ssh(&self, most: usize) -> Doors {
        let doors = Doors::open(&self.doors(), most);
        self.with(|cloud| cloud.doors = doors.all());
        doors
    }

    /// From now on it ends no server by itself. Each one has a timer inside, and it only ends what turns itself
    /// off.
    pub fn end_by_timers_inside(&self) {
        self.with(|cloud| cloud.has_timers_inside = true);
    }

    /// From now on it rents the machines of strangers as containers, each of which ends itself by a call from inside.
    pub fn be_a_market(&self, market: Market) {
        self.with(|cloud| cloud.market = Some(market));
    }

    /// The server only stands still from now on, and its disk bills on. Or it runs again.
    pub fn pause(&self, id: &str, is_stopped: bool) {
        self.with(|cloud| cloud.pause(id, is_stopped));
    }

    /// It takes no call from inside this server any more, or takes them again.
    pub fn refuse_calls(&self, id: &str, refuses: bool) {
        self.with(|cloud| cloud.door_inside(id).inside().refuse_calls(refuses));
    }

    /// How often this server has asked for its own end.
    pub fn times_asked(&self, id: &str) -> usize {
        self.with(|cloud| cloud.door_inside(id).inside().times_asked())
    }

    /// From now on the IDs of new servers and disks begin like this, and seventeen digits follow.
    pub fn name_ids(&self, server: &str, disk: &str) {
        self.with(|cloud| cloud.ids = Some((server.to_owned(), disk.to_owned())));
    }

    /// Every server of the open account that can be seen now, also those that are gone.
    pub fn held(&self) -> Vec<Held> {
        self.with(|cloud| cloud.held())
    }

    /// Whether its servers leave their disks when they end by themselves.
    pub fn disks_stay(&self) -> bool {
        self.with(|cloud| cloud.disks_stay)
    }

    /// The failure that waits for the next call of `on`, when it is one of those that `which` names.
    pub fn next_failure(&self, on: Operation, which: fn(Trouble) -> bool) -> Option<Failure> {
        self.with(|cloud| cloud.next_failure(on, which))
    }

    /// Somebody turns the server off and on again.
    pub fn reboot(&self, id: &str) {
        self.with(|cloud| cloud.reboot(id));
    }

    /// The next time that somebody gives this server a later end, that is refused and changes nothing.
    pub fn refuse_next_move(&self, id: &str) {
        self.with(|cloud| cloud.refuse_next_move(id));
    }

    /// The next script that sets or moves the end in this server stops for good after this many calls, as when
    /// the power goes.
    pub fn cut_next_script(&self, id: &str, calls: u32) {
        self.with(|cloud| cloud.cut_next_script(id, calls));
    }

    /// The server's own clock is off by this much from now on.
    pub fn set_clock_off(&self, id: &str, by: SignedDuration) {
        self.with(|cloud| cloud.set_clock_off(id, by));
    }

    /// From now on it cannot give a server its keys with the start.
    pub fn take_no_keys(&self) {
        self.with(|cloud| cloud.takes_no_keys = true);
    }

    /// The next call of `on` runs into `trouble`. Several on one operation happen one after another.
    pub fn make_trouble(&self, on: Operation, trouble: Trouble) {
        self.with(|cloud| cloud.troubles.push((on, trouble)));
    }

    /// Nothing that was to go wrong does so any more.
    pub fn forget_troubles(&self) {
        self.with(|cloud| cloud.troubles.clear());
    }

    /// How many troubles still wait for such a call.
    pub fn waiting(&self, on: Operation) -> usize {
        self.with(|cloud| cloud.troubles.iter().filter(|(one, _)| *one == on).count())
    }

    pub fn pass_time(&self, time: SignedDuration) {
        self.with(|cloud| {
            cloud.now += time;
            cloud.age_files();
        });
    }

    /// Deletions that hung go through now.
    pub fn finish_deletions(&self) {
        self.with(Cloud::finish_deletions);
        self.with(Cloud::finish_kept_deletions);
    }

    /// Somebody switches off the timer inside the server, so nothing ends it any more.
    pub fn break_timer(&self, id: &str) {
        self.with(|cloud| cloud.break_timer(id));
    }

    /// Somebody ends the server in the provider's own console.
    pub fn end_in_console(&self, id: &str) {
        self.with(|cloud| cloud.end_in_console(id));
    }

    /// Somebody takes the tag off the server.
    pub fn take_tag(&self, id: &str) {
        self.with(|cloud| cloud.take_tag(id));
    }

    /// When a server ends by itself, whoever started it.
    pub fn end_of(&self, id: &str) -> Option<Timestamp> {
        self.with(|cloud| cloud.end_of(id))
    }

    /// The login now opens another account, which holds none of the servers.
    pub fn switch_account(&self, id: &str) {
        self.with(|cloud| cloud.account_id = id.to_owned());
    }

    /// Somebody ends the server and starts another with the same name and the same tag.
    pub fn replace(&self, id: &str) -> String {
        self.with(|cloud| cloud.replace(id))
    }

    /// Somebody starts a server of their own and copies the tag of this one onto it.
    pub fn copy_tag(&self, id: &str) -> String {
        self.with(|cloud| cloud.copy_tag(id))
    }

    /// From now on a server that ends by itself leaves its disk, and the disk goes on billing.
    pub fn let_disks_stay(&self) {
        self.with(|cloud| cloud.disks_stay = true);
    }

    /// From now on its offers say what a disk that stays costs in an hour.
    pub fn tell_what_stays(&self) {
        self.with(|cloud| cloud.tells_after_end = true);
    }

    /// From now on it rents each type also as Spot, for a third of its price.
    pub fn rent_spot(&self) {
        self.with(|cloud| cloud.spot.is_rented = true);
    }

    /// From now on nobody gets a Spot server, or again when `is_over`.
    pub fn run_out_of_spot(&self, is_over: bool) {
        self.with(|cloud| cloud.spot.has_none_left = !is_over);
    }

    /// It takes the server back at once, and its disk goes with it unless disks stay.
    pub fn take_back(&self, id: &str) {
        self.with(|cloud| cloud.take_back(id));
    }

    /// From now on it holds only such ends, as some real clouds do, and refuses every other one.
    pub fn hold_only(&self, ends: HeldEnds) {
        self.with(|cloud| cloud.held_ends = Some(ends));
    }

    /// From now on it rents more than the one type, and the cheapest of them says nothing about itself.
    pub fn rent_more_types(&self) {
        self.with(|cloud| cloud.rents_more = true);
    }

    /// From now on it also has Spot prices, single hosts that are let for a while, and a second region.
    pub fn go_wide(&self) {
        self.with(|cloud| cloud.is_wide = true);
    }

    /// From now on it says the least that a start costs, and what a GiB to the internet does.
    pub fn costs_beside(&self, least: Usd, traffic: Usd) {
        self.with(|cloud| cloud.beside = Some((least, traffic)));
    }

    /// From now on the servers show a disk of this many GiB. A copy of it is as large, and so is what a server from it
    /// needs.
    pub fn keeps_disks_of(&self, gib: u32) {
        self.with(|cloud| cloud.kept_gib = Some(gib));
    }

    /// From now on it says how large a copy is, and nothing of the disk of a server.
    pub fn hides_disks(&self) {
        self.with(|cloud| cloud.hides_disks = true);
    }

    /// The disk of each server that somebody started, in GiB.
    pub fn disks_of_servers(&self) -> Vec<u32> {
        self.with(|cloud| cloud.disks_of_servers())
    }

    /// Somebody starts a server of their own, without any tag of anyrig.
    pub fn start_by_hand(&self, name: &str) -> String {
        self.with(|cloud| cloud.start_by_other(name, None))
    }

    /// Another computer's anyrig starts a server with this tag.
    pub fn start_elsewhere(&self, name: &str, tag: &RecordId) -> String {
        self.with(|cloud| cloud.start_by_other(name, Some(tag.clone())))
    }

    /// From now on an hour costs twice as much.
    pub fn raise_price(&self) {
        self.with(|cloud| cloud.is_dearer = true);
    }

    /// From now on it keeps a list of its own, as an adapter does whose provider has hundreds of pages. That list
    /// never hears of a price that rose.
    pub fn keep_an_old_list(&self) {
        self.with(|cloud| cloud.has_an_old_list = true);
    }

    /// Somebody attaches a disk of their own to the server.
    pub fn add_disk(&self, id: &str) -> String {
        self.with(|cloud| cloud.add_disk(id))
    }

    /// Everything that still runs and that anyrig started. A test ends by checking this.
    pub fn left(&self) -> Vec<Left> {
        self.with(|cloud| cloud.left())
    }

    /// The IDs of all disks that exist, whoever made them.
    pub fn disks(&self) -> Vec<String> {
        self.with(|cloud| cloud.disks())
    }

    /// What everything anyrig started has cost until now.
    pub fn bill(&self) -> Usd {
        self.with(|cloud| cloud.bill(None).checked_add(cloud.kept_bill(None)))
            .expect("a small sum")
    }

    /// The same for the servers of one project.
    pub fn bill_of(&self, project: &str) -> Usd {
        let of = Some(project);
        self.with(|cloud| cloud.bill(of).checked_add(cloud.kept_bill(of)))
            .expect("a small sum")
    }

    /// From now on it says "too many requests" to every call of this number: 2 is every second one, 1 is each
    /// one, and 0 is none.
    pub fn be_crowded(&self, every: usize) {
        self.count();
        self.with(|cloud| cloud.crowd = every);
    }

    /// From now on it counts what it is asked.
    pub fn count(&self) {
        self.with(|cloud| cloud.calls = Some(cloud.calls.take().unwrap_or_default()));
    }

    /// From now on it says nothing about whether this server is gone, or says it again.
    pub fn keep_quiet_about(&self, id: &str, is_quiet: bool) {
        self.with(|cloud| {
            cloud.quiet.retain(|one| one != id);
            if is_quiet {
                cloud.quiet.push(id.to_owned());
            }
        });
    }

    /// How often it was asked this since then.
    pub fn calls(&self, on: Operation) -> usize {
        self.with(|cloud| {
            let calls = cloud.calls.as_ref();
            calls.and_then(|calls| calls.get(&on)).copied().unwrap_or(0)
        })
    }

    /// How often anyrig asked for a start.
    pub fn starts(&self) -> usize {
        self.with(|cloud| cloud.starts)
    }
}

#[async_trait]
impl Clock for Fake {
    /// Once the folder of the cloud is gone, the computer's own time. It only reads, because the folder may go at
    /// any moment.
    fn now(&self) -> Timestamp {
        let lock = Lock::wait(&self.file.with_extension("lock"));
        let bytes = lock.and_then(|_lock| files::read_private(&self.file));
        let cloud = bytes.ok().flatten().map(|bytes| {
            let cloud: Cloud = serde_json::from_slice(&bytes).expect("the fake cloud is JSON");
            cloud.now
        });
        cloud.unwrap_or_else(Timestamp::now)
    }

    async fn sleep(&self, time: SignedDuration) {
        self.pass_time(time);
    }
}
