//! What runs on the server: a small script in the plain shell that every server has. Nothing is installed
//! there and no file is left.

use std::{
    ffi::{OsStr, OsString},
    os::unix::ffi::OsStrExt,
    time::Duration,
};

use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
};

/// The most that one request can carry. Linux takes no longer word than 128 KiB for a program.
const LONGEST: usize = 120 * 1024;
/// The variable by which everything that a command started is found again.
pub(crate) const VARIABLE: &str = "ANYRIG_RUN";

/// How every script begins: the way it prints its marks, which is where the command prints its errors. What
/// the shell itself would say there about a command that was killed is hidden.
fn head(secret: &str) -> String {
    format!("exec 3>&2 2>/dev/null; m() {{ printf '\\000{secret} %s\\000' \"$1\" >&3; }}\n")
}

/// Says which process it is and waits for the word to begin.
const WAIT: &str = "m \"at $$\"; read -r go && [ \"$go\" = go ] || exit 1\n";

/// The script for one command. It says which process it is, waits for the word to begin, runs the command
/// and says how that ended.
///
/// - It says so and ends while a push moves files. The `busy` folders are where that would show.
/// - It ends with the command's code too, for when nobody reads its marks any more.
/// - `exec` finds the program itself and no word of the shell, such as `test`, `exit` or `kill`.
pub(crate) fn run(
    secret: &str,
    run: &RecordId,
    command: &[OsString],
    folder: Option<&OsStr>,
    busy: &[String],
) -> Result<String, Refusal> {
    let mut script = opening(secret, folder, busy);
    let mut add = |text: &str| script.extend_from_slice(text.as_bytes());
    add(&format!("printf '\\000{secret} out\\000'\n"));
    add(&format!("({VARIABLE}={run}; export {VARIABLE}; set --"));
    add_words(&mut script, command);
    script
        .extend_from_slice(b"; exec \"$@\") 2>&3 3>&-\nc=$?; trap '' PIPE; m \"code $c\"; exit $c");
    in_one_piece(&script)
}

/// The script that leaves a command running on the server and ends itself. `body` starts it, and finds its words
/// in `$@`. It speaks with the same marks as a command, and it begins at most once too.
pub(crate) fn leave(
    secret: &str,
    run: &RecordId,
    command: &[OsString],
    folder: Option<&OsStr>,
    busy: &[String],
    body: &str,
) -> Result<String, Refusal> {
    let mut script = opening(secret, folder, busy);
    let mut add = |text: &str| script.extend_from_slice(text.as_bytes());
    add(&format!(
        "printf '\\000{secret} out\\000'\n({VARIABLE}={run}; export {VARIABLE}; set --"
    ));
    add_words(&mut script, command);
    let mut add = |text: &str| script.extend_from_slice(text.as_bytes());
    add(&format!(
        "\n{body}\n) 2>&3 3>&-\nc=$?; trap '' PIPE; m \"code $c\"; exit $c"
    ));
    in_one_piece(&script)
}

/// How a script for a command begins, until the word to begin has come. It says so and ends while a push moves
/// files, and when the folder is not there.
fn opening(secret: &str, folder: Option<&OsStr>, busy: &[String]) -> Vec<u8> {
    let mut script = head(secret).into_bytes();
    for one in busy {
        let busy = format!("[ -d {}/placing ] && {{ m moving; exit 1; }}\n", word(one));
        script.extend_from_slice(busy.as_bytes());
    }
    if let Some(folder) = folder {
        script.extend_from_slice(b"cd -- ");
        script.extend(place(folder));
        script.extend_from_slice(b" || { m no-folder; exit 1; }\n");
    }
    script.extend_from_slice(WAIT.as_bytes());
    script
}

fn add_words(script: &mut Vec<u8>, command: &[OsString]) {
    for word in command {
        script.push(b' ');
        script.extend(quoted(word.as_bytes()));
    }
}

fn in_one_piece(script: &[u8]) -> Result<String, Refusal> {
    let words = remote(script);
    if words.len() <= LONGEST {
        return Ok(words);
    }
    Err(Refusal::new(
        Cause::Usage,
        "The command is too long to be sent to the server in one piece",
        "Put it into a file on the server, and run that",
    ))
}

/// The script for a step of anyrig's own. It speaks with the same marks as a command, and it begins at most
/// once too.
pub(crate) fn step(secret: &str, body: &str) -> String {
    let head = head(secret);
    remote(
        format!(
            "{head}{WAIT}printf '\\000{secret} out\\000'\n(LC_ALL=C; export LC_ALL\n{body}\n) 2>&3 3>&-\n\
             c=$?; trap '' PIPE; m \"code $c\"; exit $c"
        )
        .as_bytes(),
    )
}

/// What a script that ran as root prints last, once it went well.
pub(crate) const DONE: &str = "anyrig: done\n";

