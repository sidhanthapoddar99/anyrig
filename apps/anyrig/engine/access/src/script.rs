//! What runs on the server: a small script in the plain shell that every server has. Nothing is installed
//! there and no file is left.

mod ending;
mod left;

use std::{
    ffi::{OsStr, OsString},
    os::unix::ffi::OsStrExt,
    time::Duration,
};

use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
};

pub(crate) use self::ending::{ALL_GONE, GROUP_GONE, KILLING, RESTARTED, UNKNOWN, What, stop};
use self::ending::{COUNT, start_watcher};
use crate::{counters::SHELL, samples::there};

/// The most that one request can carry. Linux takes no longer word than 128 KiB for a program.
const LONGEST: usize = 120 * 1024;
/// The variable by which everything that a command started is found again.
pub(crate) const VARIABLE: &str = "ANYRIG_RUN";

/// Where the scripts find what the kernel says of its processes. A test names another folder, such as an empty one,
/// because a Mac has none.
pub(crate) const PROC: &str = "proc=${ANYRIG_TEST_PROC:-/proc}\n";

/// How every script begins: the way it prints its marks, which is where the command prints its errors. What
/// the shell itself would say there about a command that was killed is hidden.
fn head(secret: &str) -> String {
    format!("{PROC}exec 3>&2 2>/dev/null; m() {{ printf '\\000{secret} %s\\000' \"$1\" >&3; }}\n")
}

/// Says which process it is and waits for the word to begin.
const WAIT: &str = "m \"at $$\"; read -r go && [ \"$go\" = go ] || exit 1\n";

/// Says when a process started: on Linux by the boot and the clock ticks since then, and elsewhere by the second.
/// Another process with the same number has another answer.
const BORN: &str = r#"born() {
  if [ -r "$proc/self/stat" ]; then
    { read -r s <"$proc/$1/stat" && read -r b <"$proc/sys/kernel/random/boot_id"; } 2>/dev/null || return 1
    set -- ${s##*") "}; echo "${b%%-*}-${20}"
  else
    set -- $(LC_ALL=C ps -o lstart= -p "$1" 2>/dev/null); [ $# -gt 0 ] && echo "$*"
  fi
}
"#;

/// The same words for another script that is to say when it began itself.
pub(crate) fn knows_birth() -> String {
    format!("{PROC}{BORN}")
}

/// Where a command runs, and for how long at most.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Around<'a> {
    /// The folder. Without one it is the user's home there.
    pub(crate) folder: Option<&'a OsStr>,
    /// The work folder on an own server, which the first use makes. No link leads to it.
    pub(crate) makes: Option<&'a str>,
    /// Where it would show that a push moves files.
    pub(crate) busy: &'a [String],
    /// The server ends the command after this time.
    pub(crate) limit: Option<Duration>,
    /// How long each way to end it may take.
    pub(crate) wait: Duration,
    /// Whether to look at the server until the command ends.
    pub(crate) samples: bool,
}

/// The script for one command. It says which process it is, waits for the word to begin, runs the command
/// and says how that ended.
///
/// - It says so and ends while a push moves files. The `busy` folders are where that would show.
/// - It ends with the command's code too, for when nobody reads its marks any more.
/// - `exec` finds the program itself and no word of the shell, such as `test`, `exit` or `kill`.
/// - With samples it also looks at the server until the command ends.
/// - A Mac that nobody uses goes to sleep, so it is kept awake for as long as the script runs.
pub(crate) fn run(
    secret: &str,
    run: &RecordId,
    command: &[OsString],
    around: Around<'_>,
) -> Result<String, Refusal> {
    in_one_piece(&script_of(secret, run, command, around))
}

fn script_of(secret: &str, run: &RecordId, command: &[OsString], around: Around<'_>) -> Vec<u8> {
    let mut script = opening(secret, around);
    let mut add = |text: &str| script.extend_from_slice(text.as_bytes());
    add("b=$(born $$); m \"born $b\"\n");
    add(
        "[ -r \"$proc/self/stat\" ] || { [ \"$(uname -s)\" = Darwin ] && \
         { caffeinate -i -w $$ </dev/null >/dev/null 2>&1 3>&- & } }\n",
    );
    if let Some(limit) = around.limit {
        add(&start_watcher(run, limit, around.wait));
    }
    add(WAIT);
    if around.limit.is_some() {
        add(COUNT);
    }
    add_run(script, secret, run, command, around)
}

/// The script that leaves a command running on the server and ends itself. `body` starts it, and finds its words
/// in `$@`. It speaks with the same marks as a command, and it begins at most once too.
///
/// The words of the command come over the input, as the line of [`words`]. This script goes as a word of a program,
/// which everybody on both computers can read, and a later server gets it when nobody is there who typed them.
pub(crate) fn leave(
    secret: &str,
    run: &RecordId,
    around: Around<'_>,
    body: &str,
) -> Result<String, Refusal> {
    let mut script = opening(secret, around);
    let mut add = |text: &str| script.extend_from_slice(text.as_bytes());
    add(WAIT);
    add(&format!(
        "IFS= read -r words || exit 1\nprintf '\\000{secret} out\\000'\n({VARIABLE}={run}; export {VARIABLE}\n\
         eval \"set -- $(printf %b \"$words\")\"\nwords=\n{body}\n) 2>&3 3>&-\n\
         c=$?; trap '' PIPE; m \"code $c\"; exit $c"
    ));
    in_one_piece(&script)
}

