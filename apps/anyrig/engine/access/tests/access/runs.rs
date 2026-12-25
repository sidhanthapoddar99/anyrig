//! What a command gets, what it prints and what it ends with.

use std::{
    ffi::OsString,
    fs,
    io::{Write, pipe},
    os::unix::{ffi::OsStringExt, fs::PermissionsExt},
    path::Path,
    time::Duration,
};

use anyrig_access::{Ends, Wanted};
use anyrig_base::stop::Asked;
use anyrig_types::cause::Cause;

use crate::rig::{Heard, Rig};

#[tokio::test]
async fn words_arrive_exactly_as_given() {
    let rig = Rig::new().await;
    let every_byte: Vec<u8> = (1..=255).collect();
    let words = [
        OsString::from("printf"),
        "%s\\0".into(),
        "two words".into(),
        String::new().into(),
        "it's \"quoted\" `echo no` $(echo no) $HOME \\n %s !! *".into(),
        "line\nand line\n".into(),
        "-n".into(),
        "--".into(),
        "東京".into(),
        OsString::from_vec(every_byte),
    ];
    let wanted = Wanted {
        command: &words,
        folder: None,
        samples: false,
        limit: None,
        container: None,
    };
    let ran = rig
        .host()
        .run(&wanted, Ends::default(), &Asked::default())
        .await;
    let printed = fs::read(ran.expect("it ran").stdout).expect("kept");
    let got: Vec<_> = printed.split(|byte| *byte == 0).collect();
    let given = words[2..].iter().map(|word| word.as_encoded_bytes());
    assert_eq!(got[..got.len() - 1], given.collect::<Vec<_>>());
}

#[tokio::test]
async fn the_code_is_the_commands_own() {
    let rig = Rig::new().await;
    for code in [0, 1, 2, 7, 125, 126, 127, 254, 255] {
        let words = ["sh", "-c", &format!("echo out; echo err >&2; exit {code}")];
        let expected = (code, "out\n".to_owned(), "err\n".to_owned());
        assert_eq!(rig.run(&words).await, expected);
    }
    for (signal, code) in [("KILL", 137), ("TERM", 143), ("HUP", 129)] {
        let words = ["sh", "-c", &format!("echo out; kill -{signal} $$")];
        let expected = (code, "out\n".to_owned(), String::new());
        assert_eq!(rig.run(&words).await, expected, "{signal}");
    }
    let (code, out, err) = rig.run(&["there-is-no-such-program"]).await;
    assert_eq!((code, out.as_str()), (127, ""));
    assert!(err.contains("there-is-no-such-program"), "{err}");
    // A word of the shell is no program, so it does not end the shell that reports the code.
    assert_eq!(rig.run(&["exit", "5"]).await.0, 127);

    let runs = rig.runs();
    let mut codes: Vec<_> = runs.iter().filter_map(|(_, run)| run.exit_code).collect();
    codes.sort_unstable();
    let expected = [0, 1, 2, 7, 125, 126, 127, 127, 127, 129, 137, 143, 254, 255];
    assert_eq!(codes, expected);
}

/// Both streams at once, each a million lines, and what a person sees is what is kept.
#[tokio::test]
async fn a_million_lines_arrive_whole_and_in_order() {
    let rig = Rig::new().await;
    let (out, err) = (Heard::default(), Heard::default());
    let ends = Ends {
        input: None,
        out: out.end(),
        err: err.end(),
    };
    let script = "seq 1 1000000 & seq 1000001 2000000 >&2; wait";
    let words = ["sh", "-c", script];
    let ran = rig.run_with(&words, None, ends, &Asked::default()).await;
    let ran = ran.expect("it ran");
    assert!(ran.is_whole && ran.exit_code == 0);
    let lines = |from: u32, to: u32| {
        let all = (from..=to).map(|line| format!("{line}\n"));
        all.collect::<String>().into_bytes()
    };
    let (first, second) = (lines(1, 1_000_000), lines(1_000_001, 2_000_000));
    // Not compared with `assert_eq`, which would print them all.
    assert!(out.bytes() == first, "the output");
    assert!(err.bytes() == second, "the errors");
    assert!(fs::read(&ran.stdout).expect("kept") == first);
    assert!(fs::read(&ran.stderr).expect("kept") == second);
}

#[tokio::test]
async fn what_it_prints_comes_at_once_and_what_it_gets_too() {
    let rig = Rig::new().await;
    let (from, mut to) = pipe().expect("a pipe");
    let (out, err) = (Heard::default(), Heard::default());
    let ends = Ends {
        input: Some(Box::new(from)),
        out: out.end(),
        err: err.end(),
    };
    let script = "printf one; read -r a; printf \"$a\" >&2; cat";
    let (words, asked) = (["sh", "-c", script], Asked::default());
    let talk = async {
        // Neither has the end of a line, so nothing may wait for that.
        out.hears("one").await;
        to.write_all(b"two\n").expect("sent");
        err.hears("two").await;
        to.write_all(b"three\0four").expect("sent");
        out.hears("three\0four").await;
        drop(to);
    };
    let (ran, ()) = tokio::join!(rig.run_with(&words, None, ends, &asked), talk);
    assert_eq!(ran.expect("it ran").exit_code, 0);
    assert_eq!(out.bytes(), b"onethree\0four");
    assert_eq!(err.bytes(), b"two");
}