/// The body of a step that runs this script as root, with these words. The user of a rented server may do that
/// without a password.
pub(crate) fn as_root(script: &str, words: &[&str]) -> String {
    let mut body = format!(
        "r='sudo -n'; [ \"$(id -u)\" = 0 ] && r=\n$r sh -c {} anyrig",
        word(script)
    );
    for one in words {
        body.push(' ');
        body.push_str(&word(one));
    }
    body.push_str(&format!(" && printf {}", word(&DONE.replace('\n', "\\n"))));
    body
}

/// The word for a person's shell that opens in this folder. It reads the same files as after a login.
pub(crate) fn shell_in(folder: &str) -> String {
    let there = word(folder);
    let gone =
        "anyrig: the folder of the last push is gone there, so the shell opens in the home there";
    let script =
        format!("cd -- {there} 2>/dev/null || echo '{gone}' >&2; exec \"${{SHELL:-sh}}\" -l");
    remote(script.as_bytes())
}

/// The word that a script waits for before it begins.
pub(crate) const GO: &[u8] = b"go\n";
/// What the script below prints when nothing is left.
pub(crate) const ALL_GONE: &str = "gone";

/// Ends a command with everything it started, and prints what is left of it.
///
/// What belongs to it is what is in its session, and what carries its variable, because a program can leave
/// the session. The script itself stays, because it still has to say how the command ended. It interrupts
/// them first, as Ctrl+C does in a terminal. What goes on after `wait` is told to end, and what goes on after
/// that is killed. What was started with `sudo` belongs to root, so `sudo` is asked for that one, and only when
/// it needs no password. A server without `/proc`, such as a Mac, only knows the group.
pub(crate) fn stop(process: u32, run: &RecordId, wait: Duration) -> String {
    remote(stop_script(process, run, wait).as_bytes())
}

