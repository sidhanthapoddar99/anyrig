//! The balance of the account. It falls by the clock of the test and by what the sessions use.

use jiff::Timestamp;

pub(crate) struct Units {
    left: f64,
    since: Timestamp,
    /// What Colab goes on counting although no session shows it any more: how many, and units an hour.
    pub(crate) hidden: (usize, f64),
}

impl Units {
    pub(crate) fn new(left: f64, now: Timestamp) -> Self {
        Self {
            left,
            since: now,
            hidden: (0, 0.0),
        }
    }

    /// Takes off what was used since the last time. `rate` is what the sessions used in all that time.
    pub(crate) fn settle(&mut self, now: Timestamp, rate: f64) {
        let hours = now.duration_since(self.since).as_secs_f64().max(0.0) / 3600.0;
        self.left = (self.left - hours * (rate + self.hidden.1)).max(0.0);
        self.since = now;
    }

    pub(crate) fn set(&mut self, left: f64) {
        self.left = left;
    }

    /// The three lines of `colab usage`.
    pub(crate) fn lines(&self, sessions: usize, rate: f64) -> String {
        format!(
            "Current balance: {:.2} compute units\nUsage rate: {:.2}/hr\nActive assignments: {}\n",
            self.left,
            rate + self.hidden.1,
            sessions + self.hidden.0,
        )
    }
}
