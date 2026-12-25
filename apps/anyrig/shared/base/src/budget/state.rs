//! What is left in one bucket, as it stands in its file.

use std::{path::Path, time::Duration};

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::Purpose;
use crate::files;

/// One call, in the parts that are counted. A small bucket gets back less than a call at a time.
const CALL: i64 = 1000;
const MINUTE: i64 = 60_000;
/// What was used is kept for steps of this long, so that a file never grows with the calls.
const STEP: i64 = 5_000;

/// A limit as the provider publishes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bucket {
    /// What it counts, in the provider's own words where it has some.
    pub name: &'static str,
    /// How many calls it holds.
    pub size: u32,
    /// How many come back in a minute.
    pub per_minute: u32,
}

impl Bucket {
    /// As most providers write it: so many at once, and so many more each second.
    pub const fn each_second(name: &'static str, size: u32, per_second: u32) -> Self {
        Self {
            name,
            size,
            per_minute: per_second * 60,
        }
    }
}

/// How a bucket stands, for a person who looks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Used {
    pub provider: String,
    pub profile: String,
    pub region: String,
    pub bucket: String,
    /// What the provider allows, as it publishes it.
    pub size: u32,
    pub per_minute: u32,
    /// The calls of the last minute, by every program of this home.
    pub last_minute: u32,
    /// Until when a look waits. `None` when none has to.
    pub looks_wait_until: Option<Timestamp>,
    /// When the provider last said that there were too many.
    pub refused_at: Option<Timestamp>,
}

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct State {
    /// The provider, the login, the region and the bucket.
    whose: [String; 4],
    size: u32,
    per_minute: u32,
    /// In thousandths of a call. Below zero when ends took more than there was.
    left: i64,
    /// When that was so, in milliseconds since 1970.
    at: i64,
    /// Which step of time, and how many calls were made in it.
    steps: Vec<(i64, u32)>,
    refused_at: Option<i64>,
}

impl State {
    pub(super) fn full(whose: [String; 4], bucket: &Bucket, now: i64) -> Self {
        let mut state = Self {
            whose,
            size: bucket.size,
            per_minute: bucket.per_minute,
            left: 0,
            at: now,
            steps: Vec::new(),
            refused_at: None,
        };
        state.left = state.share();
        state
    }

    /// `None` for one that cannot be read. It then counts as full, because it is only a plan.
    pub(super) fn read(path: &Path) -> Option<Self> {
        let bytes = files::read_private(path).ok()??;
        serde_json::from_slice(&bytes).ok()
    }

    /// Without a file the next call counts anew, and nothing else is lost.
    pub(super) fn write(&self, path: &Path) {
        if let Ok(bytes) = serde_json::to_vec(self) {
            let _ = files::write_private(path, &bytes);
        }
    }

    /// Whether it is this bucket as this version of anyrig knows it.
    pub(super) fn is(&self, whose: &[String; 4], bucket: &Bucket) -> bool {
        self.whose == *whose && (self.size, self.per_minute) == (bucket.size, bucket.per_minute)
    }

    /// The most that anyrig ever has of it: half, but one call at least, because it could make none otherwise.
    fn share(&self) -> i64 {
        (i64::from(self.size) * CALL / 2).max(CALL)
    }

    /// How much comes back in a minute, with the same half.
    fn back(&self) -> i64 {
        (i64::from(self.per_minute) * CALL / 2).max(1)
    }

    /// What came back until now. A clock that was set back brings nothing, and the count goes on from there.
    fn fill(&mut self, now: i64) {
        let passed = now.saturating_sub(self.at).max(0);
        let back = passed.saturating_mul(self.back()) / MINUTE;
        // Too short a time for a thousandth of a call goes on counting, or many quick questions would lose it all.
        if back > 0 || now < self.at {
            self.at = now;
        }
        self.left = self.left.saturating_add(back).min(self.share());
        let newest = now / STEP;
        self.steps
            .retain(|(step, _)| *step <= newest && *step > newest - MINUTE / STEP);
    }

    /// How much there has to be for this many calls with this purpose. A start or a look that asks for more than
    /// there ever is waits for the whole share, because it would wait for ever otherwise.
    fn needs(&self, count: u32, purpose: Purpose) -> i64 {
        let kept = self.share() * purpose.leaves() / 4;
        (kept + i64::from(count) * CALL).min(self.share())
    }

    /// How long it takes until there is as much as that.
    fn until(&self, needs: i64) -> Duration {
        let missing = (needs - self.left).max(0).saturating_mul(MINUTE);
        let back = self.back().unsigned_abs();
        Duration::from_millis(missing.unsigned_abs().div_ceil(back))
    }

    pub(super) fn take(&mut self, now: i64, count: u32, purpose: Purpose) -> Duration {
        self.fill(now);
        if purpose != Purpose::End {
            let wait = self.until(self.needs(count, purpose));
            if !wait.is_zero() {
                return wait;
            }
        }
        // Many ends leave a debt, so that others wait. It never becomes one that takes longer than a full bucket.
        self.left = (self.left - i64::from(count) * CALL).max(-self.share());
        let step = now / STEP;
        match self.steps.last_mut() {
            Some((last, calls)) if *last == step => *calls = calls.saturating_add(count),
            _ => self.steps.push((step, count)),
        }
        Duration::ZERO
    }

    pub(super) fn told_left(&mut self, now: i64, left: u32) {
        self.fill(now);
        self.left = self.left.min(i64::from(left) * CALL);
    }

    pub(super) fn told_too_many(&mut self, now: i64) {
        self.fill(now);
        self.left = self.left.min(0);
        self.refused_at = Some(now);
    }

    pub(super) fn used(mut self, now: i64) -> Used {
        self.fill(now);
        let wait = self.until(self.needs(1, Purpose::Look));
        let at = |millis: i64| Timestamp::from_millisecond(millis).ok();
        let ends = now.saturating_add(i64::try_from(wait.as_millis()).unwrap_or(i64::MAX));
        let last_minute = self
            .steps
            .iter()
            .fold(0_u32, |sum, (_, calls)| sum.saturating_add(*calls));
        let [provider, profile, region, bucket] = self.whose;
        Used {
            provider,
            profile,
            region,
            bucket,
            size: self.size,
            per_minute: self.per_minute,
            last_minute,
            looks_wait_until: (!wait.is_zero()).then(|| at(ends)).flatten(),
            refused_at: self.refused_at.and_then(at),
        }
    }
}
