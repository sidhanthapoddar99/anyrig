//! What is remembered between two runs. The caller keeps it wherever it keeps its other settings.

use semver::Version;
use serde::{Deserialize, Serialize};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The time between two quiet looks for a newer release.
const BETWEEN_LOOKS: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    /// The version a person chose to stay at. Only the person takes it away, by setting it to `None`.
    pub pinned: Option<Version>,
    /// When the last look ended, in seconds since 1970.
    pub looked_at: Option<u64>,
    /// The newest release the last look found.
    pub newest: Option<Version>,
}

impl State {
    /// Whether a quiet look is due: at most one a day, and none while a version is pinned.
    pub fn look_is_due(&self, now: SystemTime) -> bool {
        if self.pinned.is_some() {
            return false;
        }
        let Some(last) = self.looked_at else {
            return true;
        };
        // A time in the future comes from a clock that was wrong, so it does not count.
        now.duration_since(UNIX_EPOCH + Duration::from_secs(last))
            .map_or(true, |since| since >= BETWEEN_LOOKS)
    }

    /// Writes down that a look ended now, and what it found. A look that failed counts too, so a
    /// computer without a network is not asked again on every command. It keeps what an earlier look
    /// found.
    pub fn looked(&mut self, now: SystemTime, found: Option<Version>) {
        self.looked_at = now.duration_since(UNIX_EPOCH).ok().map(|at| at.as_secs());
        if found.is_some() {
            self.newest = found;
        }
    }

    /// The newer release to tell a person about, if there is one. None while a version is pinned.
    pub fn newer_than(&self, current: &Version) -> Option<&Version> {
        match self.pinned {
            Some(_) => None,
            None => self.newest.as_ref().filter(|newest| *newest > current),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(seconds: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(seconds)
    }

    #[test]
    fn a_look_is_due_once_a_day_and_never_while_pinned() {
        const DAY: u64 = 24 * 60 * 60;
        let mut state = State::default();
        assert!(state.look_is_due(at(DAY)), "never looked");
        state.looked(at(DAY), None);
        assert!(!state.look_is_due(at(DAY + 1)), "a failed look counts");
        assert!(!state.look_is_due(at(2 * DAY - 1)));
        assert!(state.look_is_due(at(2 * DAY)));
        assert!(state.look_is_due(at(DAY - 1)), "the clock went back");
        state.pinned = Some(Version::new(0, 1, 0));
        assert!(!state.look_is_due(at(9 * DAY)));
    }

    #[test]
    fn a_newer_release_is_told_once_seen_and_not_while_pinned() {
        let current = Version::new(0, 1, 0);
        let mut state = State::default();
        assert_eq!(state.newer_than(&current), None);
        state.looked(at(1), Some(Version::new(0, 2, 0)));
        state.looked(at(2), None);
        assert_eq!(state.newer_than(&current), Some(&Version::new(0, 2, 0)));
        assert_eq!(state.newer_than(&Version::new(0, 2, 0)), None);
        state.pinned = Some(current.clone());
        assert_eq!(state.newer_than(&current), None);
    }

    #[test]
    fn a_state_with_a_missing_key_still_reads() {
        let state: State = serde_json::from_str(r#"{"pinned": "0.1.0"}"#).expect("a state");
        assert_eq!(state.pinned, Some(Version::new(0, 1, 0)));
        let text = serde_json::to_string(&state).expect("text");
        assert_eq!(
            serde_json::from_str::<State>(&text).expect("a state"),
            state
        );
    }
}
