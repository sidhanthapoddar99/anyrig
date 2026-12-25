//! What a server was started for when no person asked for that very one: a fleet, a pool or a model.

use jiff::Timestamp;
use schemars::JsonSchema;
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum What {
    Fleet,
    Pool,
    Model,
}

impl What {
    pub const fn word(self) -> &'static str {
        match self {
            Self::Fleet => "fleet",
            Self::Pool => "pool",
            Self::Model => "model",
        }
    }

    pub fn of(word: &str) -> Option<Self> {
        let all = [Self::Fleet, Self::Pool, Self::Model];
        all.into_iter().find(|one| one.word() == word)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct StartedFor {
    pub what: What,
    pub id: String,
    pub name: String,
    /// When its pool gave it to somebody. From then on it is that person's server.
    #[schemars(with = "Option<String>")]
    pub given_at: Option<Timestamp>,
}

impl StartedFor {
    /// Whether it waits in a pool for somebody who needs it. It is not idle then, because waiting is its work.
    pub fn waits(&self) -> bool {
        self.what == What::Pool && self.given_at.is_none()
    }

    /// Such as `fleet bench` or `pool ci, waits`.
    pub fn text(&self) -> String {
        let waits = if self.waits() { ", waits" } else { "" };
        format!("{} {}{waits}", self.what.word(), self.name)
    }
}