#[tokio::test]
async fn without_an_input_a_command_finds_its_end_at_once() {
    let rig = Rig::new().await;
    assert_eq!(rig.run(&["cat"]).await, (0, String::new(), String::new()));
}

#[tokio::test]
async fn a_folder_is_entered_first_and_a_missing_one_stops_it() {
    let rig = Rig::new().await;
    let odd = rig.home.root().join("it's a $HOME");
    fs::create_dir(&odd).expect("made");
    let run = async |folder: &str| {
        let words = ["pwd"];
        let asked = Asked::default();
        let ran = rig.run_with(&words, Some(folder), Ends::default(), &asked);
        ran.await
            .map(|ran| fs::read_to_string(ran.stdout).expect("kept"))
    };
    let odd = odd.display().to_string();
    assert_eq!(run(&odd).await, Ok(format!("{odd}\n")));
    let home = run("~").await.expect("the home");
    assert_eq!(Path::new(home.trim()), rig.doors.home());
    let inside = Path::new(home.trim()).join("a folder");
    fs::create_dir(&inside).expect("made");
    let inside = format!("{}\n", inside.display());
    assert_eq!(run("~/a folder").await, Ok(inside));
    // Without a slash it begins where a login does.
    assert_eq!(run(".").await, Ok(rig.run(&["pwd"]).await.1));
    let runs = rig.runs().len();
    for missing in ["/there/is/none", "~/there is none", "-"] {
        let refusal = run(missing).await.expect_err("it is not there");
        assert_eq!(refusal.cause, Cause::NoFolder, "{missing}");
    }
    assert_eq!(rig.runs().len(), runs, "nothing ran, so nothing is written");
}

#[tokio::test]
async fn each_run_is_written_down_with_its_output_for_nobody_else() {
    let rig = Rig::new().await;
    let words = ["sh", "-c", "echo out; echo err >&2; exit 3"];
    let ran = rig.try_run(&words).await.expect("it ran");
    let [(record, run)] = &rig.runs()[..] else {
        panic!("one run");
    };
    assert_eq!(*record, ran.record);
    assert_eq!(run.server, rig.record.id);
    assert_eq!(run.command, words);
    assert_eq!((run.exit_code, run.ended_at), (Some(3), Some(ran.ended_at)));
    assert_eq!(record.project.as_deref(), Some("loom"));
    let mode = |path: &Path| {
        let its = fs::metadata(path).expect("kept").permissions();
        its.mode() & 0o777
    };
    assert_eq!(mode(&rig.home.run(&record.id)), 0o700);
    assert_eq!((mode(&ran.stdout), mode(&ran.stderr)), (0o600, 0o600));
    assert!(!rig.home.lock(record.id.as_str()).exists());
}

/// Some people's shells greet them at every login, and a command's output must not begin with that.
#[tokio::test]
async fn what_the_login_says_is_no_output_of_the_command() {
    let rig = Rig::new().await;
    let home = rig.run(&["sh", "-c", "printf %s \"$HOME\""]).await.1;
    assert_eq!(Path::new(&home), rig.doors.home());
    for name in [".zshenv", ".bashrc"] {
        let greeting = "echo hello; echo hello >&2\n";
        fs::write(Path::new(&home).join(name), greeting).expect("written");
    }
    let words = ["sh", "-c", "echo out; echo err >&2"];
    let expected = (0, "out\n".to_owned(), "err\n".to_owned());
    assert_eq!(rig.run(&words).await, expected);
}

/// What the command prints may look like a mark.
#[tokio::test]
async fn nothing_that_a_command_prints_is_taken_for_a_mark() {
    let rig = Rig::new().await;
    let script = r"printf '\0'; printf '\0%032d code 0\0' 7; printf '\0' >&2; exit 9";
    let (code, out, err) = rig.run(&["sh", "-c", script]).await;
    assert_eq!(code, 9);
    assert_eq!(out, format!("\0\0{:032} code 0\0", 7));
    assert_eq!(err, "\0");
}

/// As in a pipe on this computer: a program whose reader goes away ends too.
#[tokio::test]
async fn a_reader_that_goes_away_ends_the_command() {
    let rig = Rig::new().await;
    let (from, to) = pipe().expect("a pipe");
    let ends = Ends {
        out: Some(Box::new(to)),
        ..Ends::default()
    };
    drop(from);
    let asked = Asked::default();
    let ran = rig.run_with(&["yes"], None, ends, &asked);
    let ran = tokio::time::timeout(Duration::from_secs(20), ran).await;
    let ran = ran.expect("it ends").expect("it ran");
    assert_eq!(ran.exit_code, 141, "128 and the signal of a broken pipe");
    assert!(!ran.is_whole);
}
