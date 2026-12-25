//! Saving the work of a background job, so that it does not begin from zero on its next server. The server's half
//! is `save.sh`.
//!
//! - No login goes to the server. It gets signed addresses, each for one object and for some hours, over ssh's
//!   input. An address is a key: it stands in no record, no log and no message here.
//! - Only a save whose every piece has the SHA-256 that was written down with it is ever used.

mod open;
#[cfg(all(test, target_os = "linux"))]
mod when;

use std::{fmt, fmt::Write as _, io::Cursor};

use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    words::clean,
};
use jiff::{SignedDuration, Timestamp};

pub use open::{Opened, open_save};

use crate::{Host, background::THERE, copy::rule_for_awk, script::word, step::Kept};

const SAVE: &str = include_str!("save.sh");
/// How large each object of a save is. One plain `PUT` takes it at every provider.
pub const PIECE: u64 = 256 * 1024 * 1024;
/// The name of the address with which the server says in the bucket that the job has ended.
pub const SAYS_ENDED: &str = "l-ended";

/// One signed address, under the name that `save.sh` knows it by, such as `l-a-0001`.
#[derive(Clone, PartialEq, Eq)]
pub struct Wire {
    pub name: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
}

impl fmt::Debug for Wire {
    /// Whoever has the address can use it.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut shown = f.debug_struct("Wire");
        shown.field("name", &self.name).finish_non_exhaustive()
    }
}

/// Which way an address goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gate {
    Sends,
    Brings,
}

/// One of the three places of a job in a bucket.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SavePlace {
    /// The two that take turns.
    A,
    B,
    /// What the job gave in the end.
    Results,
}

impl SavePlace {
    pub const fn name(self) -> &'static str {
        match self {
            Self::A => "a",
            Self::B => "b",
            Self::Results => "r",
        }
    }

    /// The name of an address for this place. `None` is its mark, and a number one of its pieces.
    pub fn wire(self, gate: Gate, piece: Option<u32>) -> String {
        let gate = match gate {
            Gate::Sends => "l",
            Gate::Brings => "g",
        };
        format!("{gate}-{}-{}", self.name(), object(piece))
    }
}

/// The last part of an object's name.
pub fn object(piece: Option<u32>) -> String {
    piece.map_or_else(|| "whole".to_owned(), |number| format!("{number:04}"))
}

/// What the server does about a job's work while it runs.
#[derive(Clone, Copy, Debug)]
pub struct Saver<'s> {
    pub job: &'s RecordId,
    /// The paths to save, each inside the job's folder. Empty when only the results go.
    pub paths: &'s [String],
    pub every: SignedDuration,
    /// The most that one save may hold.
    pub most: u64,
    /// The server's own end. The last save begins five minutes before it. One of the person's own has none.
    pub end: Option<Timestamp>,
    /// The files that go with the output into the bucket once the job has ended. Nothing when none of it goes.
    pub results: Option<&'s [String]>,
    /// Whether the server turns itself off once the results are in the bucket.
    pub turns_off: bool,
    pub wires: &'s [Wire],
    /// When the first of these addresses ends.
    pub until: Timestamp,
}

/// What came of putting a save back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Restored {
    /// The save with this number stands in the job's folder now.
    Number(u64),
    /// There is none, by the bucket's own word.
    Nothing,
}

