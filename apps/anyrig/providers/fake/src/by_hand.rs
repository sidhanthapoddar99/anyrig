//! What a test does to the kept things of the fake cloud, and what it asks about them.

use std::{collections::BTreeMap, fs, path::PathBuf};

use anyrig_base::files;

use crate::{Fake, cloud::ages::Age};

impl Fake {
    /// The buckets, snapshots and images that anyrig made and that are not gone. A test ends by checking this.
    pub fn kept_left(&self) -> Vec<String> {
        self.with(|cloud| cloud.kept_left())
    }

    /// How many copies in pieces were neither finished nor dropped, and so go on billing.
    pub fn open_pieces(&self) -> usize {
        self.with(|cloud| cloud.open_pieces())
    }

    /// The server has no docker from now on.
    pub fn take_docker(&self, id: &str) {
        let folder = self.with(|cloud| cloud.door_of(id).map(|door| door.folder().to_owned()));
        let folder = folder.expect("the server has a door");
        fs::write(folder.join("root/no-docker"), "").expect("written");
    }

    /// Everything that the server's disk holds, to look there for what must not be on it.
    pub fn server_folder(&self, id: &str) -> Option<PathBuf> {
        self.with(|cloud| cloud.door_of(id).map(|door| door.folder().to_owned()))
    }

    /// From now on it cannot hold an address to a size and a hash, as some real providers.
    pub fn hold_no_address(&self) {
        self.with(|cloud| cloud.holds_none = true);
    }

    /// Somebody puts a file into a bucket, past anyrig.
    pub fn put_by_hand(&self, bucket: &str, key: &str, text: &str) {
        let content = self.with(|cloud| cloud.put_by_hand(bucket, key, text.len() as u64));
        files::private_folder(&self.contents()).expect("a folder for the contents");
        fs::write(self.contents().join(content), text).expect("written");
    }

    /// The same for a file of so many bytes, which takes no room on this computer.
    pub fn put_large_by_hand(&self, bucket: &str, key: &str, bytes: u64) {
        let content = self.with(|cloud| cloud.put_by_hand(bucket, key, bytes));
        files::private_folder(&self.contents()).expect("a folder for the contents");
        let file = fs::File::create(self.contents().join(content)).expect("created");
        file.set_len(bytes).expect("longer");
    }

    /// Somebody deletes a file of a bucket, past anyrig.
    pub fn delete_file(&self, bucket: &str, key: &str) {
        self.with(|cloud| cloud.delete_object(bucket, key))
            .expect("the bucket is there");
    }

    /// What lies in a bucket: each file by its name.
    pub fn files_in(&self, bucket: &str) -> BTreeMap<String, Vec<u8>> {
        let all = self.with(|cloud| cloud.contents_of(bucket)).into_iter();
        all.map(|(key, content)| {
            let bytes = fs::read(self.contents().join(content)).expect("its content");
            (key, bytes)
        })
        .collect()
    }

    /// The lists of the account do not show a kept thing any more, and it is still there.
    pub fn hide_kept(&self, id: &str) {
        self.with(|cloud| cloud.hide_kept(id));
    }

    /// Somebody opens a kept thing to everybody.
    pub fn open_to_all(&self, id: &str) {
        self.with(|cloud| cloud.open_to_all(id));
    }

    /// Somebody writes a rule by which the cloud deletes files of this bucket by their age. One without a name is as an
    /// older anyrig wrote it.
    pub fn adds_age_rule(&self, bucket: &str, name: Option<&str>, prefix: &str, days: u32) {
        let age = Age {
            prefix: prefix.to_owned(),
            days,
            name: name.map(str::to_owned),
        };
        self.with(|cloud| cloud.add_age(bucket, age));
    }

    /// The rules by which files of this bucket go by their age: the prefix of each, and its days.
    pub fn age_rules(&self, bucket: &str) -> Vec<(String, u32)> {
        self.with(|cloud| cloud.ages(bucket))
    }

    /// Somebody makes something of their own and copies the tag of this kept thing onto it.
    pub fn copy_kept_tag(&self, id: &str) -> String {
        self.with(|cloud| cloud.copy_kept_tag(id))
    }

    /// Somebody deletes a kept thing in the provider's own console.
    pub fn delete_in_console(&self, id: &str) {
        self.with(|cloud| cloud.delete_stored(id, None))
            .expect("it can be deleted");
    }
}
