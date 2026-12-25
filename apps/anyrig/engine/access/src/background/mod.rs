//! A command that goes on on the server while nobody is connected. Its own small shell stays beside it there,
//! writes what it prints into two files and writes down how it ended.
//!
//! - A job begins at most once on a server, however often it is asked for.
//! - Nothing is installed there. All of it lies in one folder of the user, which nobody else can open.
//! - How it ended is only ever what that shell wrote down. Without that, nobody knows, and this says so.

#[cfg(all(test, target_os = "linux"))]
mod begins;
mod follow;
mod look;

use std::{
    ffi::{OsStr, OsString},
    io::Cursor,
    path::{Component, Path},
};

use anyrig_base::steps;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    own::Process,
    words::clean,
};
use jiff::Timestamp;

use crate::{
    Host, Remains,
    copy::{holds_a_secret, is_of_one_server},
    script::{self, Around, What},
    step::Kept,
};

pub use follow::{Followed, Following, Step, hash_of};
pub use look::{JobLook, Look, SaveSeen, Standing};

pub(crate) const THERE: &str = include_str!("there.sh");
const LAUNCH: &str = include_str!("launch.sh");

/// A command to leave running on the server.
#[derive(Clone, Copy, Debug)]
pub struct Launch<'l> {
    pub job: &'l RecordId,
    /// The program and its arguments. They arrive byte for byte.
    pub command: &'l [OsString],
    /// The folder there. Without one it is the folder of the last push, as for every other command.
    pub folder: Option<&'l OsStr>,
    /// The number of the save that was put back before it, and 0 for none. The command finds it in its
    /// environment as `ANYRIG_SAVED`.
    pub saved: u64,
}

impl Launch<'_> {
    /// Refuses a command that is too long to be sent, before anybody pays for a server.
    pub fn can_send(command: &[OsString]) -> Result<(), Refusal> {
        script::words(command).map(drop)
    }
}

/// A command that runs there without us, or has run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Launched {
    /// The process of the shell beside it.
    pub process: Process,
    /// By the server's clock.
    pub started_at: Timestamp,
}

/// What came of stopping a job.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StoppedJob {
    /// The server says that nothing of it is left.
    AllGone,
    /// These are left, or nobody knows.
    Left(String),
}

impl Host<'_> {
    /// Starts the command and leaves it there. When this job has begun there before, it says so with the same
    /// answer and starts nothing.
    pub async fn launch(&self, launch: &Launch<'_>) -> Result<Launched, Refusal> {
        self.end()?;
        let access = self.access().await?;
        let body = format!(
            "id={}\nsaved={}\nbegins={}\n{LAUNCH}",
            script::word(launch.job.as_str()),
            launch.saved,
            script::word(&script::knows_birth()),
        );
        let words = script::words(launch.command)?;
        let make =
            |secret: &str, place: Around<'_>| script::leave(secret, launch.job, place, &body);
        let (mut session, _) = self.begin_run(&access, launch.folder, &make).await?;
        steps::reached("job.asked");
        let (out, err) = (Kept::errors(), Kept::errors());
        session.go(
            Some(Box::new(Cursor::new(words.into_bytes()))),
            out.sink(),
            err.sink(),
        );
        if !session.ends().await {
            return Err(access.why(&session.said()));
        }
        let said = out.take_text();
        let said = said.trim();
        let begun = said.strip_prefix("begun ").and_then(process_at);
        let (process, started_at) = begun.ok_or_else(|| self.not_begun(said))?;
        Ok(Launched {
            process,
            started_at,
        })
    }

    fn not_begun(&self, said: &str) -> Refusal {
        let name = clean(&self.record.name);
        let unsupported = |why: String, fix: &str| Refusal::new(Cause::Unsupported, why, fix);
        match said {
            "kills-at-logout" => unsupported(
                format!(
                    "{name} ends every program of a user when their connection closes, so a background job \
                     would end with it"
                ),
                "Set KillUserProcesses=no in /etc/systemd/logind.conf there, or run it with anyrig exec and \
                 stay connected",
            ),
            "no-setsid" => unsupported(
                format!("{name} has no setsid, so nothing can go on there without a connection"),
                "Install the package util-linux there, or run it with anyrig exec and stay connected",
            ),
            "no-room" => Refusal::new(
                Cause::NotHealthy,
                format!("The folder for the job could not be made on {name}, so nothing ran"),
                "Look at its disk: anyrig exec <server> -- df -h",
            ),
            _ => Refusal::new(
                Cause::CannotTell,
                format!("{name} does not say whether the job began"),
                "Look at it before you start it again: anyrig jobs",
            ),
        }
    }

    /// Stops a job with everything that it started. How it ended is for the next look to say.
    pub async fn stop_job(&self, process: &Process, job: &RecordId) -> Result<StoppedJob, Refusal> {
        self.end()?;
        let access = self.access().await?;
        let born = Some(process.born.as_str()).filter(|born| !born.is_empty());
        let end = What::End(self.limits.stop);
        Ok(match access.left_of(process.number, born, job, end).await {
            Remains::Nothing | Remains::Restarted => StoppedJob::AllGone,
            Remains::These(left) => {
                StoppedJob::Left(format!("these of its processes are left: {left}"))
            }
            Remains::NotKnown(why) => StoppedJob::Left(why),
        })
    }

    /// Runs a step with what every look at a job needs in front of it, and gives what it printed.
    pub(crate) async fn at_jobs(&self, body: &str) -> Result<String, Refusal> {
        self.end()?;
        let access = self.access().await?;
        let said = access.step(&format!("{THERE}\n{body}")).await?;
        Ok(String::from_utf8_lossy(&said.out).into_owned())
    }
}

