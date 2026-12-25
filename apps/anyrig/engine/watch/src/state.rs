//! What the service says of itself, for whoever looks: a file in the home, written after each piece of work.

use anyrig_base::{files, home::Home};
use anyrig_types::cause::Refusal;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct State {
    pub process: u32,
    pub version: String,
    pub started_at: Timestamp,
    /// When it stopped, and why. A service that was killed says nothing of it.
    pub ended: Option<Ended>,
    /// Where the web page answers, while it does.
    pub page: Option<String>,
    pub work: Vec<Work>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ended {
    pub at: Timestamp,
    pub says: String,
}

/// One kind of work, when it was done last and what came of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Work {
    pub what: What,
    pub last: Option<Timestamp>,
    pub next: Option<Timestamp>,
    pub says: String,
    pub is_well: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum What {
    /// Whether each open server stands as its record says.
    Servers,
    /// What a stopped program left halfway, and ends that did not come.
    CleanUps,
    /// The background jobs, and what follows once one of them has ended or has lost its server.
    Jobs,
    /// The fleets, the pools and the models: their work, their lost servers and their ends.
    Fleets,
    /// The types and prices of each account.
    Prices,
}

impl What {
    pub const ALL: [Self; 5] = [
        Self::Servers,
        Self::CleanUps,
        Self::Jobs,
        Self::Fleets,
        Self::Prices,
    ];

    /// What a person calls it.
    pub const fn title(self) -> &'static str {
        match self {
            Self::Servers => "Watch the open servers",
            Self::CleanUps => "Finish what stopped halfway",
            Self::Jobs => "Carry the background jobs on",
            Self::Fleets => "Carry the fleets, pools and models on",
            Self::Prices => "Keep the prices fresh",
        }
    }
}

impl State {
    pub(crate) fn new(version: &str, now: Timestamp) -> Self {
        let work = |what| Work {
            what,
            last: None,
            next: None,
            says: "Not done yet".to_owned(),
            is_well: true,
        };
        Self {
            process: std::process::id(),
            version: version.to_owned(),
            started_at: now,
            ended: None,
            page: None,
            work: What::ALL.map(work).to_vec(),
        }
    }

    pub(crate) fn of(&mut self, what: What) -> &mut Work {
        let at = What::ALL.iter().position(|one| *one == what);
        &mut self.work[at.unwrap_or_default()]
    }

    /// What the service of this home said last. Nothing when there was none, or when nobody can read it.
    pub fn read(home: &Home) -> Option<Self> {
        let bytes = files::read_private(&home.service_state()).ok()??;
        serde_json::from_slice(&bytes).ok()
    }

    pub(crate) fn write(&self, home: &Home) -> Result<(), Refusal> {
        let bytes = serde_json::to_vec(self)
            .map_err(|e| Refusal::internal(format!("The service's state: {e}")))?;
        files::write_private(&home.service_state(), &bytes)
    }
}

/// Whether the service of this home runs.
pub fn runs(home: &Home) -> bool {
    home.service_runs()
}
