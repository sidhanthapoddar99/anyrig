//! The question before anything that costs money, in a real terminal.

use anyrig_types::cause::Cause;

use crate::{
    computer::{CONFIG, Computer, text, write_config},
    pty::Pty,
};

const SIZE: (u16, u16) = (160, 50);
const ASKS: &str = "Type y for yes: ";

impl Computer {
    fn asks(&self, words: &[&str]) -> Pty {
        let mut command = self.command(words);
        command.env("TZ", "UTC");
        let pty = Pty::start(&command, SIZE, true);
        pty.wait_for(ASKS, 0);
        pty
    }
}

#[test]
fn only_y_starts_and_everything_stands_there_before() {
    for (answer, starts) in [
        ("n\r", 0),
        ("\r", 0),
        ("yes\r", 0),
        ("Y\r", 0),
        ("\x04", 0),
        ("y\r", 1),
    ] {
        let computer = Computer::ready();
        let mut pty = computer.asks(&["up", "--type", "t3.small", "--for", "2h", "--name", "demo"]);
        let before = pty.text();
        for words in [
            "$0.36/h",
            "Thu 1 Jan 2026, 02:00",
            "$0.72",
            "$9.28 of $10.00",
        ] {
            assert!(before.contains(words), "{words}: {before}");
        }
        assert_eq!(
            computer.cloud().starts(),
            0,
            "nothing starts before the answer"
        );
        assert_eq!(computer.result(&["ps"])["open_servers"], 0);
        pty.write(answer);
        let status = pty.ended();
        if starts == 0 {
            assert_eq!(
                status.code(),
                Some(i32::from(Cause::Stopped.exit_code())),
                "{answer:?}"
            );
            pty.wait_for("nothing was started", 0);
        } else {
            assert!(status.success());
            pty.wait_for("It proved that it ends by itself", 0);
        }
        assert_eq!(computer.cloud().starts(), starts, "{answer:?}");
    }
}

#[test]
fn an_extension_and_an_end_ask_too() {
    let computer = Computer::ready();
    computer.up("demo", &["--for", "2h"]);
    let end = || computer.cloud().left()[0].end.expect("an end").to_string();
    for (answer, after) in [
        ("n\r", "2026-01-01T02:00:00Z"),
        ("y\r", "2026-01-01T03:00:00Z"),
    ] {
        let mut pty = computer.asks(&["extend", "demo", "--for", "1h"]);
        for words in ["02:00", "03:00", "It adds", "$0.36"] {
            pty.wait_for(words, 0);
        }
        pty.write(answer);
        pty.ended();
        assert_eq!(end(), after, "{answer:?}");
    }
    for (answer, left) in [("\r", 1), ("y\r", 0)] {
        let mut pty = computer.asks(&["down", "demo"]);
        pty.wait_for("This ends", 0);
        pty.write(answer);
        pty.ended();
        assert_eq!(computer.cloud().left().len(), left, "{answer:?}");
    }
}

/// The person says yes to what they saw, and to nothing dearer.
#[test]
fn a_price_that_rises_behind_the_question_is_refused() {
    let computer = Computer::ready();
    let mut pty = computer.asks(&["up", "--type", "t3.small", "--for", "2h"]);
    computer.cloud().raise_price();
    pty.write("y\r");
    let code = pty.ended().code();
    assert_eq!(code, Some(i32::from(Cause::CapReached.exit_code())));
    pty.wait_for(
        "It could cost $1.44 until its end, and the limit is $0.72",
        0,
    );
    assert_eq!(computer.cloud().starts(), 0);
}

/// Somebody who has nothing but the help gets a server started and ended.
#[test]
fn the_help_alone_is_enough() {
    let mut computer = Computer::new();
    computer.answers_ssh();
    let help = |words: &[&str]| text(&computer.run(words).stdout).to_owned();
    // The config as the help writes it, for the one provider and the one region that a test may use.
    let first = help(&["up", "--help"]);
    let config: String = first
        .lines()
        .skip_while(|line| *line != "  [defaults]")
        .take_while(|line| !line.starts_with("anyrig status"))
        .map(|line| format!("{}\n", line.trim()))
        .collect();
    let config = config
        .replace("\"aws\"", "\"fake\"")
        .replace("us-east-1", "nowhere-1");
    let config = format!("{}\n", config.trim_end());
    assert_eq!(config, CONFIG, "the help shows a config that works");
    write_config(&computer, &config);
    let project: String = first
        .lines()
        .skip_while(|line| !line.starts_with("  name = "))
        .map(|line| format!("{}\n", line.trim()))
        .collect();
    computer.project(
        &project
            .replace("\"aws\"", "\"fake\"")
            .replace("us-east-1", "nowhere-1"),
    );
    let status = computer.result(&["status"]);
    assert_eq!(status["problems"], serde_json::json!([]));
    assert_eq!(status["project"]["labels"]["team"], "red");

    // Every example of the group, as it stands there and in that order.
    let all = help(&["--help"]);
    let group = all
        .split("\n\n")
        .find(|part| part.starts_with("Start a server"));
    let examples = group
        .expect("a group")
        .lines()
        .filter_map(|line| line.trim_start().strip_prefix("anyrig "));
    let mut done = Vec::new();
    for example in examples {
        let words: Vec<_> = example.split(' ').collect();
        let mut pty = computer.asks(&words);
        pty.write("y\r");
        assert!(pty.ended().success(), "{example}: {}", pty.text());
        done.push(words[0].to_owned());
        let left = computer.cloud().left().len();
        assert_eq!(left, usize::from(words[0] != "down"), "{example}");
    }
    assert_eq!(done, ["up", "run", "extend", "down"]);
    // The rest of them only look.
    for example in [
        "ps",
        "history --since 7d",
        "status",
        "types --need cpus=8,mem=32G",
        "regions",
        "config show",
    ] {
        assert!(all.contains(&format!("anyrig {example}\n")), "{example}");
        assert!(
            computer
                .run(&example.split(' ').collect::<Vec<_>>())
                .status
                .success()
        );
    }
    assert!(help(&["history", "--since", "7d"]).contains("demo"));
}
