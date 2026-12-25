//! Where a server stands, in the words that every face uses.

use anyrig_types::server::ServerState;
use jiff::Timestamp;

use crate::view::ServerView;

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

impl ServerView {
    /// The account that pays, or the name of its login when config.toml no longer has it.
    pub fn account_or_profile(&self) -> &str {
        self.account.as_deref().unwrap_or(&self.profile)
    }

    /// The end that is proved, and otherwise the one that money is set aside for.
    pub fn end(&self) -> Timestamp {
        self.proved_end.unwrap_or(self.reserved_end)
    }

    /// Since when it costs, or since when it was asked for.
    pub fn begin(&self) -> Timestamp {
        self.started_at.unwrap_or(self.created_at)
    }
}
