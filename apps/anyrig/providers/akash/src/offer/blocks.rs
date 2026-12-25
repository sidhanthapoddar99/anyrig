//! The clock of the network. It counts in blocks, and money goes by them.

use std::path::Path;

use anyrig_base::files;
use anyrig_provider_contract::{Failure, FailureKind};
use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};

use crate::{
    console::{
        call::Caller,
        paths,
        refused::{Refused, unreadable},
    },
    offer::price::BLOCKS_AN_HOUR_AT_MOST,
};

/// Over so many blocks the speed is measured. It is about a week.
const SPAN: u64 = 100_000;
/// The Console says the height of the network at once, and knows a block itself only after it has read it in. So
/// the newest one that is measured with is about an hour old.
const BEHIND: u64 = 600;
/// The speed changes slowly, so it is measured once a day.
const KEPT: SignedDuration = SignedDuration::from_hours(24);
const FILE: &str = "akash-blocks.json";

#[derive(Deserialize)]
struct Block {
    height: u64,
    datetime: Timestamp,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Chain {
    latest_block_height: u64,
}

/// Two blocks that the Console knows, and when they were made. All of it is public.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub(crate) struct Pace {
    asked_at: Timestamp,
    first: (u64, Timestamp),
    pub(crate) last: (u64, Timestamp),
}

impl Pace {
    /// Whether an hour can hold more blocks than anyrig counts with.
    fn is_too_fast(&self) -> bool {
        let blocks = u128::from(self.last.0.saturating_sub(self.first.0));
        let millis = self.last.1.duration_since(self.first.1).as_millis();
        let most = u128::try_from(millis).unwrap_or(0) * u128::from(BLOCKS_AN_HOUR_AT_MOST);
        blocks * 3_600_000 > most
    }
}

impl Caller {
    /// When a block was made. `None` while the Console does not know it, as for a very new one.
    pub(crate) async fn block(&self, height: u64) -> Result<Option<Timestamp>, Refused> {
        match self.ask_openly::<Block>(&paths::block(height), None).await {
            Ok(block) if block.height == height => Ok(Some(block.datetime)),
            Ok(_) => Err(unreadable("a block", "it is about another one").into()),
            Err(why) if why.status == Some(404) => Ok(None),
            Err(why) => Err(why),
        }
    }

    /// The same where another answer can take its place.
    pub(crate) async fn block_time(&self, height: &str) -> Option<Timestamp> {
        let height = height.parse().ok().filter(|height| *height > 0)?;
        self.block(height).await.ok().flatten()
    }

    pub(crate) async fn pace(&self) -> Result<Pace, Refused> {
        let chain: Chain = self.ask_openly(paths::CHAIN, None).await?;
        let latest = chain.latest_block_height;
        let first = latest.checked_sub(BEHIND + SPAN);
        let Some(first) = first.filter(|first| *first > 0) else {
            let why = format!("its latest block is {latest}");
            return Err(unreadable(paths::CHAIN, why).into());
        };
        let last = first + SPAN;
        let (Some(from), Some(until)) = tokio::try_join!(self.block(first), self.block(last))?
        else {
            return Err(Failure::new(
                FailureKind::Unreachable,
                "Akash's Console is more than an hour behind the network, so it cannot say when the last \
                 blocks were made",
            )
            .with_fix("Try again in an hour")
            .into());
        };
        Ok(Pace {
            asked_at: self.clock.now(),
            first: (first, from),
            last: (last, until),
        })
    }

    /// Refuses while the network is faster than anyrig counts with, because a price for an hour would then be
    /// too low and no cap would hold.
    pub(crate) async fn blocks_are_slow_enough(&self, folder: &Path) -> Result<(), Failure> {
        let (file, now) = (folder.join(FILE), self.clock.now());
        let kept = files::read_private(&file).ok().flatten();
        let kept: Option<Pace> = kept.and_then(|text| serde_json::from_slice(&text).ok());
        let is_fresh = |pace: &Pace| pace.asked_at <= now && now < pace.asked_at + KEPT;
        let pace = match kept.filter(is_fresh) {
            Some(pace) => pace,
            None => {
                let pace = self.pace().await?;
                // Without the file the next start asks again, and nothing else is lost.
                if files::private_folder(folder).is_ok()
                    && let Ok(text) = serde_json::to_vec(&pace)
                {
                    let _ = files::write_private(&file, &text);
                }
                pace
            }
        };
        if pace.is_too_fast() {
            return Err(Failure::new(
                FailureKind::NotSetUp,
                "Akash's blocks come faster than this version of anyrig counts with, so a server would \
                 cost more than it shows",
            )
            .with_fix("Update anyrig: anyrig update"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_faster_network_is_noticed() {
        let pace = |blocks: u64, hours: i64| {
            let first: Timestamp = "2026-12-01T00:00:00Z".parse().expect("a time");
            let last = first + SignedDuration::from_hours(hours);
            Pace {
                asked_at: last,
                first: (1, first),
                last: (1 + blocks, last),
            }
        };
        assert!(!pace(6_180, 10).is_too_fast());
        assert!(!pace(6_600, 10).is_too_fast());
        assert!(pace(6_601, 10).is_too_fast());
        // No time at all between two blocks is no answer that a price may rest on.
        assert!(pace(1, 0).is_too_fast());
    }
}
