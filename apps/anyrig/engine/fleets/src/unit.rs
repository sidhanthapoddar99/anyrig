//! Work that goes on alone on a server: a list of commands, one after the other, with what each one printed and
//! ended with.
//!
//! It begins at most once, however often it is asked for, because a folder on the server is made exactly once.
//! So a lost answer is followed by asking again. Nothing of it needs this computer once it runs.

use std::{collections::BTreeMap, fmt::Write};

use anyrig_access::{Host, quoted};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
};

/// One command of a unit.
#[derive(Clone, Debug)]
pub(crate) struct Item {
    pub(crate) number: u32,
    /// The program and its arguments. They arrive byte for byte and no shell reads them.
    pub(crate) words: Vec<String>,
    /// What the command finds in its environment. Never a secret.
    pub(crate) vars: Vec<(String, String)>,
}

/// What a server says about a unit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Seen {
    /// What each command ended with, by its number.
    pub(crate) codes: BTreeMap<u32, i32>,
    pub(crate) is: Is,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Is {
    /// It never began, so beginning it again is safe.
    NotThere,
    /// This process of the server does it.
    Running(u32),
    Ended,
    /// It began, and nothing of it runs any more, as after a restart of the server.
    Died,
}

/// Where a unit finds what its commands may not show.
#[derive(Clone, Debug)]
pub(crate) enum Secrets<'s> {
    None,
    /// These lines, which go to the server over ssh's input and into a file that only its user can read.
    Lines(&'s [u8]),
    /// Those of an earlier unit on the same server, for work that begins again when nobody here has them.
    Of(&'s RecordId),
}

/// The last line of the script, so that one that was cut on its way never runs.
const WHOLE: &str = "# whole";

fn folder(id: &RecordId) -> String {
    format!("\"$HOME/.anyrig/units/{id}\"")
}

/// The script that does the work there.
fn script(id: &RecordId, folder_there: Option<&str>, items: &[Item]) -> String {
    let mut text = format!(
        "umask 077\nd={}\nmkdir \"$d/begun\" 2>/dev/null || exit 0\necho $$ >\"$d/pid.new\" && mv \"$d/pid.new\" \
         \"$d/pid\"\n",
        folder(id)
    );
    for item in items {
        let number = item.number;
        let _ = write!(text, "[ -e \"$d/stop\" ] && exit 0\n(");
        // The secrets first, so that nothing of anyrig's own is replaced by one.
        let _ = write!(text, "[ -f \"$d/env\" ] && . \"$d/env\"; ");
        for (name, value) in &item.vars {
            let _ = write!(text, "{name}={}; export {name}; ", quoted(value));
        }
        if let Some(there) = folder_there {
            let _ = write!(text, "cd -- {} || exit 127; ", quoted(there));
        }
        let words: Vec<_> = item.words.iter().map(|word| quoted(word)).collect();
        let _ = writeln!(
            text,
            "set -- {}; exec \"$@\") </dev/null >\"$d/{number}.out\" 2>&1\necho $? >\"$d/{number}.new\" && mv \
             \"$d/{number}.new\" \"$d/{number}.code\"",
            words.join(" ")
        );
    }
    let _ = writeln!(text, ": >\"$d/ended\"\n{WHOLE}");
    text
}

/// The secrets as lines that the shell reads. They go to the server over ssh's input and nowhere else.
pub(crate) fn secret_lines(secrets: &[(String, String)]) -> Vec<u8> {
    let line =
        |(name, value): &(String, String)| format!("{name}={}; export {name}\n", quoted(value));
    secrets.iter().map(line).collect::<String>().into_bytes()
}

/// Begins the unit, and comes back once it runs on the server. Asked for again, it does nothing.
pub(crate) async fn begin(
    host: &Host<'_>,
    id: &RecordId,
    folder_there: Option<&str>,
    items: &[Item],
    secrets: Secrets<'_>,
) -> Result<(), Refusal> {
    // `dd` takes exactly so many bytes and leaves the rest of the input to the script.
    let (keep, mut input) = match secrets {
        Secrets::None => (":".to_owned(), Vec::new()),
        Secrets::Lines(lines) => (
            format!("dd bs=1 count={} >\"$n/env\" 2>/dev/null", lines.len()),
            lines.to_vec(),
        ),
        Secrets::Of(old) => (format!("cp {}/env \"$n/env\"", folder(old)), Vec::new()),
    };
    let body = format!(
        r#"umask 077; d={}; n="$d.$$"
mkdir -p "$HOME/.anyrig/units" || {{ echo "the home there takes no folder"; exit 0; }}
if [ -d "$d" ]; then cat >/dev/null
else
  mkdir "$n" && {keep} && cat >"$n/run.sh" && [ "$(tail -n 1 "$n/run.sh")" = '{WHOLE}' ] && mv "$n" "$d" || {{ rm -rf "$n"; echo "the work could not be written there"; exit 0; }}
fi
if [ ! -d "$d/begun" ]; then
  if command -v setsid >/dev/null 2>&1; then ANYRIG_RUN={id} setsid sh "$d/run.sh" </dev/null >/dev/null 2>&1 &
  else ANYRIG_RUN={id} nohup sh "$d/run.sh" </dev/null >/dev/null 2>&1 & fi
fi
i=0; while [ ! -s "$d/pid" ] && [ $i -lt 50 ]; do sleep 0.1 2>/dev/null || sleep 1; i=$((i+1)); done
[ -s "$d/pid" ] && echo begun || echo "it did not begin""#,
        folder(id)
    );
    input.extend(script(id, folder_there, items).into_bytes());
    let said = host.aside(&body, Some(input)).await?;
    match said.lines().last().map(str::trim) {
        Some("begun") => Ok(()),
        said => Err(Refusal::new(
            Cause::NotHealthy,
            format!(
                "The work did not begin on server {}: {}",
                host.record.id,
                said.unwrap_or("it did not say why")
            ),
            format!("Look at the server: anyrig ssh {}", host.record.id),
        )),
    }
}

/// How far the unit is.
pub(crate) async fn look(host: &Host<'_>, id: &RecordId) -> Result<Seen, Refusal> {
    // Its end is looked at before the codes, so a unit that has ended has all of them.
    let body = format!(
        r#"d={}
alive() {{ kill -0 "$1" 2>/dev/null && {{ [ ! -r "/proc/$1/environ" ] || grep -qF 'ANYRIG_RUN={id}' "/proc/$1/environ"; }}; }}
if [ ! -d "$d/begun" ]; then s=none
elif [ -e "$d/ended" ]; then s=ended
elif [ -s "$d/pid" ] && p=$(cat "$d/pid") && alive "$p"; then s="running $p"
elif [ -e "$d/ended" ]; then s=ended
else s=died; fi
for f in "$d"/*.code; do [ -f "$f" ] || continue; n=${{f##*/}}; echo "code ${{n%.code}} $(cat "$f")"; done
echo "$s""#,
        folder(id)
    );
    let said = host.aside(&body, None).await?;
    read(&said).ok_or_else(|| {
        Refusal::new(
            Cause::CannotTell,
            format!("Server {} did not say how far the work is", host.record.id),
            "Try again",
        )
    })
}