impl Host<'_> {
    /// Gives the server what it needs to save. Calling it again brings new addresses and a new end, also while
    /// the job runs.
    pub async fn give_saver(&self, saver: &Saver<'_>) -> Result<(), Refusal> {
        let mut parcel = Parcel::default();
        parcel.file("save.sh", SAVE);
        parcel.file("names.awk", &rule_for_awk());
        parcel.file("paths", &lines(saver.paths));
        parcel.file("wanted", &lines(saver.results.unwrap_or_default()));
        parcel.file("until", &format!("{}\n", saver.until.as_second()));
        for wire in saver.wires {
            parcel.file(&wire.name, &config(wire));
        }
        // Last, because the loop on the server reads it again and again.
        parcel.file(
            "plan",
            &format!(
                "saves={}\nresults={}\noff={}\nevery={}\nend={}\nmost={}\npiece={PIECE}\n",
                u8::from(!saver.paths.is_empty() && !saver.wires.is_empty()),
                u8::from(saver.results.is_some()),
                u8::from(saver.turns_off),
                saver.every.as_secs().max(1),
                saver.end.map_or(0, Timestamp::as_second),
                saver.most,
            ),
        );
        self.send_parcel(saver.job, parcel).await
    }

    /// Whether this server can send a save to a bucket, and why not.
    pub async fn can_save(&self) -> Result<(), Refusal> {
        let body = "for one in curl awk tar dd; do command -v \"$one\" >/dev/null 2>&1 || echo \"$one\"; done";
        let missing = self.at_jobs(body).await?;
        let missing: Vec<_> = missing.split_whitespace().map(clean).collect();
        if missing.is_empty() {
            return Ok(());
        }
        Err(Refusal::new(
            Cause::Unsupported,
            format!(
                "{} has no {}, so it cannot send its work to a bucket",
                clean(&self.record.name),
                missing.join(" and no ")
            ),
            "Install it there, or save here with --save-to here",
        ))
    }

    /// Puts the newest whole save of the bucket into the job's folder, before the job begins there.
    pub async fn restore(&self, job: &RecordId, folder: &str) -> Result<Restored, Refusal> {
        self.save_step(job, &format!("restore {}", word(folder)))
            .await
    }

    /// The same with a save that was pushed into [`Host::back`].
    pub async fn merge(
        &self,
        job: &RecordId,
        folder: &str,
        number: u64,
    ) -> Result<Restored, Refusal> {
        self.save_step(job, &format!("merge {} {number}", word(folder)))
            .await
    }

    /// Takes the addresses of the saves away from the server, and says whether nothing of a save is on its way any
    /// more. The results keep theirs.
    pub async fn stop_saves(&self, job: &RecordId) -> Result<bool, Refusal> {
        let said = self
            .at_jobs(&format!("d=$jobs/{job}/save\n{STOP_SAVES}"))
            .await?;
        match said.trim() {
            "rests" => Ok(true),
            "works" => Ok(false),
            _ => Err(Refusal::new(
                Cause::CannotTell,
                format!(
                    "{} does not say whether it still sends a save of job {job}",
                    clean(&self.record.name)
                ),
                "Try again. If it stays, report it",
            )),
        }
    }

    /// Where a save from this computer waits on the server until it is put in its place.
    pub fn back(job: &RecordId) -> String {
        format!("~/.anyrig/jobs/{job}/save/back")
    }

    async fn save_step(&self, job: &RecordId, what: &str) -> Result<Restored, Refusal> {
        let said = self
            .at_jobs(&format!(
                "sh \"$jobs/{job}/save/save.sh\" \"$jobs/{job}\" {what}"
            ))
            .await?;
        let name = clean(&self.record.name);
        let cannot = |cause, why: &str| {
            Err(Refusal::new(
                cause,
                format!("The saved work of job {job} could not be put onto {name}: {why}"),
                format!("See the job and its saves: anyrig jobs show {job}"),
            ))
        };
        match said.trim() {
            "unreachable" => cannot(
                Cause::Unreachable,
                "the bucket gave no answer, so nobody knows whether a save is there",
            ),
            "refused" => cannot(
                Cause::NotAllowed,
                "the bucket has one, and does not let it be read",
            ),
            "broken" => cannot(
                Cause::CopyBroken,
                "no save has every piece as it was sent, so none of them is used",
            ),
            said => match said.strip_prefix("restored ").map(str::parse::<u64>) {
                Some(Ok(0)) => Ok(Restored::Nothing),
                Some(Ok(number)) => Ok(Restored::Number(number)),
                _ => cannot(Cause::CopyBroken, "its files could not be put in place"),
            },
        }
    }

    /// Writes files into the job's folder on the server. They go over the input, because every program there can
    /// read the words of a command.
    async fn send_parcel(&self, job: &RecordId, parcel: Parcel) -> Result<(), Refusal> {
        self.end()?;
        let body = format!("{THERE}\nset -- {}\n{TAKE}", word(job.as_str()));
        let access = self.access().await?;
        let mut session = access.begin_step(&body).await?;
        let (out, err) = (Kept::errors(), Kept::errors());
        let input = Box::new(Cursor::new(parcel.whole().into_bytes()));
        session.go(Some(input), out.sink(), err.sink());
        if !session.ends().await {
            return Err(access.why(&session.said()));
        }
        if out.take_text().trim() == "kept" {
            return Ok(());
        }
        Err(Refusal::new(
            Cause::NotHealthy,
            format!(
                "{} could not take what it needs to save the job's work",
                clean(&self.record.name)
            ),
            "Look at its disk: anyrig exec <server> -- df -h",
        ))
    }
}

