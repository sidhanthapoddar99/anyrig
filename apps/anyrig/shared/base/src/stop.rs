//! Being asked to stop, once or more often, from any thread and at any moment.

use tokio::sync::watch;

#[derive(Debug, Default)]
pub struct Asked {
    times: watch::Sender<u32>,
}

impl Asked {
    /// Asks once more, and says how often it was asked by now.
    pub fn ask(&self) -> u32 {
        let mut now = 0;
        self.times.send_modify(|times| {
            *times = times.saturating_add(1);
            now = *times;
        });
        now
    }

    pub fn times(&self) -> u32 {
        *self.times.borrow()
    }

    /// Done once it was asked this often.
    pub async fn reaches(&self, often: u32) {
        // The sender lives in `self`, so waiting never fails.
        let _ = self
            .times
            .subscribe()
            .wait_for(|times| *times >= often)
            .await;
    }
}
