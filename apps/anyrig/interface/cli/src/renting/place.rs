//! What a server starts from, where it may run and how it is paid for. A choice alone and a start take the same words.

use anyrig_actions::{
    Engine, given,
    kept::find::{of_project, to_start_from},
    start,
};
use anyrig_catalog::choosing::Allowed;
use anyrig_types::{
    cause::Refusal,
    id::RecordId,
    kept::What,
    server::Capacity,
    words::{clean, span},
};
use clap::ValueEnum;

use crate::output::Output;

/// What a server starts from, for a choice alone and for a start.
#[derive(Clone, Debug, clap::Args)]
pub(crate) struct StartFrom {
    /// Start it from this snapshot, by its name or its ID, instead of a plain system. It runs only where that lies
    #[arg(long, value_name = "SNAPSHOT", value_parser = given::word, conflicts_with = "image")]
    from: Option<String>,
    /// Start it from the newest image of this name. The default is the image of the project's anyrig.toml
    #[arg(long, value_name = "IMAGE", value_parser = given::word)]
    pub(super) image: Option<String>,
}

impl StartFrom {
    /// The snapshot or image that it means. A name that means none is refused, and never becomes a plain start.
    pub(crate) fn record(
        &self,
        engine: &Engine,
        output: Output,
    ) -> Result<Option<RecordId>, Refusal> {
        let record = match (&self.from, &self.image) {
            (Some(name), _) => Some(to_start_from(engine, What::Snapshot, name)?),
            (None, Some(name)) => Some(to_start_from(engine, What::Image, name)?),
            (None, None) => of_project(engine)?,
        };
        let Some(record) = record else {
            return Ok(None);
        };
        if !output.json {
            let what = record.kept().map_or(What::Image, |kept| kept.what);
            let age = span(engine.now().duration_since(record.created_at));
            let (word, name) = (what.word(), clean(&record.name));
            output.note(&format!(
                "it starts from {word} {name}, {}, made {age} ago",
                record.id
            ));
            let built = record.kept().and_then(|kept| kept.built.as_ref());
            if built.is_some_and(|built| !built.is_tried) {
                output.note("no server from this image has worked yet");
            }
        }
        Ok(Some(record.id))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub(crate) enum How {
    OnDemand,
    Spot,
    /// Whichever is cheaper now
    Any,
}

impl How {
    /// The one of the two that is meant. Nothing when both are.
    pub(crate) const fn only(self) -> Option<Capacity> {
        match self {
            Self::OnDemand => Some(Capacity::OnDemand),
            Self::Spot => Some(Capacity::Spot),
            Self::Any => None,
        }
    }

    /// The same for a choice.
    pub(crate) fn allowed(self) -> Allowed {
        start::How::from(self).allowed()
    }
}

impl From<How> for start::How {
    fn from(how: How) -> Self {
        match how {
            How::OnDemand => Self::OnDemand,
            How::Spot => Self::Spot,
            How::Any => Self::Any,
        }
    }
}

/// Where a job may run, for a choice alone and for a start.
#[derive(Clone, Debug, clap::Args)]
pub(crate) struct Place {
    /// The account in config.toml that pays, or the word any for all of them. The default is defaults.account. With
    /// a need it is all of them when that is not set
    #[arg(long, value_name = "NAME", value_parser = given::word)]
    pub(crate) account: Option<String>,
    /// Where it runs, or the word any for every region that is on. The default is the region of each account
    #[arg(long, value_parser = given::word)]
    pub(crate) region: Option<String>,
    /// Look in the country of this region, or else in the nearest one
    #[arg(long, value_name = "REGION", value_parser = given::word, conflicts_with = "region")]
    pub(crate) near: Option<String>,
    /// How it may be paid for. A spot server is cheaper, and the provider may take it back at any time. With any it
    /// takes whichever is cheaper now, and when that spot server is gone by the start, the same one on demand if that
    /// is the best of those
    #[arg(long, value_enum, value_name = "HOW", default_value = "on-demand")]
    pub(crate) capacity: How,
    /// How much each server sends to the internet, such as 100G. The price of all of it is set aside from the start
    #[arg(long, value_name = "AMOUNT", value_parser = given::traffic)]
    pub(crate) traffic_out: Option<u64>,
}
