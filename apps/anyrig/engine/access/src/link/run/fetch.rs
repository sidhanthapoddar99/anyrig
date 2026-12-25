//! Large output of a script, read there as files and not printed, because what a call prints may go slowly.

use std::time::{Duration, Instant};

use anyrig_provider_contract::{Failure, link::Part};
use tokio::sync::mpsc;

use super::{
    Carried,
    lines::{FILE, Far, Item, Places},
    taken,
};

/// How much is read at once, at most and at least.
const MOST: u64 = 4 * 1024 * 1024;
const LEAST: u64 = 256 * 1024;
/// So often a script hears that somebody still fetches what it printed. It waits four times as long.
const WORD: Duration = Duration::from_secs(30);

/// How much is read at once. A slow line has a minute for each part, so after a failure it is a quarter. When even
/// the least goes wrong, the next call prints instead, which needs nothing but what every call needs.
pub(super) struct Range(u64);

impl Default for Range {
    fn default() -> Self {
        Self(MOST)
    }
}

impl Range {
    pub(super) fn is_open(&self) -> bool {
        self.0 >= LEAST
    }

    fn is_bad(&mut self) {
        self.0 /= 4;
    }

    fn is_good(&mut self) {
        self.0 = (self.0 * 2).min(MOST);
    }
}

impl Carried {
    /// Reads the files that a call has named, one part after another. `places` says afterwards how far it came.
    pub(super) async fn fetch(
        &self,
        files: &[Far],
        range: &mut Range,
        places: &mut Places,
        to: &mpsc::UnboundedSender<Item>,
    ) -> Result<(), String> {
        let mut told = Instant::now();
        for file in files {
            let (which, end) = (file.which, file.place + file.size);
            let name = ["out", "err"][which];
            let path = format!("{}/{name}.{}", self.inbox, file.place / FILE);
            while places[which] < end {
                if told.elapsed() > WORD {
                    // Nothing calls the machine meanwhile, and a step without anybody who follows it ends.
                    let _ = self.put("seen").await;
                    told = Instant::now();
                }
                let from = places[which] % FILE;
                let size = (end - places[which]).min(range.0);
                let read = self.over.link.read(&path, from..from + size).await;
                let text = match read {
                    Ok(text) if text.len() as u64 == size => text,
                    Ok(_) => {
                        range.is_bad();
                        return Err("a part of what it printed is missing".to_owned());
                    }
                    Err(failure) => {
                        range.is_bad();
                        return Err(failure.message);
                    }
                };
                places[which] += size;
                range.is_good();
                let _ = to.send(Item::Text(which, text));
                // One part at a time waits here in memory.
                taken(to).await;
            }
        }
        Ok(())
    }

    /// Leaves a word for the machine beside the files of this script.
    pub(super) async fn put(&self, name: &str) -> Result<(), Failure> {
        let path = format!("{}/{name}", self.inbox);
        self.over
            .link
            .put(&path, Part::Whole, name.as_bytes())
            .await
    }
}
