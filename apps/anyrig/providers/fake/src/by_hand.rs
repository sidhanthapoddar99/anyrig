//! What a test does to the kept things of the fake cloud, and what it asks about them.

use std::path::PathBuf;

use crate::Fake;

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
        std::fs::write(folder.join("root/no-docker"), "").expect("written");
    }

    /// Everything that the server's disk holds, to look there for what must not be on it.
    pub fn server_folder(&self, id: &str) -> Option<PathBuf> {
        self.with(|cloud| cloud.door_of(id).map(|door| door.folder().to_owned()))
    }

    /// Somebody opens the bucket to everybody.
    pub fn open_bucket(&self, id: &str) {
        self.with(|cloud| cloud.open_bucket(id));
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
