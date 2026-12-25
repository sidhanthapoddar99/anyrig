//! How the jobs of one server stand, all of them in one look.

use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    own::Process,
    words::clean,
};
use jiff::Timestamp;

use super::process_at;
use crate::Host;

/// The longest last line that is kept for a list.
const LINE: usize = 200;

/// What the server says about its jobs. All of it is what a server says, so it is read strictly and nothing of it
/// is ever run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Look {
    /// The time by the server's own clock.
    pub clock: Timestamp,
    /// When the provider takes the server back, once it has said so.
    pub notice: Option<Timestamp>,
    pub jobs: Vec<JobLook>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JobLook {
    pub id: RecordId,
    pub standing: Standing,
    pub process: Option<Process>,
    /// By the server's clock.
    pub started_at: Option<Timestamp>,
    /// The folder that it runs in.
    pub folder: Option<String>,
    /// How many bytes it has printed to each of the two streams.
    pub out: u64,
    pub err: u64,
    /// The last line that says something, cleaned and cut.
    pub last: String,
    /// The last saves of its work, oldest first.
    pub saves: Vec<SaveSeen>,
    /// Until when the server can send saves to a bucket.
    pub saves_until: Option<Timestamp>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    /// It never began there.
    Missing,
    Running,
    Ended {
        code: i32,
        at: Option<Timestamp>,
    },
    /// The server started again, and the job ended with that.
    Rebooted,
    /// Nothing of it runs, and nobody wrote down how it ended.
    Nobody,
}

/// One save as the server wrote it down.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveSeen {
    pub number: u64,
    /// `a` or `b`, the place in the bucket, or `r` for the results.
    pub place: String,
    pub made_at: Timestamp,
    pub bytes: u64,
    /// `whole`, `changed` for a whole one whose files were written meanwhile, or why it is none.
    pub state: String,
}

impl SaveSeen {
    pub fn is_whole(&self) -> bool {
        matches!(self.state.as_str(), "whole" | "changed")
    }
}

impl Host<'_> {
    /// Looks at these jobs in one step.
    pub async fn look_at_jobs(&self, jobs: &[RecordId]) -> Result<Look, Refusal> {
        let names: Vec<_> = jobs.iter().map(RecordId::as_str).collect();
        let said = self.at_jobs(&format!("look {}", names.join(" "))).await?;
        read(&said).ok_or_else(|| {
            Refusal::new(
                Cause::CannotTell,
                format!(
                    "What {} says about its jobs cannot be read",
                    clean(&self.record.name)
                ),
                "Try again. If it stays, report it",
            )
        })
    }
}

/// Nothing unless all of it is there, because a cut answer could hide a job.
fn read(said: &str) -> Option<Look> {
    let mut look = Look {
        clock: Timestamp::UNIX_EPOCH,
        notice: None,
        jobs: Vec::new(),
    };
    let mut has_ended = false;
    for line in said.lines() {
        let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
        match (word, look.jobs.last_mut()) {
            ("clock", _) => look.clock = second(rest)?,
            ("notice", _) => look.notice = second(rest),
            ("job", _) => look.jobs.push(JobLook::new(rest.parse().ok()?)),
            ("end", _) => has_ended = true,
            (_, Some(job)) => job.take(word, rest)?,
            _ => return None,
        }
    }
    (has_ended && look.clock != Timestamp::UNIX_EPOCH).then_some(look)
}

fn second(text: &str) -> Option<Timestamp> {
    Timestamp::from_second(text.trim().parse().ok()?).ok()
}

impl JobLook {
    const fn new(id: RecordId) -> Self {
        Self {
            id,
            standing: Standing::Missing,
            process: None,
            started_at: None,
            folder: None,
            out: 0,
            err: 0,
            last: String::new(),
            saves: Vec::new(),
            saves_until: None,
        }
    }

    fn take(&mut self, word: &str, rest: &str) -> Option<()> {
        match word {
            "state" => self.standing = Standing::read(rest)?,
            "at" => {
                let (process, started_at) = process_at(rest)?;
                (self.process, self.started_at) = (Some(process), Some(started_at));
            }
            "folder" => self.folder = Some(rest.to_owned()),
            "size" => {
                let (out, err) = rest.split_once(' ')?;
                (self.out, self.err) = (out.parse().ok()?, err.parse().ok()?);
            }
            "last" => self.last = clean(rest.trim()).chars().take(LINE).collect(),
            // A line that was cut by a full disk is no save.
            "save" => self.saves.extend(SaveSeen::read(rest)),
            "until" => self.saves_until = second(rest),
            _ => return None,
        }
        Some(())
    }
}

impl Standing {
    fn read(text: &str) -> Option<Self> {
        let mut words = text.split(' ');
        Some(match words.next()? {
            "missing" => Self::Missing,
            "running" => Self::Running,
            "rebooted" => Self::Rebooted,
            "nobody" => Self::Nobody,
            "ended" => Self::Ended {
                code: words.next()?.parse().ok()?,
                at: words.next().and_then(second),
            },
            _ => return None,
        })
    }
}

impl SaveSeen {
    /// Such as `7 a 1766640000 1048576 whole`.
    fn read(text: &str) -> Option<Self> {
        let words: Vec<_> = text.splitn(5, ' ').collect();
        let [number, place, made_at, bytes, state] = words.as_slice() else {
            return None;
        };
        Some(Self {
            number: number.parse().ok()?,
            place: matches!(*place, "a" | "b" | "r").then(|| (*place).to_owned())?,
            made_at: second(made_at)?,
            bytes: bytes.parse().ok()?,
            state: clean(state).chars().take(LINE).collect(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "rec_00000000010123456789abcdef";

    #[test]
    fn an_answer_that_was_cut_is_no_answer() {
        let whole = format!(
            "clock 1766640000\njob {ID}\nstate ended 3 1766639000\nat 77 1766630000 4e1f-9021\nfolder /srv/a b\nsize 10 0\n\
             last done \u{7}now\nsave 2 b 1766638000 5 whole\nsave 3 a 17\nend\n"
        );
        let look = read(&whole).expect("whole");
        let [job] = look.jobs.as_slice() else {
            panic!("one job");
        };
        let at = Timestamp::from_second(1_766_639_000).ok();
        assert_eq!(job.standing, Standing::Ended { code: 3, at });
        let process = Process {
            number: 77,
            born: "4e1f-9021".to_owned(),
        };
        assert_eq!((job.out, job.process.as_ref()), (10, Some(&process)));
        assert_eq!(job.folder.as_deref(), Some("/srv/a b"));
        assert!(!job.last.contains('\u{7}'));
        assert_eq!(job.saves.len(), 1);
        for cut in [whole.trim_end_matches("end\n"), "", "end\n"] {
            assert_eq!(read(cut), None, "{cut:?}");
        }
    }
}
