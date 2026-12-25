//! `anyrig pull`: files of a server to this computer.

use std::{ffi::OsString, path::PathBuf, sync::Arc};

use anyrig_access::{Fetch, LeftOut, Progress, Pulled};
use anyrig_actions::{Engine, find, given};
use anyrig_base::{home::Home, stop::Asked};
use anyrig_types::{
    cause::Refusal,
    id::RecordId,
    record::{Body, Record},
    words::clean,
};
use jiff::Timestamp;
use schemars::JsonSchema;
use serde::Serialize;

use crate::{
    commands::PROVIDERS,
    copying::{follow, left_out, size},
    output::{Answer, Output},
};

#[derive(Debug, clap::Args)]
pub(crate) struct Pull {
    /// The server, by its name or its ID
    #[arg(value_name = "SERVER", value_parser = given::word)]
    server: String,
    /// The folder or the file on the server. Without / or ~ in front it is in the folder of the last push
    #[arg(value_name = "REMOTE")]
    remote: OsString,
    /// The new folder on this computer, or an empty one. The default is ./ and the name that it has there
    #[arg(value_name = "LOCAL")]
    local: Option<PathBuf>,
}

/// A copy from a server.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct Fetched {
    /// anyrig's own ID of this copy.
    pub(crate) id: RecordId,
    pub(crate) server: RecordId,
    pub(crate) server_name: String,
    /// The folder or the file on the server.
    pub(crate) from: String,
    /// The folder or the file on this computer.
    pub(crate) to: PathBuf,
    /// How many files came. Links count too, and folders do not.
    pub(crate) files: u64,
    pub(crate) bytes: u64,
    /// What stayed on the server, and why.
    pub(crate) left_out: Vec<LeftOut>,
    #[schemars(with = "String")]
    pub(crate) started_at: Timestamp,
    #[schemars(with = "Option<String>")]
    pub(crate) ended_at: Option<Timestamp>,
    /// When the server ends by itself. Nothing for one of the person's own servers, which has no end.
    #[schemars(with = "Option<String>")]
    pub(crate) server_ends_at: Option<Timestamp>,
}

pub(crate) fn run(pull: &Pull, output: Output) -> Result<(), Refusal> {
    let engine = Engine::to_look(PROVIDERS, Home::open()?)?;
    let record = find::to_work_on(&engine, &pull.server)?.on_record(&engine)?;
    let host = engine.host(&record);
    let end = host.end()?;
    engine.find_again(&record);
    let fetch = Fetch {
        from: &pull.remote,
        to: pull.local.as_deref(),
        is_save: false,
    };
    let (progress, asked) = (Arc::new(Progress::default()), Arc::new(Asked::default()));
    let copy = host.pull(fetch, &progress, &asked);
    let pulled = anyrig_actions::run(follow(copy, &progress, &asked, output))?;
    if let Some(news) = host.news() {
        output.note(&news);
    }
    output.answer(&Fetched::of(pulled, &record, end))
}

impl Fetched {
    pub(crate) fn of(pulled: Pulled, server: &Record, end: Option<Timestamp>) -> Self {
        let ended_at = match &pulled.record.body {
            Body::Copy(copy) => copy.ended_at,
            _ => None,
        };
        Self {
            id: pulled.record.id,
            server: server.id.clone(),
            server_name: server.name.clone(),
            from: pulled.from,
            to: pulled.to,
            files: pulled.files,
            bytes: pulled.bytes,
            left_out: pulled.left_out,
            started_at: pulled.record.created_at,
            ended_at,
            server_ends_at: end,
        }
    }
}

impl Answer for Fetched {
    fn text(&self) -> String {
        let all = size(self.files, self.bytes);
        let name = clean(&self.server_name);
        let to = clean(&self.to.to_string_lossy());
        format!("{all} came from {name}. They are in {to}\n") + &left_out(&self.left_out)
    }
}
