//! Where a server stands, in the words that every face uses.

use anyrig_types::{
    own::{OWN, Reach},
    record::EndedBy,
    server::ServerState,
    started_for::StartedFor,
};
use jiff::{SignedDuration, Timestamp};
use schemars::JsonSchema;
use serde::Serialize;

use crate::view::{RunView, ServerView};

/// What a person should know of a server that no ssh reaches.
pub const NO_SSH: &str = "none. anyrig exec, push and pull work, and a shell does not";

/// Where a server stands, as a person asks for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    /// Its end passed, and nobody says that it is gone.
    PastItsEnd,
    /// Its provider does not show that it runs, so its own end would not come.
    NotRunning,
    /// Asked for, and the provider has not answered.
    Asked,
    /// It is there, and its end is not proved.
    Starting,
    Ending,
    Running,
    Gone,
    /// It is gone, and nobody saw it go after its end.
    GoneUnseen,
    /// It was gone before its end, and nobody here had ended it.
    GoneEarly,
}

impl Standing {
    pub const ALL: [Self; 9] = [
        Self::Running,
        Self::Starting,
        Self::Asked,
        Self::Ending,
        Self::NotRunning,
        Self::PastItsEnd,
        Self::Gone,
        Self::GoneUnseen,
        Self::GoneEarly,
    ];

    pub fn of(server: &ServerView, now: Timestamp) -> Self {
        let past = server.end() <= now;
        match server.state {
            ServerState::Gone if server.is_end_unknown => {
                let is_early = server.gone_at.is_some_and(|gone| gone < server.end());
                if is_early {
                    Self::GoneEarly
                } else {
                    Self::GoneUnseen
                }
            }
            ServerState::Gone => Self::Gone,
            ServerState::Ending => Self::Ending,
            _ if past => Self::PastItsEnd,
            ServerState::Wanted => Self::Asked,
            ServerState::Pending => Self::Starting,
            ServerState::Proved if server.not_running_since.is_some() => Self::NotRunning,
            ServerState::Proved => Self::Running,
        }
    }

    /// The sign and the word. No two are the same, so the colour says nothing new.
    pub const fn word(self) -> &'static str {
        match self {
            Self::PastItsEnd => "▲ past its end",
            Self::NotRunning => "▲ not running",
            Self::Asked => "◌ asked for",
            Self::Starting => "◐ no end proved",
            Self::Ending => "◑ ending",
            Self::Running => "● running",
            Self::Gone => "○ gone",
            Self::GoneUnseen => "○ ended, time not known",
            Self::GoneEarly => "○ gone before its end",
        }
    }

    pub const fn means(self) -> &'static str {
        match self {
            Self::PastItsEnd => {
                "Its end has passed, and the provider has not said that it is gone. It may still cost money."
            }
            Self::NotRunning => {
                "Its provider does not show that it runs, and it can end itself only while it does. Its disk may \
                 cost money."
            }
            Self::Asked => {
                "The provider was asked for it, and what it answered is not known. It may run and cost money."
            }
            Self::Starting => {
                "The provider has it, and it has not proved yet that it ends by itself."
            }
            Self::Ending => {
                "It is being ended. It may still cost money until the provider says that it is gone."
            }
            Self::Running => "It runs, and it proved that it ends by itself.",
            Self::Gone => "The provider says that it is gone.",
            Self::GoneUnseen => {
                "The provider says that it is gone. Nobody saw it end at its time, so its cost is the most that it \
                 can be."
            }
            Self::GoneEarly => {
                "The provider says that it is gone, and it went before its end. Nobody here ended it, so what it did \
                 may not be finished. Nobody saw when it went, so its cost is the most that it can be."
            }
        }
    }
}

/// How one of the person's own servers is, as far as anybody has asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum OwnState {
    Reachable,
    /// It is off, or nothing leads to it from here.
    NotReachable,
    /// Something answers there with another host key than the confirmed one.
    AnotherHostKey,
    LoginRefused,
    /// Nobody has asked it yet.
    NotAsked,
    /// Nobody has confirmed its host key yet, so nothing is sent to it.
    NotConfirmed,
    /// anyrig knows it, and config.toml names it no more.
    NotInTheFile,
}

impl From<Reach> for OwnState {
    fn from(reach: Reach) -> Self {
        match reach {
            Reach::Reachable => Self::Reachable,
            Reach::NotReachable => Self::NotReachable,
            Reach::AnotherHostKey => Self::AnotherHostKey,
            Reach::LoginRefused => Self::LoginRefused,
        }
    }
}