/// The addresses go first, so that no save can begin after the look.
const STOP_SAVES: &str = r#"rm -f "$d"/l-a-* "$d"/l-b-* "$d/l-ended"
for one in "$d"/busy-*; do
  [ -e "$one" ] && kill -0 "${one##*-}" 2>/dev/null && { echo works; exit 0; }
done
echo rests"#;

/// Takes the files of a [`Parcel`]. Each is there whole or as it was before.
const TAKE: &str = r#"umask 077
d=$jobs/$1/save
mkdir -p "$d" || exit 1
while IFS= read -r line; do
  case $line in
    'file '*)
      n=${line#file }
      case $n in ''|*[!a-z0-9.-]*|.*) exit 1;; esac
      : >"$d/$n.new" || exit 1;;
    '|'*) printf '%s\n' "${line#?}" >>"$d/$n.new" || exit 1;;
    there) mv -f "$d/$n.new" "$d/$n" || exit 1;;
    all) echo kept; exit 0;;
    *) exit 1;;
  esac
done
exit 1"#;

/// Files as lines of text. Every line of a file has a sign in front, so that none can be taken for a word of the
/// parcel itself.
#[derive(Default)]
struct Parcel(String);

impl Parcel {
    fn file(&mut self, name: &str, text: &str) {
        let _ = writeln!(self.0, "file {name}");
        for line in text.lines() {
            let _ = writeln!(self.0, "|{line}");
        }
        self.0.push_str("there\n");
    }

    fn whole(self) -> String {
        self.0 + "all\n"
    }
}

fn lines(all: &[String]) -> String {
    all.iter().fold(String::new(), |all, one| all + one + "\n")
}

/// The address as curl reads it from a file.
fn config(wire: &Wire) -> String {
    let quoted = |text: &str| {
        let text: String = text.chars().filter(|c| !c.is_control()).collect();
        text.replace('\\', "\\\\").replace('"', "\\\"")
    };
    let mut text = format!("url = \"{}\"\n", quoted(&wire.url));
    for (name, value) in &wire.headers {
        let _ = writeln!(text, "header = \"{}: {}\"", quoted(name), quoted(value));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wire() -> Wire {
        Wire {
            name: SavePlace::A.wire(Gate::Sends, Some(3)),
            url: "https://bucket.example/a?Signature=se\"cret".to_owned(),
            headers: vec![("x-ms-blob-type".to_owned(), "BlockBlob".to_owned())],
        }
    }

    /// A signed address is a key, and a message of a failed step may end up in a log.
    #[test]
    fn an_address_is_never_shown() {
        let shown = format!("{:?}", wire());
        assert!(
            shown.contains("l-a-0003") && !shown.contains("Signature"),
            "{shown}"
        );
    }

    #[test]
    fn an_address_reaches_curl_as_one_line_for_each_word() {
        let text = config(&wire());
        assert_eq!(
            text,
            "url = \"https://bucket.example/a?Signature=se\\\"cret\"\nheader = \"x-ms-blob-type: BlockBlob\"\n"
        );
        let mut parcel = Parcel::default();
        parcel.file("plan", "all\nfile x\n");
        assert_eq!(parcel.whole(), "file plan\n|all\n|file x\nthere\nall\n");
    }
}