/// Nothing when the answer is not one of those that the script gives, because a guess could start work twice.
fn read(said: &str) -> Option<Seen> {
    let mut codes = BTreeMap::new();
    let mut is = None;
    for line in said.lines() {
        let words: Vec<_> = line.split_whitespace().collect();
        is = match words.as_slice() {
            ["code", number, code] => {
                codes.insert(number.parse().ok()?, code.parse().ok()?);
                continue;
            }
            ["none"] => Some(Is::NotThere),
            ["ended"] => Some(Is::Ended),
            ["died"] => Some(Is::Died),
            ["running", process] => Some(Is::Running(process.parse().ok()?)),
            _ => return None,
        };
    }
    Some(Seen { codes, is: is? })
}

/// The last part of what one command printed, at most this many bytes.
pub(crate) async fn output(
    host: &Host<'_>,
    id: &RecordId,
    number: u32,
    most: u32,
) -> Result<String, Refusal> {
    let body = format!("tail -c {most} {}/{number}.out", folder(id));
    host.aside(&body, None).await
}

/// The same as whole lines, with every value of these secrets taken out on the server, because a program may
/// print what stands in its environment, and nothing of that may reach a file or a record here.
pub(crate) async fn said(
    host: &Host<'_>,
    id: &RecordId,
    number: u32,
    most: u32,
    secrets: &[String],
) -> Result<String, Refusal> {
    // A shorter value than four letters could be any word of the output, and taking it out would tell it.
    let body = format!(
        r#"d={}; f="$d/{number}.out"; [ -f "$f" ] || exit 0
[ "$(wc -c <"$f")" -gt {most} ] && cut=1 || cut=0
( [ -f "$d/env" ] && . "$d/env"; tail -c {most} "$f" | awk -v cut="$cut" -v names={} '
BEGIN {{ n = split(names, a, " ") }}
NR == 1 && cut {{ next }}
{{ for (i = 1; i <= n; i++) {{ s = ENVIRON[a[i]]; if (length(s) > 3) while ((p = index($0, s)) > 0) $0 = substr($0, 1, p - 1) "***" substr($0, p + length(s)) }} print }}' )"#,
        folder(id),
        quoted(&secrets.join(" "))
    );
    host.aside(&body, None).await
}

/// Ends the unit with everything that it started. What was to come after it is not begun any more.
pub(crate) async fn stop(host: &Host<'_>, id: &RecordId) -> Result<(), Refusal> {
    let body = format!(
        "d={}; [ -d \"$d\" ] && : >\"$d/stop\"; echo told",
        folder(id)
    );
    host.aside(&body, None).await?;
    match look(host, id).await?.is {
        Is::Running(process) => host.end_unit(process, id).await,
        Is::NotThere | Is::Ended | Is::Died => Ok(()),
    }
}

/// Deletes the secrets of a unit that is over, on a server that stays.
pub(crate) async fn forget(host: &Host<'_>, id: &RecordId) -> Result<(), Refusal> {
    let body = format!(
        "d={}; rm -f \"$d/env\"; [ -e \"$d/env\" ] && echo left || echo gone",
        folder(id)
    );
    if host.aside(&body, None).await?.trim() == "gone" {
        return Ok(());
    }
    Err(Refusal::new(
        Cause::CannotTell,
        format!(
            "The secrets of the work are still on server {}",
            host.record.id
        ),
        "Try again",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id() -> RecordId {
        RecordId::from_parts(1, [1; 10])
    }

    #[test]
    fn an_answer_that_is_not_known_is_no_answer() {
        assert_eq!(read(""), None);
        assert_eq!(read("code 1 0\n"), None);
        assert_eq!(read("code 1 x\nended\n"), None);
        assert_eq!(read("perhaps\n"), None);
        let seen = read("code 1 0\ncode 2 7\nrunning 41\n").expect("an answer");
        assert_eq!(seen.is, Is::Running(41));
        assert_eq!(seen.codes, BTreeMap::from([(1, 0), (2, 7)]));
    }

    #[test]
    fn a_word_never_reaches_the_shell_as_a_command() {
        let item = Item {
            number: 1,
            words: vec!["echo".to_owned(), "a'; rm -rf ~; '".to_owned()],
            vars: Vec::new(),
        };
        let text = script(&id(), None, &[item]);
        assert!(
            text.contains(r"set -- 'echo' 'a'\''; rm -rf ~; '\''';"),
            "{text}"
        );
        assert!(text.trim_end().ends_with(WHOLE));
    }
}
