//! What runs on the server for a push: a look at the folder, taking in the stream, and moving the files into
//! place.
//!
//! Beside the folder `x` stands `.x.anyrig`, which only a push writes:
//! - `last` is the list of the push whose files are in `x` now, and `node` says which folder that was.
//! - `new-<id>` takes in a stream. It is worth nothing until its last entry is there.
//! - `placing` is a whole stream whose files are being moved. From here on there is no way back: whoever
//!   finds it with nobody at work on it runs the same step again, which goes on where it stopped.
//!
//! It stands inside `x` instead where nothing can be made beside it, or where that would be another disk.

mod calls;
mod last;
mod moves;
mod shell;

use std::fmt::Write as _;

use anyrig_types::id::RecordId;

pub(crate) use self::{
    last::{Its, Last},
    moves::{Own, Placing},
};
use super::names::INSIDE;
use crate::script::{place, quoted, word};

/// A step that moves files carries this word, so that another program with its number is not taken for it.
pub(crate) const MARK: &str = ": anyrig-placing\n";

/// What more than one step needs. The word is looked for as `placin[g]`, which does not find itself.
pub(crate) const COMMON: &str = r#"
node() { set -- $(ls -di -- "$1"); echo "$1"; }
its() { i=; [ ! -f "$m/last" ] || read -r _ _ i <"$m/last"; echo "$i"; }
at_work() {
  b=; { read -r b <"$m/placing/by"; } 2>/dev/null
  [ -n "$b" ] && kill -0 "$b" 2>/dev/null || return 1
  [ ! -r "/proc/$b/cmdline" ] || grep -q 'anyrig-placin[g]' "/proc/$b/cmdline"
}
take_over() { trap '' HUP INT TERM PIPE; p=$(exec sh -c 'echo "$PPID"'); echo "$p" >"$1/by"; }
"#;

/// How the folder on the server stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum State {
    /// Nothing is there.
    New,
    Empty,
    /// It holds what the last push put there.
    Ours,
    /// It holds something else.
    Full,
}

/// What the look has found.
#[derive(Clone, Debug)]
pub(crate) struct There {
    pub(crate) state: State,
    /// The real folder, with no link on the way to it.
    pub(crate) folder: String,
    /// Where the push keeps its list and what has not arrived yet.
    pub(crate) beside: String,
    /// The list that is there, by the ID of its push. It counts only for a folder that is [`State::Ours`].
    pub(crate) id: String,
    /// It runs macOS, whose usual disk does not tell `A` from `a`.
    pub(crate) is_a_mac: bool,
    pub(crate) last: Last,
}

/// What the look says when it has no folder to give.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum NoFolder {
    /// Files are being moved there, or that stopped halfway.
    Moving { folder: String, beside: String },
    /// A file stands there, or on the way to it.
    AFile,
    /// The way to it goes up from a folder that is not there.
    Odd,
    /// It cannot be opened, or nothing can be made in it.
    Closed,
    /// The answer is not one that the look gives, or it names a folder that is no text.
    Strange,
}