/// The words of a command as one line that [`leave`] reads.
pub(crate) fn words(command: &[OsString]) -> Result<String, Refusal> {
    let mut words = Vec::new();
    add_words(&mut words, command);
    let line = numbers(&words);
    if line.len() > LONGEST {
        return Err(too_long());
    }
    Ok(line + "\n")
}

/// How a script for a command begins. It says so and ends while a push moves files, and when the folder is not
/// there. `born` is known from here on.
fn opening(secret: &str, around: Around<'_>) -> Vec<u8> {
    let mut script = Vec::new();
    let mut add = |text: &str| script.extend_from_slice(text.as_bytes());
    add(&head(secret));
    let busy: String = around
        .busy
        .iter()
        .map(|one| format!("[ -d {}/placing ] && {{ m moving; exit 1; }}\n", word(one)))
        .collect();
    add(&busy);
    if let Some(work) = around.makes {
        add(&make_work_folder(work));
        add("work || { m no-folder; exit 1; }\n");
    }
    if let Some(folder) = around.folder {
        add("cd -- ");
        script.extend(place(folder));
        script.extend_from_slice(b" || { m no-folder; exit 1; }\n");
        // Again, now that this process stands in the folder: a delete looks for such a process after it has said
        // that it is at work, so one of the two always sees the other.
        script.extend_from_slice(busy.as_bytes());
    }
    script.extend_from_slice(BORN.as_bytes());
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
    Err(too_long())
}

fn too_long() -> Refusal {
    Refusal::new(
        Cause::Usage,
        "The command is too long to be sent to the server in one piece",
        "Put it into a file on the server, and run that",
    )
}

/// Adds the part that runs the command.
fn add_run(
    mut script: Vec<u8>,
    secret: &str,
    run: &RecordId,
    command: &[OsString],
    around: Around<'_>,
) -> Vec<u8> {
    let mut add = |text: &str| script.extend_from_slice(text.as_bytes());
    add(&format!("printf '\\000{secret} out\\000'\n"));
    let end = if around.samples {
        add(SHELL);
        add(there::BEGIN);
        there::END
    } else {
        ""
    };
    add(&format!("({VARIABLE}={run}; export {VARIABLE}; set --"));
    add_words(&mut script, command);
    let mut add = |text: &str| script.extend_from_slice(text.as_bytes());
    add("; exec \"$@\") 2>&3 3>&-\nc=$?; ");
    add(end);
    add("trap '' PIPE; ");
    if around.limit.is_some() {
        add("[ -z \"$late\" ] || m late; ");
    }
    add("m \"code $c\"; exit $c");
    script
}

/// The script with samples, without the way to a server and without a word to wait for.
#[cfg(all(test, target_os = "linux"))]
pub(crate) fn plain(secret: &str, run: &RecordId, command: &[OsString]) -> OsString {
    use std::os::unix::ffi::OsStringExt;
    let around = Around {
        samples: true,
        ..Around::default()
    };
    let head = head(secret).into_bytes();
    OsString::from_vec(add_run(head, secret, run, command, around))
}

