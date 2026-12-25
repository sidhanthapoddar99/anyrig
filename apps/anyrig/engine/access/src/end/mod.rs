//! The end of a server that has to end itself: a systemd timer on it, for one moment. The first boot sets it
//! before ssh answers, and from then on it is read and moved over ssh. The server's half is `end.sh`. A
//! machine without ssh has a small program of its own for this, see `link/end.rs`.
//!
//! Only what systemd itself says about the timer counts as a proof, and never what was sent there. A container
//! has no systemd, and what holds there stands in `container.rs`.

mod boot;
mod container;
mod look;

use anyrig_base::clock::Clock;
use anyrig_types::cause::{Cause, Refusal};
use jiff::Timestamp;

pub use boot::boot;
pub use container::container_boot;
use look::Look;

use crate::{Access, Way};

const SCRIPT: &str = include_str!("end.sh");

impl Access {
    /// When the server turns itself off. It has to hold exactly one timer, whole and waiting, and its clock has
    /// to be right. Anything else is a refusal that says what is wrong.
    pub async fn own_end(&self, clock: &dyn Clock) -> Result<Timestamp, Refusal> {
        if let Way::Link(over) = &self.way {
            return over.own_end(clock).await;
        }
        let from = clock.now();
        let look = self.look_at_end().await?;
        look.end(from, clock.now()).map_err(not_proved)
    }

    /// The same for a server whose end may just have been moved halfway. Of two timers the earlier one holds,
    /// so that one stays and the other is taken away.
    pub async fn settle_own_end(&self, clock: &dyn Clock) -> Result<Timestamp, Refusal> {
        // Over a link the end stands in one file that is replaced as a whole, so there is no halfway.
        if let Way::Link(over) = &self.way {
            return over.own_end(clock).await;
        }
        let from = clock.now();
        let look = self.look_at_end().await?;
        let end = look.end(from, clock.now());
        let Some(first) = look.first().filter(|_| end.is_err() && look.is_halfway()) else {
            return end.map_err(not_proved);
        };
        self.end_step(&["only", &first.to_string()]).await?;
        self.own_end(clock).await
    }

    /// Gives the server a later end. Until systemd holds that one, the timer from before stays. Whether it was
    /// moved is for [`Access::own_end`] to say.
    pub async fn move_own_end(&self, end: Timestamp) -> Result<(), Refusal> {
        if let Way::Link(over) = &self.way {
            return over.move_end(end).await;
        }
        let [second, words] = moment(end);
        self.end_step(&["move", &second, &words]).await.map(drop)
    }

    /// Moves the end to a place that no copy of the disk takes along, and writes everything in memory to the disk.
    /// The server has an end at every moment. [`Access::show_own_end`] puts it back.
    pub async fn hide_own_end(&self, end: Timestamp) -> Result<(), Refusal> {
        let [second, words] = moment(end);
        self.end_step(&["hide", &second, &words]).await.map(drop)
    }

    /// Puts the end back onto the disk. It changes nothing on a server whose end was never hidden.
    pub async fn show_own_end(&self, end: Timestamp) -> Result<(), Refusal> {
        let [second, words] = moment(end);
        self.end_step(&["show", &second, &words]).await.map(drop)
    }

    /// Writes everything that the system still holds in memory to the disk.
    pub async fn write_disk(&self) -> Result<(), Refusal> {
        self.end_step(&["sync"]).await.map(drop)
    }

    async fn look_at_end(&self) -> Result<Look, Refusal> {
        let said = self.end_step(&["look"]).await?;
        Look::read(&said).ok_or_else(|| not_proved("what it says about its timer cannot be read"))
    }

    async fn end_step(&self, words: &[&str]) -> Result<String, Refusal> {
        self.root_step(SCRIPT, words)
            .await?
            .map_err(|why| not_proved(format!("setting or reading its timer failed: {why}")))
    }
}

/// A moment as the script takes it: in seconds, and in words. What is less than a second is left out, so the
/// server never ends too late.
fn moment(end: Timestamp) -> [String; 2] {
    let words = end.strftime("%Y-%m-%d %H:%M:%S").to_string();
    [end.as_second().to_string(), words]
}

pub(crate) fn not_proved(why: impl std::fmt::Display) -> Refusal {
    Refusal::new(
        Cause::EndNotProved,
        format!("The server does not prove that it ends by itself: {why}"),
        "Try again. If it stays, report it",
    )
}
