//! Good manners towards one provider, in one place for everybody who sends it a request.
//!
//! A request is counted before it goes out, so that the calls of this home stay below what the provider allows. A
//! refusal because there were too many tells both that count and every other program, so that all of them slow down.
//! Whoever repeats requests by itself comes here for each one that it really sends.

use std::time::Duration;

use crate::{
    budget::{Bucket, Budget},
    clock::Clock,
    home::Home,
    pace::Pace,
};

/// The region of a limit that a provider counts for a whole account.
pub const EVERYWHERE: &str = "all regions";

/// The manners that every program of this home has towards one login of one provider. The default ones count nothing
/// and tell nobody, for a test that is about something else.
#[derive(Clone, Debug, Default)]
pub struct Manners(Option<(Budget, Pace)>);

impl Manners {
    pub fn of(home: &Home, provider: &str, profile: &str) -> Self {
        Self(Some((
            Budget::of(home.root(), provider, profile),
            Pace::of(home, provider, profile),
        )))
    }

    /// Counts one request that goes out now, and waits before that as long as its purpose has to. One that a
    /// server's end needs is only counted. Without a bucket nobody knows a limit, and nothing is counted.
    pub async fn before(&self, clock: &dyn Clock, region: &str, bucket: Option<&Bucket>) {
        if let (Some((calls, _)), Some(bucket)) = (&self.0, bucket) {
            calls.spend(clock, region, bucket, 1).await;
        }
    }

    /// The provider refused a request because there were too many.
    pub async fn refused(&self, clock: &dyn Clock, region: &str, bucket: Option<&Bucket>) {
        self.slow_down();
        if let (Some((calls, _)), Some(bucket)) = (&self.0, bucket) {
            calls.told_too_many(clock, region, bucket).await;
        }
    }

    /// Tells every program of this home that there were too many, and nothing about which request it was.
    pub fn slow_down(&self) {
        if let Some((_, pace)) = &self.0 {
            pace.told();
        }
    }

    /// How long nobody should look around there any more.
    pub fn rest(&self) -> Duration {
        self.0
            .as_ref()
            .map_or(Duration::ZERO, |(_, pace)| pace.rest())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{budget, clock::SystemClock};

    #[tokio::test]
    async fn a_refusal_tells_the_count_and_everybody_else() {
        let dir = tempfile::tempdir().expect("a folder");
        let home = Home::at(&dir.path().join("home")).expect("a home");
        let (one, two) = (Manners::of(&home, "a", "x"), Manners::of(&home, "a", "x"));
        let bucket = Bucket::each_second("reads", 100, 1);
        one.before(&SystemClock, "here", None).await;
        assert!(budget::used(home.root(), &SystemClock).is_empty());
        one.before(&SystemClock, "here", Some(&bucket)).await;
        let used = || budget::used(home.root(), &SystemClock).remove(0);
        assert_eq!((used().last_minute, used().refused_at), (1, None));
        assert!(two.rest().is_zero());

        one.refused(&SystemClock, "here", Some(&bucket)).await;
        assert!(used().refused_at.is_some());
        assert!(!two.rest().is_zero());
    }
}