/// Defines `work`, which makes the folder for this computer's work on an own server. Others there cannot look
/// into it. It goes through no link, because a link could lead the work and a later clean elsewhere.
pub(crate) fn make_work_folder(folder: &str) -> String {
    let (above, _) = folder.rsplit_once('/').unwrap_or(("~", folder));
    let word = |path: &str| String::from_utf8_lossy(&place(path.as_ref())).into_owned();
    format!(
        "work() {{ (umask 077; a={}; w={}\n  \
         [ ! -L \"$a\" ] && {{ [ -d \"$a\" ] || mkdir -p -- \"$a\"; }} &&\n    \
         [ ! -L \"$w\" ] && {{ [ -d \"$w\" ] || mkdir -- \"$w\" || [ -d \"$w\" ]; }} && [ -w \"$w\" ]); }}\n",
        word(above),
        word(folder)
    )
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

/// The word for a person's shell that opens in the work folder of an own server, which the first use makes.
pub(crate) fn shell_at_work(folder: &str) -> String {
    let there = String::from_utf8_lossy(&place(folder.as_ref())).into_owned();
    let closed =
        "anyrig: the work folder there cannot be used, so the shell opens in the home there";
    let script = format!(
        "{}{{ work && cd -- {there}; }} 2>/dev/null || echo '{closed}' >&2; exec \"${{SHELL:-sh}}\" -l",
        make_work_folder(folder)
    );
    remote(script.as_bytes())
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
    format!(
        "exec sh -c 'eval \"$(printf %b \"$1\")\"' sh '{}'",
        numbers(script)
    )
}

/// Everything but the plainest characters as numbers, for `printf %b`.
fn numbers(script: &[u8]) -> String {
    let mut line = String::new();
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
    line
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        io::Write,
        os::unix::process::CommandExt,
        process::{Command, Stdio},
        thread,
    };

    use anyrig_base::random;

    use super::*;

    /// No other test on this computer has the same one, because some look for all that belongs to it.
    fn a_run() -> RecordId {
        RecordId::from_parts(1, random::bytes().expect("random bytes"))
    }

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
        let id = a_run();
        let line = run("abc", &id, &command, Around::default()).expect("a script");
        for (input, runs) in [(&b""[..], false), (b"g", false), (b"\n", false), (GO, true)] {
            let said = dir.path().join("input");
            fs::write(&said, input).expect("written");
            let mut shell = Command::new("sh");
            shell.args(["-c", &line]);
            shell.stdin(fs::File::open(said).expect("opened"));
            let output = shell.stdout(Stdio::null()).output().expect("sh starts");
            let said = String::from_utf8_lossy(&output.stderr).into_owned();
            assert!(said.starts_with("\0abc born "), "{said:?}");
            assert!(said.contains("\0abc at "), "{said:?}");
            assert_eq!(
                said.ends_with("\0abc code 0\0"),
                runs,
                "{input:?}: {said:?}"
            );
            assert_eq!(file.exists(), runs, "{input:?}");
        }
    }

    /// The word can take longer than the limit, and the command longer to begin. Neither takes its time away, and
    /// neither leaves it without a limit.
    #[test]
    fn a_limit_counts_from_the_word_and_holds_for_a_command_that_begins_late() {
        let around = Around {
            limit: Some(Duration::from_secs(1)),
            ..Around::default()
        };
        // What runs, how long the word takes and the start after it, and whether the limit ends it.
        let cases = [
            ("true", 2, 0, false),
            ("sleep 60", 2, 0, true),
            ("sleep 60", 0, 3, true),
        ];
        let ran = cases.map(|(command, word, start, is_late)| {
            let command: Vec<_> = command.split(' ').map(OsString::from).collect();
            let script = script_of("abc", &a_run(), &command, around);
            let script = String::from_utf8(script).expect("text");
            let slow = script.replace(COUNT, &format!("{COUNT}sleep {start}\n"));
            assert_ne!(script, slow);
            let mut shell = Command::new("sh");
            shell.args(["-c", &slow]).stdin(Stdio::piped());
            // As after a login. Where only the group of a command is known, such as on a Mac, that is all of it.
            shell.process_group(0);
            shell.stdout(Stdio::null()).stderr(Stdio::piped());
            let mut shell = shell.spawn().expect("sh starts");
            let mut input = shell.stdin.take().expect("piped");
            thread::spawn(move || {
                thread::sleep(Duration::from_secs(word));
                input.write_all(b"go\n")
            });
            (shell, is_late)
        });
        for (shell, is_late) in ran {
            let said = shell.wait_with_output().expect("it ends").stderr;
            let said = String::from_utf8_lossy(&said).into_owned();
            assert_eq!(said.contains("\0abc late\0"), is_late, "{said:?}");
            assert_eq!(said.ends_with("\0abc code 0\0"), !is_late, "{said:?}");
            assert!(said.contains("\0abc code "), "{said:?}");
        }
    }

    /// A program that nobody here may end, such as one of another user.
    #[cfg(target_os = "linux")]
    #[test]
    fn what_cannot_be_ended_is_named() {
        // One of its own, because the same test may run in another checkout and would find this program.
        let id = a_run();
        let mut sleep = Command::new("sleep");
        let sleep = sleep.arg("100").env(VARIABLE, id.as_str()).spawn();
        let mut sleep = sleep.expect("it starts");
        // No process has this number. The clock runs a hundred times as fast here, to wait for less.
        let stop = ending::stop_script(999_999_999, None, &id, What::End(Duration::ZERO));
        let clock = "date() { tr -d . </proc/uptime | cut -d ' ' -f 1; }; ";
        let ask = |before: &str| {
            let script = format!("{clock}{before}{stop}");
            let output = Command::new("sh").args(["-c", &script]).output();
            String::from_utf8(output.expect("sh starts").stdout).expect("text")
        };
        let left = ask("kill() { return 1; }; sudo() { return 1; }; ");
        let after = ask("");
        // Whatever the script did, nothing of this test goes on.
        let _ = sleep.kill();
        sleep.wait().expect("it ended");
        assert_eq!(left, format!("{}\n", sleep.id()));
        assert_eq!(after, format!("{ALL_GONE}\n"));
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
        let id = a_run();
        let long = |count: usize| [OsString::from("a".repeat(count))];
        let samples = Around {
            samples: true,
            ..Around::default()
        };
        run("5ec", &id, &long(100_000), samples).expect("it fits");
        let refusal = run("5ec", &id, &long(130_000), Around::default()).expect_err("too long");
        assert_eq!(refusal.cause, Cause::Usage);
    }
}
