//! `anyrig push`: files of this computer to a server.

use std::{
    ffi::OsString,
    io::{self, IsTerminal},
    path::PathBuf,
    sync::Arc,
};

use anyrig_access::{LeftOut, Picked, Progress, Pushed, Target, WouldPush};
use anyrig_actions::{Engine, Login, find, given, strangers};
use anyrig_base::{home::Home, stop::Asked};
use anyrig_types::{
    cause::Refusal,
    id::RecordId,
    record::{Body, Record},
    words::{clean, count},
};
use jiff::Timestamp;
use schemars::JsonSchema;
use serde::Serialize;

use crate::{
    ask::Consent,
    commands::PROVIDERS,
    copying::{follow, left_out, size},
    output::{Answer, Output},
};

#[derive(Debug, clap::Args)]
pub(crate) struct Push {
    /// The server, by its name or its ID
    #[arg(value_name = "SERVER", value_parser = given::word)]
    server: String,
    /// The folder on this computer, or one file
    #[arg(value_name = "LOCAL")]
    local: PathBuf,
    /// The folder on the server. The default is ~/work/ and the name of the folder here. On your own server it is
    /// that name in the folder of this computer there
    #[arg(value_name = "REMOTE")]
    remote: Option<OsString>,
    /// Write over files that no push has put there. Nothing is removed then
    #[arg(long)]
    overwrite: bool,
    /// Copy nothing, and show what would be copied. With --json it lists every file
    #[arg(long)]
    dry_run: bool,
    /// Send it to a stranger's machine without a question. It holds for this one copy and is not kept
    #[arg(long, conflicts_with = "dry_run")]
    yes: bool,
}

/// A copy to a server, or what one would be.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct Sent {
    /// anyrig's own ID of this copy. Nothing for a dry run, which copies nothing.
    pub(crate) id: Option<RecordId>,
    pub(crate) is_dry_run: bool,
    pub(crate) server: RecordId,
    pub(crate) server_name: String,
    /// The folder or the file on this computer.
    pub(crate) from: String,
    /// The folder on the server. Commands run in it from now on.
    pub(crate) to: String,
    /// How many files went. Links count too, and folders do not.
    pub(crate) files: u64,
    pub(crate) bytes: u64,
    /// How many files of the copy before were removed there, because they are gone here.
    pub(crate) removed: u64,
    /// What stayed here, and why.
    pub(crate) left_out: Vec<LeftOut>,
    /// Every file by its path in the folder, for a dry run only.
    pub(crate) would_copy: Option<Vec<String>>,
    #[schemars(with = "Option<String>")]
    pub(crate) started_at: Option<Timestamp>,
    #[schemars(with = "Option<String>")]
    pub(crate) ended_at: Option<Timestamp>,
    /// When the server ends by itself. Nothing for one of the person's own servers, which has no end.
    #[schemars(with = "Option<String>")]
    pub(crate) server_ends_at: Option<Timestamp>,
}

pub(crate) fn run(push: &Push, output: Output) -> Result<(), Refusal> {
    let engine = Engine::to_look(PROVIDERS, Home::open()?)?;
    let record = find::to_work_on(&engine, &push.server)?.on_record(&engine)?;
    let host = engine.host(&record);
    let end = host.end()?;
    engine.find_again(&record);
    let picked = Picked::of(&push.local)?;
    let target = Target {
        folder: push.remote.as_deref(),
        overwrites: push.overwrite,
    };
    let mut sent = Sent::of(&picked, &record, end);
    if push.dry_run {
        sent.is_dry_run = true;
        let WouldPush {
            to,
            files,
            bytes,
            removed,
        } = anyrig_actions::run(host.would_push(&picked, target))?;
        (sent.to, sent.files, sent.bytes, sent.removed) = (to, files, bytes, removed);
        sent.would_copy = Some(picked.files());
        return output.answer(&sent);
    }
    let login = Login {
        provider: &record.account.provider,
        profile: &record.account.profile,
    };
    if !push.yes
        && let Some(question) = engine.before_copy(login, &push.local)?
    {
        let is_answered = !output.json && io::stdin().is_terminal() && io::stdout().is_terminal();
        if !is_answered {
            let folder = push.local.display();
            let command = format!("anyrig push {} {folder}", clean(&push.server));
            return Err(strangers::nobody_agreed("nothing was sent", &command));
        }
        Consent::Ask.ask(&question.text, "nothing was sent")?;
        engine.agreed(&question)?;
    }
    let (progress, asked) = (Arc::new(Progress::default()), Arc::new(Asked::default()));
    let copy = host.push(&picked, target, &progress, &asked);
    let pushed = anyrig_actions::run(follow(copy, &progress, &asked, output))?;
    if let Some(news) = host.news() {
        output.note(&news);
    }
    output.answer(&sent.arrived(pushed))
}

impl Sent {
    /// Before anything went.
    pub(crate) fn of(picked: &Picked, server: &Record, end: Option<Timestamp>) -> Self {
        Self {
            id: None,
            is_dry_run: false,
            server: server.id.clone(),
            server_name: server.name.clone(),
            from: picked.from().to_string_lossy().into_owned(),
            to: String::new(),
            files: 0,
            bytes: 0,
            removed: 0,
            left_out: picked.left_out.clone(),
            would_copy: None,
            started_at: None,
            ended_at: None,
            server_ends_at: end,
        }
    }

    pub(crate) fn arrived(mut self, pushed: Pushed) -> Self {
        let Pushed {
            record,
            to,
            files,
            bytes,
            removed,
        } = pushed;
        if let Body::Copy(copy) = record.body {
            self.ended_at = copy.ended_at;
        }
        self.id = Some(record.id);
        self.started_at = Some(record.created_at);
        (self.to, self.files, self.bytes, self.removed) = (to, files, bytes, removed);
        self
    }
}

impl Answer for Sent {
    fn text(&self) -> String {
        let (all, to) = (size(self.files, self.bytes), clean(&self.to));
        let name = clean(&self.server_name);
        let removed = usize::try_from(self.removed).unwrap_or(usize::MAX);
        let removed = count(removed, "file");
        let mut text = if self.is_dry_run {
            format!("{all} would go to {to} on {name}. Nothing was copied.\n")
        } else {
            format!("{all} went to {to} on {name}. Commands run there from now on.\n")
        };
        if self.removed > 0 {
            text += &if self.is_dry_run {
                format!("{removed} would be removed there, because they are gone here.\n")
            } else {
                format!("Removed there, because they are gone here: {removed}.\n")
            };
        }
        text + &left_out(&self.left_out)
    }
}
