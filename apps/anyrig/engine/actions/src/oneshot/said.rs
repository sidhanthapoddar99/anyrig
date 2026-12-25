//! What a person reads about a job that did not go well: what happened, what became of the server, and what to
//! do next.

use std::ffi::OsString;

use anyrig_types::{
    cause::{Cause, Refusal},
    record::Record,
    words::clean,
};

use super::Got;
use crate::Engine;

/// Something that could not be brought back from the server.
pub(super) struct Lost {
    pub(super) from: OsString,
    pub(super) why: Refusal,
}

pub(super) struct Story<'s> {
    pub(super) engine: &'s Engine,
    pub(super) server: &'s Record,
    pub(super) got: &'s Got,
    /// Whether the server goes on until its own end.
    pub(super) stays: bool,
}

impl Story<'_> {
    /// Nobody confirmed that the server is gone, which matters more than anything else about the job.
    pub(super) fn not_ended(&self, why: &Refusal) -> Refusal {
        let mut says = self.happened();
        let message = sentence(&why.message);
        says.push(if why.cause == Cause::KeyLeft {
            message
        } else {
            format!("{} is not confirmed as gone: {message}", self.name())
        });
        Refusal::new(why.cause, says.join(". "), self.fix(&why.fix))
    }

    /// The server stays up, because something on it could not be brought back.
    pub(super) fn left_up(&self, not_left: Option<Refusal>) -> Refusal {
        let id = &self.server.id;
        let mut says = self.happened();
        says.push(format!(
            "The server stays up so that nothing on it is lost. {}",
            self.runs_until()
        ));
        if let Some(why) = not_left {
            says.push(format!(
                "But the next start of anyrig ends it, because {}",
                sentence(&why.message)
            ));
        }
        let lost = self.got.lost.first();
        let fix = lost.map_or_else(String::new, |lost| {
            let from = clean(&lost.from.to_string_lossy());
            if lost.why.cause == Cause::NoFolder {
                format!("Look where it is: anyrig exec {id} -- ls -la")
            } else {
                format!("Bring it back: anyrig pull {id} {from}")
            }
        });
        let cause = lost.map_or(Cause::Internal, |lost| lost.why.cause);
        let fix = format!("{fix}. Then end the server: anyrig down {id}");
        Refusal::new(cause, says.join(". "), self.fix(&fix))
    }

    /// The command gave no code, or the job was stopped, or what it left is gone with the server.
    pub(super) fn failed(&self) -> Refusal {
        let mut says = self.happened();
        says.push(if self.stays {
            self.runs_until()
        } else {
            format!("{} is gone", self.name())
        });
        let first = self.got.not.as_ref().map(|not| &not.why);
        let first = first.or_else(|| self.got.lost.first().map(|lost| &lost.why));
        let cause = first.map_or(Cause::Stopped, |why| why.cause);
        let fix = match first {
            // What it says of the server is no longer true.
            Some(_) if self.has_run() => "Start the job again when you need it".to_owned(),
            Some(why) => why.fix.clone(),
            None => "Ask again when you need it".to_owned(),
        };
        Refusal::new(cause, says.join(". "), self.fix(&fix))
    }

    /// What came of the command, and of what was to come back.
    fn happened(&self) -> Vec<String> {
        let mut says = Vec::new();
        if let Some(ran) = &self.got.ran {
            says.push(format!("The command ended with code {}", ran.exit_code));
        }
        says.extend(self.got.not.iter().map(|not| sentence(&not.happened)));
        for one in &self.got.pulled {
            says.push(format!("{} is here", clean(&one.to.to_string_lossy())));
        }
        for one in &self.got.lost {
            let from = clean(&one.from.to_string_lossy());
            says.push(format!(
                "{from} did not come back: {}",
                sentence(&one.why.message)
            ));
        }
        says
    }

    fn has_run(&self) -> bool {
        self.printed().is_some()
    }

    /// The folder here with what the command printed.
    fn printed(&self) -> Option<String> {
        let ran = self.got.ran.as_ref().map(|ran| &ran.record.id);
        let folder = ran.map(|id| self.engine.home.run(id));
        let folder = folder.or_else(|| self.got.not.as_ref()?.printed.clone());
        folder.map(|folder| folder.display().to_string())
    }

    fn fix(&self, first: &str) -> String {
        let first = sentence(first);
        self.printed().map_or_else(
            || first.clone(),
            |folder| format!("{first}. What the command printed is in {folder}"),
        )
    }

    fn name(&self) -> String {
        clean(&self.server.name)
    }

    fn runs_until(&self) -> String {
        let end = self.server.server().and_then(|server| server.proved_end);
        end.map_or_else(
            || format!("{} still runs", self.name()),
            |end| self.engine.runs_until(&self.name(), end),
        )
    }
}

/// Without the full stop, because more follows.
fn sentence(text: &str) -> String {
    text.trim_end_matches('.').to_owned()
}