/// Such as `77 1766640000 4e1f-9021`: the process, when it began by the server's clock, and its birth, by which it is
/// told apart from a later one with the same number. A server that cannot tell the birth leaves it out.
fn process_at(text: &str) -> Option<(Process, Timestamp)> {
    let mut words = text.splitn(3, ' ');
    let number = words.next()?.parse().ok()?;
    let started_at = Timestamp::from_second(words.next()?.trim().parse().ok()?).ok()?;
    let born = clean(words.next().unwrap_or_default().trim());
    Some((Process { number, born }, started_at))
}

/// Whether a path of a job's work lies in its folder and can go to the server as one line. A save puts it back
/// in the same place on another server, so it may not lead out of there.
pub fn inside_the_folder(path: &str) -> Result<String, Refusal> {
    let wrong = |why: &str| {
        Refusal::new(
            Cause::Usage,
            format!("{} cannot be saved: {why}", clean(path)),
            "Name a file or a folder inside the job's folder, such as --save checkpoints",
        )
    };
    if path.chars().any(char::is_control) {
        return Err(wrong("its name holds a character that nobody can see"));
    }
    let mut out = Vec::new();
    for part in Path::new(path).components() {
        match part {
            Component::Normal(name) => out.push(name.to_string_lossy()),
            Component::CurDir => {}
            _ => return Err(wrong("it leads out of the job's folder")),
        }
    }
    if out.is_empty() {
        return Ok(".".to_owned());
    }
    let out = out.join("/");
    if is_of_one_server(Path::new(&out)) {
        return Err(wrong(
            "it belongs to that one server, and the next one has its own",
        ));
    }
    if holds_a_secret(Path::new(&out)) {
        return Err(wrong(
            "it may hold secrets, and a save leaves such files out",
        ));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_saved_lies_in_the_folder_of_the_job() {
        for (path, is) in [
            ("out", "out"),
            ("./out//deep/", "out/deep"),
            (".", "."),
            ("-x", "-x"),
        ] {
            assert_eq!(inside_the_folder(path).expect(path), is);
        }
        for path in [
            "/etc",
            "../out",
            "out/../../x",
            "a\nb",
            ".ssh",
            "a/.anyrig/b",
        ] {
            let refusal = inside_the_folder(path).expect_err(path);
            assert_eq!(refusal.cause, Cause::Usage, "{path}");
        }
    }
}
