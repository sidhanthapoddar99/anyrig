//! Copies that are told to stop, and copies beside other copies and commands.

use std::{fs, time::Duration};

use anyrig_access::{Ends, Target};
use anyrig_base::stop::Asked;
use anyrig_types::cause::Cause;
use tokio::time::{sleep, timeout};

use super::{BROKEN, Copies, MORE_THAN_FITS, WHOLE, assert_cause, names, text, until, write};
use crate::rig::{Heard, NEVER};

#[tokio::test]
async fn being_told_to_stop_leaves_nothing() {
    let copies = Copies::with_a_copy().await;
    // The server cannot have all of it at the stop.
    fs::write(copies.here("app/big"), vec![7; MORE_THAN_FITS]).expect("written");
    fs::create_dir_all(copies.there("out")).expect("made");
    fs::write(copies.there("out/big"), vec![7; 9_000_000]).expect("written");
    let (begun, held) = (copies.there("../begun"), copies.there("../held"));
    write(&held, "");
    // Slower than any stop, in both directions. What goes from there waits until the test lets it go.
    copies.program(
        "tar",
        &format!(
            "case $1 in --version) exit;; -x*) (head -c 300000; >'{0}'; sleep 0.6; cat) | \"$real\" \"$@\"; exit;; \
             esac\n\"$real\" \"$@\" | (head -c 300000; >'{0}'; while [ -e '{1}' ]; do sleep 0.05; done; cat)",
            begun.display(),
            held.display()
        ),
    );
    let stops = async |asked: &Asked| {
        until("the stream", || begun.exists()).await;
        fs::remove_file(&begun).expect("removed");
        // By then everything that was sent is taken, and nothing more comes.
        sleep(Duration::from_millis(300)).await;
        asked.ask();
    };
    let asked = Asked::default();
    let (pushed, ()) = tokio::join!(
        copies.push_with("app", Target::default(), &asked),
        stops(&asked)
    );
    assert_cause(pushed, Cause::Stopped);
    copies.assert_the_last_one_stands("stopped");
    copies.assert_only_the_list_is_left();
    let asked = Asked::default();
    let pull = async { tokio::join!(copies.pull_with("~/out", "back", &asked), stops(&asked)) };
    let pull = timeout(NEVER, pull).await;
    let (pulled, ()) = pull.expect("it does not wait for the server");
    fs::remove_file(held).expect("removed");
    assert_cause(pulled, Cause::Stopped);
    assert_eq!(names(&copies.here("")), ["app"]);
    assert_eq!(copies.outcomes(), [WHOLE, BROKEN, BROKEN]);
}

/// Both stream at once if nobody stops them, and then the files of both would lie there.
#[tokio::test]
async fn two_pushes_go_one_after_another() {
    let copies = Copies::with_a_copy().await;
    let log = copies.there("../log");
    copies.program(
        "tar",
        &format!(
            "echo in >>'{0}'; sleep 0.3; \"$real\" \"$@\"; c=$?; echo out >>'{0}'; exit $c",
            log.display()
        ),
    );
    let pushes = tokio::join!(copies.push(), copies.push(), copies.push());
    for pushed in [pushes.0, pushes.1, pushes.2] {
        pushed.expect("pushed");
    }
    assert_eq!(text(&log), "in\nout\n".repeat(3));
    copies.assert_the_new_one_stands("one after another");
}

#[tokio::test]
async fn a_command_and_a_push_do_not_stop_each_other() {
    let copies = Copies::with_a_copy().await;
    let heard = Heard::default();
    let ends = Ends {
        out: heard.end(),
        ..Ends::default()
    };
    let asked = Asked::default();
    // It holds a file of the last copy open, and reads it once the next one is there.
    let words = [
        "sh",
        "-c",
        "exec 3<a; echo begun; while [ ! -e new ]; do sleep 0.01; done; cat <&3; cat a",
    ];
    let (ran, ()) = tokio::join!(copies.rig.run_with(&words, None, ends, &asked), async {
        heard.hears("begun").await;
        // Said at once, because the command waits for these files.
        let pushed = copies.push().await;
        pushed.expect("a command does not stop a push");
    });
    assert_eq!(text(&ran.expect("it ran").stdout), "begun\nonetwo");

    // While files are on their way the last copy is used, and a command waits only for the last step.
    let (begun, go) = (copies.there("../begun"), copies.there("../go"));
    let waits = format!(
        ">'{}'; while [ ! -e '{}' ]; do sleep 0.01; done",
        begun.display(),
        go.display()
    );
    copies.write(&[("a", "three")]);
    copies.program("tar", &format!("{waits}\nexec \"$real\" \"$@\""));
    let look = async || {
        let asked = Asked::default();
        let ran = copies
            .rig
            .run_with(&["cat", "a"], None, Ends::default(), &asked)
            .await;
        text(&ran.expect("it ran").stdout)
    };
    let (pushed, ()) = tokio::join!(copies.push(), async {
        until("the stream", || begun.exists()).await;
        assert_eq!(look().await, "two");
        write(&go, "");
    });
    pushed.expect("pushed");
    copies.no_program("tar");
    for mark in [&begun, &go] {
        fs::remove_file(mark).expect("removed");
    }
    copies.write(&[("a", "four")]);
    copies.program(
        "mv",
        &format!("case $1 in -f) {waits};; esac\nexec \"$real\" \"$@\""),
    );
    let (pushed, ()) = tokio::join!(copies.push(), async {
        until("the files move", || begun.exists()).await;
        let (seen, ()) = tokio::join!(look(), async {
            sleep(Duration::from_millis(200)).await;
            write(&go, "");
        });
        assert_eq!(seen, "four", "it has waited");
    });
    pushed.expect("pushed");
}
