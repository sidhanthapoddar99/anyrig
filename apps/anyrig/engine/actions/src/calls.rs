//! How close the accounts are to the calls that their providers allow. It reads what anyrig counted itself and asks
//! nobody.

use anyrig_base::{
    budget::{self, Used},
    clock::Clock,
    home::Home,
    pace::Pace,
};
use anyrig_types::words::span;
use jiff::{SignedDuration, Timestamp};
use schemars::JsonSchema;
use serde::Serialize;

/// One limit on the calls of a login, as the provider publishes it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Called {
    pub provider: String,
    /// The name of the login in the provider's own config.
    pub profile: String,
    pub region: String,
    /// Which calls it counts.
    pub name: String,
    /// The calls of every anyrig on this computer in the last minute. Those of other programs are not in it.
    pub last_minute: u32,
    /// How many calls the provider allows at once.
    pub at_once: u32,
    /// How many more it allows each minute.
    pub each_minute: u32,
    /// Until when anyrig holds back whoever only looks. A server's end never waits.
    #[schemars(with = "Option<String>")]
    pub holds_until: Option<Timestamp>,
    /// When the provider last said that there were too many.
    #[schemars(with = "Option<String>")]
    pub refused_at: Option<Timestamp>,
    /// How it stands, in words.
    pub says: String,
}

/// Everything that was counted here, by provider and login.
pub fn read(home: &Home, clock: &dyn Clock) -> Vec<Called> {
    let now = clock.now();
    let all = budget::used(home.root(), clock).into_iter();
    all.map(|used| Called::of(home, used, now)).collect()
}

impl Called {
    /// Such as "searches in us-east-1: 12 in the last minute, 600 a minute are allowed. There is room".
    pub fn in_words(&self) -> String {
        format!(
            "{} in {}: {} in the last minute, {} a minute are allowed. {}",
            self.name, self.region, self.last_minute, self.each_minute, self.says
        )
    }

    fn of(home: &Home, used: Used, now: Timestamp) -> Self {
        // A pause that the provider asked for holds for all calls of the login.
        let rest = Pace::of(home, &used.provider, &used.profile).rest();
        let rest = SignedDuration::try_from(rest).unwrap_or(SignedDuration::ZERO);
        let paused = (!rest.is_zero()).then(|| now + rest);
        let holds_until = used.looks_wait_until.max(paused);
        let refused = used.refused_at.map(|at| {
            let ago = span(now.duration_since(at));
            format!("The provider said {ago} ago that there were too many")
        });
        let says = match (holds_until, refused) {
            (Some(until), refused) => {
                let why = refused.map(|why| format!(". {why}")).unwrap_or_default();
                {
                    let left = span(until.duration_since(now));
                    format!("looking around waits for {left} more{why}")
                }
            }
            (None, Some(refused)) => format!("there is room again. {refused}"),
            (None, None) => "there is room".to_owned(),
        };
        Self {
            provider: used.provider,
            profile: used.profile,
            region: used.region,
            name: used.bucket,
            last_minute: used.last_minute,
            at_once: used.size,
            each_minute: used.per_minute,
            holds_until,
            refused_at: used.refused_at,
            says,
        }
    }
}