/// The folder as a word that is always a whole path.
pub(crate) fn whole(folder: &str) -> String {
    let bytes = match folder.as_bytes() {
        [b'/', ..] | b"~" | [b'~', b'/', ..] => place(folder.as_ref()),
        _ => [b"\"$HOME\"/", quoted(folder.as_bytes()).as_slice()].concat(),
    };
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Both places where a push into this folder can keep its things, the one that counts first.
pub(crate) fn both_places(folder: &str) -> [String; 2] {
    let (parent, name) = folder.rsplit_once('/').unwrap_or(("", folder));
    let inside = format!("{}/{INSIDE}", folder.trim_end_matches('/'));
    [inside, format!("{parent}/.{name}.anyrig")]
}

/// Looks at the folder and changes nothing. `with_list` also brings the list of the last push.
pub(crate) fn look(folder: &str, with_list: bool) -> String {
    let list = if with_list {
        "[ ! -f \"$m/last\" ] || cat -- \"$m/last\""
    } else {
        ":"
    };
    format!(
        r#"{COMMON}
t={folder}
say() {{ printf '%s\000' "$@"; }}
p=$t; rest=
while [ ! -d "$p" ]; do
  if [ -e "$p" ] || [ -L "$p" ]; then say file; exit; fi
  rest=/${{p##*/}}$rest; p=${{p%/*}}; p=${{p:-/}}
done
case $rest/ in */../*|*/./*) say odd; exit;; esac
p=$(cd -P -- "$p" && pwd -P && echo x) || {{ say closed; exit; }}
p=${{p%?x}}
[ "$p" != / ] || [ -z "$rest" ] || p=
t=$p$rest
d=${{t%/*}}; n=${{t##*/}}
mount() {{ l=$(df -P -- "$1" 2>/dev/null | tail -n 1); echo "${{l##*% }}"; }}
m=$d/.$n.anyrig; i=${{t%/}}/{INSIDE}
if [ -d "$i" ]; then m=$i
elif [ -d "$m" ]; then :
elif [ -z "$n" ]; then m=$i
elif [ -n "$rest" ]; then :
elif [ ! -w "${{d:-/}}" ] || [ "$(mount "$t")" != "$(mount "${{d:-/}}")" ]; then m=$i
fi
if [ -d "$m/placing" ]; then say moving "$t" "$m"; exit; fi
if [ -n "$rest" ]; then
  [ -w "${{p:-/}}" ] && [ -x "${{p:-/}}" ] || {{ say closed; exit; }}
  s=new
else
  [ -r "$t" ] && [ -w "$t" ] && [ -x "$t" ] || {{ say closed; exit; }}
  s=full
  if [ -f "$m/last" ] && [ -f "$m/node" ] && [ "$(cat -- "$m/node")" = "$(node "$t")" ]; then s=ours
  elif [ -z "$(ls -A -- "$t" | sed '/^{INSIDE}$/d' | head -n 1)" ]; then s=empty
  fi
fi
say "$s" "$t" "$m" "$(its)" "$(uname -s)"
{list}"#,
        folder = whole(folder),
    )
}

/// Reads what the look said.
pub(crate) fn seen(said: &[u8]) -> Result<There, NoFolder> {
    let words: Vec<_> = said.splitn(6, |byte| *byte == 0).collect();
    let word = |at: usize| words.get(at).copied().unwrap_or_default();
    let path = |at| {
        let text = std::str::from_utf8(word(at)).ok()?;
        let is_fine = text.starts_with('/') && !text.chars().any(char::is_control);
        is_fine.then(|| text.to_owned())
    };
    let state = match word(0) {
        b"new" => State::New,
        b"empty" => State::Empty,
        b"ours" => State::Ours,
        b"full" => State::Full,
        b"moving" => {
            let both = path(1).zip(path(2));
            return Err(
                both.map_or(NoFolder::Strange, |(folder, beside)| NoFolder::Moving {
                    folder,
                    beside,
                }),
            );
        }
        b"file" => return Err(NoFolder::AFile),
        b"odd" => return Err(NoFolder::Odd),
        b"closed" => return Err(NoFolder::Closed),
        _ => return Err(NoFolder::Strange),
    };
    let (folder, beside) = path(1).zip(path(2)).ok_or(NoFolder::Strange)?;
    let id = String::from_utf8_lossy(word(3)).trim().to_owned();
    let last = match word(5) {
        [] => Last::default(),
        list => Last::read(list).ok_or(NoFolder::Strange)?,
    };
    Ok(There {
        state,
        folder,
        beside,
        id,
        is_a_mac: word(4) == b"Darwin",
        last,
    })
}

/// Waits while somebody moves files there. It says whether that is done, or stopped halfway.
pub(crate) fn wait(beside: &str) -> String {
    format!(
        r#"m={}
{COMMON}
while [ -d "$m/placing" ]; do
  at_work || {{ [ ! -d "$m/placing" ] || {{ echo left; exit; }}; break; }}
  sleep 0.1 2>/dev/null || sleep 1
done
echo placed"#,
        word(beside)
    )
}

/// Goes on with a step that stopped halfway. Only one program at a time may do that.
pub(crate) fn finish(beside: &str) -> String {
    format!(
        r#"{MARK}m={}
{COMMON}
if [ ! -d "$m/placing" ]; then echo placed; exit; fi
if at_work; then echo busy; exit; fi
take_over "$m/placing"
. "$m/placing/run""#,
        word(beside)
    )
}

/// Whether this push has put its files into the folder. The answer is for good: when it has not, what has
/// arrived of it is taken away first, in one step, so that it never will.
pub(crate) fn has_arrived(folder: &str, id: &RecordId) -> String {
    let mut script = format!("id={id}\n{COMMON}");
    for one in both_places(folder) {
        let _ = write!(
            script,
            r#"m={}
if [ -d "$m" ]; then
  if [ -d "$m/new-$id" ]; then mv -- "$m/new-$id" "$m/old-$id" && rm -rf -- "$m/old-$id"; fi 2>/dev/null
  if [ -d "$m/placing" ]; then printf 'moving %s\n' "$m"; exit; fi
  if [ "$(its)" = "$id" ]; then echo yes; exit; fi
fi
"#,
            word(&one)
        );
    }
    script + "echo no"
}