impl OwnState {
    pub const ALL: [Self; 7] = [
        Self::Reachable,
        Self::NotReachable,
        Self::AnotherHostKey,
        Self::LoginRefused,
        Self::NotAsked,
        Self::NotConfirmed,
        Self::NotInTheFile,
    ];

    pub const fn word(self) -> &'static str {
        match self {
            Self::Reachable => "reachable",
            Self::NotReachable => "off or not reachable",
            Self::AnotherHostKey => "another host key",
            Self::LoginRefused => "login refused",
            Self::NotAsked => "not asked yet",
            Self::NotConfirmed => "not confirmed yet",
            Self::NotInTheFile => "not in the config",
        }
    }

    /// The word with its sign, for a terminal.
    pub fn text(self) -> String {
        let sign = match self {
            Self::Reachable => '●',
            Self::NotReachable => '○',
            Self::AnotherHostKey | Self::LoginRefused => '▲',
            Self::NotAsked | Self::NotConfirmed | Self::NotInTheFile => '◌',
        };
        format!("{sign} {}", self.word())
    }

    /// What a person types next, with the server's name. Nothing when all is well.
    pub fn next(self, name: &str) -> Option<String> {
        Some(match self {
            Self::Reachable => return None,
            Self::NotReachable | Self::LoginRefused | Self::NotAsked => {
                format!("anyrig server check {name}")
            }
            Self::AnotherHostKey | Self::NotConfirmed => format!("anyrig server confirm {name}"),
            Self::NotInTheFile => format!("anyrig server forget {name}"),
        })
    }
}

impl RunView {
    /// Whether it was on one of the person's own servers.
    pub fn is_own(&self) -> bool {
        self.provider == OWN
    }

    /// Whether it runs as far as anybody knows. One that lost its connection may, and that is not the same.
    pub const fn is_followed(&self) -> bool {
        self.ended_at.is_none() && !self.may_still_run
    }

    /// Whether nobody saw when it ended, or whether it did.
    fn has_unseen_end(&self) -> bool {
        self.may_still_run || self.ended_by.is_some_and(EndedBy::was_not_seen)
    }

    /// Whether it is over and somebody saw when. Only then can anybody tell how long it ran and what it used.
    pub fn is_end_seen(&self) -> bool {
        self.ended_at.is_some() && EndedBy::is_end_seen(self.exit_code, self.ended_by)
    }

    /// When it ended, in words that a person can trust: the moment, or why there is none.
    pub fn end(&self) -> Result<Timestamp, &'static str> {
        match self.ended_at {
            _ if self.has_unseen_end() => Err("not known"),
            Some(at) => Ok(at),
            None => Err("not yet"),
        }
    }

    /// How long it took, or how long it runs by now. Nothing when nobody saw its end.
    pub fn took(&self, now: Timestamp) -> Option<SignedDuration> {
        let end = self.ended_at.unwrap_or(now);
        (!self.has_unseen_end()).then(|| end.duration_since(self.started_at))
    }

    /// Why it did not end by itself, or why nobody knows how it stands. Nothing for any other run.
    pub const fn why(&self) -> Option<&'static str> {
        if self.may_still_run {
            return Some("nobody follows it any more, and it may still run");
        }
        match self.ended_by {
            Some(EndedBy::Limit) => Some("its limit ended it"),
            Some(EndedBy::Stop) => Some("somebody stopped it"),
            Some(EndedBy::Restart) => Some("the server started again"),
            Some(EndedBy::NotSeen) => Some("it is over, and nobody saw how it ended"),
            None => None,
        }
    }
}

impl ServerView {
    /// The account that pays, or the name of its login when config.toml no longer has it.
    pub fn account_or_profile(&self) -> &str {
        self.account.as_deref().unwrap_or(&self.profile)
    }

    /// The end that is proved, and otherwise the one that money is set aside for.
    pub fn end(&self) -> Timestamp {
        self.proved_end.unwrap_or(self.reserved_end)
    }

    /// Whether it waits in a pool for somebody who needs it.
    pub fn is_waiting(&self) -> bool {
        self.started_for.as_ref().is_some_and(StartedFor::waits)
    }

    /// Since when it costs, or since when it was asked for.
    pub fn begin(&self) -> Timestamp {
        self.started_at.unwrap_or(self.created_at)
    }
}
