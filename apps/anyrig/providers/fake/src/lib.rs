//! A provider that exists only on this computer. It costs nothing and it fails on command: it loses
//! answers, starts late, starts half, does not finish a deletion, or plays a trick with names and tags.
//!
//! Its whole cloud is one file, so a test can kill anyrig and then ask what the cloud still holds. Its
//! clock moves only when a test moves it, or when anyrig waits.
//!
//! Its servers are this computer: a test answers ssh for them with the system's own `sshd`.

mod cloud;
mod doors;
mod provider;

use std::path::{Path, PathBuf};

use anyrig_base::{clock::Clock, files, lock::Lock};
use anyrig_types::{id::RecordId, money::Usd};
use async_trait::async_trait;
use jiff::{SignedDuration, Timestamp};

use cloud::Cloud;
pub use cloud::{Operation, Trouble};
pub use doors::{Doors, PROMPT};

pub const NAME: &str = "fake";
pub const REGION: &str = "nowhere-1";
/// The one type it rents, and its price for an hour, disk included. It is the type that the help's examples
/// ask for, so that a test can follow them word for word.
pub const TYPE: &str = "t3.small";
pub const PRICE: Usd = Usd::from_micros(360_000);
/// What a disk alone costs for an hour, once its server has ended and left it.
pub const DISK_PRICE: Usd = Usd::from_micros(10_000);

const FILE: &str = "fake-cloud.json";

#[derive(Clone, Debug)]
pub struct Fake {
    file: PathBuf,
}

/// What a test sees when it looks at the cloud from outside.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Left {
    pub id: String,
    pub tag: Option<RecordId>,
    /// When it ends by itself, if anything makes it.
    pub end: Option<Timestamp>,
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
        };
        let _lock = fake.lock();
        if !fake.file.exists() {
            fake.save(&Cloud::new());
        }
        fake
    }

    fn lock(&self) -> Lock {
        Lock::wait(&self.file.with_extension("lock")).expect("the fake cloud's lock")
    }

    fn save(&self, cloud: &Cloud) {
        let text = serde_json::to_vec_pretty(cloud).expect("the fake cloud is JSON");
        files::write_private(&self.file, &text).expect("the fake cloud can be written");
    }

    /// Reads the cloud, lets `act` change it, and writes it back, as one step for every program at once.
    fn with<T>(&self, act: impl FnOnce(&mut Cloud) -> T) -> T {
        let _lock = self.lock();
        let bytes = files::read_private(&self.file)
            .expect("the fake cloud can be read")
            .expect("it exists");
        let mut cloud = serde_json::from_slice(&bytes).expect("the fake cloud is JSON");
        let result = act(&mut cloud);
        cloud.settle();
        self.save(&cloud);
        result
    }

    /// Answers ssh for this cloud's servers, for as long as the result lives. Up to `most` of them can run at
    /// once. Without this no server ever gets an address, so no start succeeds.
    pub fn answer_ssh(&self, most: usize) -> Doors {
        let folder = self.file.with_file_name("fake-doors");
        let doors = Doors::open(&folder, most);
        self.with(|cloud| cloud.doors = doors.all());
        doors
    }

    /// From now on it cannot give a server its keys with the start.
    pub fn take_no_keys(&self) {
        self.with(|cloud| cloud.takes_no_keys = true);
    }

    /// The next call of `on` runs into `trouble`. Several on one operation happen one after another.
    pub fn make_trouble(&self, on: Operation, trouble: Trouble) {
        self.with(|cloud| cloud.troubles.push((on, trouble)));
    }

    pub fn pass_time(&self, time: SignedDuration) {
        self.with(|cloud| cloud.now += time);
    }

    /// Deletions that hung go through now.
    pub fn finish_deletions(&self) {
        self.with(Cloud::finish_deletions);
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

    /// From now on an hour costs twice as much.
    pub fn raise_price(&self) {
        self.with(|cloud| cloud.is_dearer = true);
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
        self.with(|cloud| cloud.bill())
    }

    /// How often anyrig asked for a start.
    pub fn starts(&self) -> usize {
        self.with(|cloud| cloud.starts)
    }
}

#[async_trait]
impl Clock for Fake {
    fn now(&self) -> Timestamp {
        self.with(|cloud| cloud.now)
    }

    async fn sleep(&self, time: SignedDuration) {
        self.pass_time(time);
    }
}