fn stop_script(process: u32, run: &RecordId, wait: Duration) -> String {
    let seconds = wait.as_millis().div_ceil(1000).max(1);
    format!(
        r#"p={process}
left() {{
  if [ -r /proc/self/stat ]; then
    e=" $(grep -lsF {VARIABLE}={run} /proc/[0-9]*/environ | tr '\n' ' ')"
    for f in /proc/[0-9]*/stat; do
      i=${{f#/proc/}}; i=${{i%/stat}}
      [ "$i" = "$p" ] && continue
      {{ read -r s <"$f"; }} 2>/dev/null || continue
      set -- ${{s##*") "}}
      case $1 in Z|X) continue;; esac
      if [ "$4" = "$p" ]; then echo "$i"; continue; fi
      case $e in *"/proc/$i/environ "*) echo "$i";; esac
    done
  else
    a=$(ps -A -o pid= -o pgid= -o stat=) || {{ echo unknown; return; }}
    echo "$a" | while read -r i g s; do
      case $s in Z*) continue;; esac
      if [ "$g" = "$p" ] && [ "$i" != "$p" ]; then echo "$i"; fi
    done
  fi
}}
tell() {{ kill -s "$1" "$2" || {{ [ -d "/proc/$2" ] && sudo -n kill -s "$1" "$2"; }}; }} 2>/dev/null
for t in INT:{seconds} TERM:{seconds} KILL:0 KILL:0 KILL:0 KILL:0 KILL:1; do
  for i in $(left); do tell "${{t%:*}}" "$i"; done
  # By the clock, because looking at every process takes a while on a busy server.
  until=$(($(date +%s)+${{t#*:}}))
  while [ -n "$(left)" ]; do
    [ "$(date +%s)" -le "$until" ] || continue 2
    sleep 0.1 2>/dev/null || sleep 1
  done
  break
done
l=$(left)
echo ${{l:-{ALL_GONE}}}"#
    )
}

/// The folder as a word for the shell. Without a slash in front it is one in the user's home, where a login
/// begins, and `~` means that home too.
pub(crate) fn place(folder: &OsStr) -> Vec<u8> {
    let bytes = folder.as_bytes();
    let (before, rest) = match bytes {
        b"~" => (&b"\"$HOME\""[..], &b""[..]),
        [b'~', b'/', rest @ ..] => (&b"\"$HOME\"/"[..], rest),
        [b'/', ..] => (&b""[..], bytes),
        // One that is called `-` would otherwise mean the folder before.
        _ => (&b"./"[..], bytes),
    };
    [before, &quoted(rest)].concat()
}

/// The same for a text.
pub(crate) fn word(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

/// A word that the shell reads as exactly these bytes.
pub(crate) fn quoted(word: &[u8]) -> Vec<u8> {
    let mut out = vec![b'\''];
    for byte in word {
        match byte {
            b'\'' => out.extend_from_slice(b"'\\''"),
            byte => out.push(*byte),
        }
    }
    out.push(b'\'');
    out
}

/// The script as one line for whatever shell the user of the server has. Each of them reads quotes, `!` and
/// line breaks in its own way, so none of these stands there: they are written as numbers, and the plain
/// shell turns them back.
fn remote(script: &[u8]) -> String {
    let mut line = "exec sh -c 'eval \"$(printf %b \"$1\")\"' sh '".to_owned();
    for byte in script {
        match char::from(*byte) {
            plain @ ('a'..='z'
            | 'A'..='Z'
            | '0'..='9'
            | ' '
            | '_'
            | '.'
            | '/'
            | ':'
            | '='
            | ','
            | '-') => {
                line.push(plain);
            }
            _ => line.push_str(&format!("\\0{byte:03o}")),
        }
    }
    line.push('\'');
    line
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        process::{Command, Stdio},
    };

    use super::*;

    /// Every byte that a word can hold, in every shell that is here.
    #[test]
    fn a_script_reaches_the_plain_shell_through_every_other_one() {
        let word: Vec<u8> = (1..=255).collect();
        let script = [b"printf %s ", quoted(&word).as_slice()].concat();
        let line = remote(&script);
        assert!(line.is_ascii() && !line.contains(['\n', '!']));
        let mut tried = Vec::new();
        for shell in ["sh", "bash", "dash", "zsh", "fish", "tcsh", "ksh"] {
            let Ok(output) = Command::new(shell).args(["-c", &line]).output() else {
                continue;
            };
            assert_eq!(output.stdout, word, "{shell}: {output:?}");
            tried.push(shell);
        }
        assert!(tried.contains(&"sh"), "{tried:?}");
    }

    /// A script whose connection broke before the word came has to end without a trace, because the same
    /// command is on its way again over another one.
    #[test]
    fn nothing_runs_before_the_word_comes() {
        let dir = tempfile::tempdir().expect("a folder");
        let file = dir.path().join("made");
        let command = [OsString::from("touch"), file.clone().into()];
        let id = RecordId::from_parts(1, [1; 10]);
        let line = run("abc", &id, &command, None, &[]).expect("a script");
        for (input, runs) in [(&b""[..], false), (b"g", false), (b"\n", false), (GO, true)] {
            let said = dir.path().join("input");
            fs::write(&said, input).expect("written");
            let mut shell = Command::new("sh");
            shell.args(["-c", &line]);
            shell.stdin(fs::File::open(said).expect("opened"));
            let output = shell.stdout(Stdio::null()).output().expect("sh starts");
            let said = String::from_utf8_lossy(&output.stderr).into_owned();
            assert!(said.starts_with("\0abc at "), "{said:?}");
            assert_eq!(
                said.ends_with("\0abc code 0\0"),
                runs,
                "{input:?}: {said:?}"
            );
            assert_eq!(file.exists(), runs, "{input:?}");
        }
    }

    /// A program that nobody here may end, such as one of another user.
    #[cfg(target_os = "linux")]
    #[test]
    fn what_cannot_be_ended_is_named() {
        // One of its own, because the same test may run in another checkout and would find this program.
        let id = RecordId::from_parts(u64::from(std::process::id()), [1; 10]);
        let mut sleep = Command::new("sleep");
        let sleep = sleep.arg("100").env(VARIABLE, id.as_str()).spawn();
        let mut sleep = sleep.expect("it starts");
        // No process has this number. The clock runs a hundred times as fast here, to wait for less.
        let stop = stop_script(999_999_999, &id, Duration::ZERO);
        let clock = "date() { tr -d . </proc/uptime | cut -d ' ' -f 1; }; ";
        let ask = |before: &str| {
            let script = format!("{clock}{before}{stop}");
            let output = Command::new("sh").args(["-c", &script]).output();
            String::from_utf8(output.expect("sh starts").stdout).expect("text")
        };
        let left = ask("kill() { return 1; }; sudo() { return 1; }; ");
        assert_eq!(left, format!("{}\n", sleep.id()));
        assert_eq!(ask(""), format!("{ALL_GONE}\n"));
        sleep.wait().expect("it ended");
    }

    #[test]
    fn a_folder_begins_in_the_home_unless_it_says_otherwise() {
        for (folder, word) in [
            ("/srv/a b", "'/srv/a b'"),
            ("work", "./'work'"),
            ("-", "./'-'"),
            ("~", "\"$HOME\"''"),
            ("~/it's", "\"$HOME\"/'it'\\''s'"),
        ] {
            assert_eq!(place(folder.as_ref()), word.as_bytes(), "{folder}");
        }
    }

    #[test]
    fn a_command_that_no_request_can_carry_is_refused() {
        let id = RecordId::from_parts(1, [1; 10]);
        let long = |count: usize| [OsString::from("a".repeat(count))];
        run("5ec", &id, &long(100_000), None, &[]).expect("it fits");
        let refusal = run("5ec", &id, &long(130_000), None, &[]).expect_err("too long");
        assert_eq!(refusal.cause, Cause::Usage);
    }
}
