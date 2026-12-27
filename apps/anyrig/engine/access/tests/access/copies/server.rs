//! A copy that breaks off, on either side and at every step.

use std::{
    fs::{self, File},
    io::Write,
    path::Path,
    sync::Arc,
    time::Duration,
};

use anyrig_access::{Picked, Progress, Target};
use anyrig_base::stop::Asked;
use anyrig_types::{cause::Cause, record::CopyOutcome};
use tokio::time::sleep;

use super::{BROKEN, Copies, MORE_THAN_FITS, WHOLE, assert_cause, link, names, tree, until, write};
use crate::rig::SOON;

/// `tar` takes some of these for a whole archive, and there its end is missing or a file is.
#[tokio::test]
async fn a_push_cut_anywhere_is_never_used() {
    let copies = Copies::with_a_copy().await;
    // An empty stream, every border of a block at the beginning, the middle of some, and near the end.
    let whole = 512 * 40;
    let places = (0..24).map(|block| block * 512);
    let places = places.chain([1, 100, 700, 1300, 6000, 9000, 11_111]);
    for bytes in places.filter(|bytes| *bytes < whole) {
        copies.cut_after(bytes);
        let what = format!("cut after {bytes}");
        let refusal = copies.push().await.expect_err(&what);
        assert_eq!(refusal.cause, Cause::CopyBroken, "{what}: {refusal:?}");
        copies.assert_the_last_one_stands(&what);
        copies.assert_only_the_list_is_left();
        let refusal = assert_cause(copies.run(None).await, Cause::CopyBroken);
        assert!(refusal.fix.contains("--cwd"), "{refusal:?}");
    }
    let there = copies.there("work/app").display().to_string();
    assert_eq!(copies.run(Some(".")).await.expect("it was named"), there);
    copies.no_program("tar");
    copies.push().await.expect("pushed");
    copies.assert_the_new_one_stands("whole");
    assert_eq!(copies.run(None).await.expect("it runs"), there);
}

#[tokio::test]
async fn a_pull_cut_anywhere_leaves_nothing() {
    let copies = Copies::new().await;
    for name in ["a", "b", "c"] {
        write(&copies.there("out").join(name), &name.repeat(700));
    }
    // Behind that come only the zeros that end every stream.
    let places = (0..=10)
        .map(|block| block * 512)
        .chain([1, 600, 1500, 5000]);
    for bytes in places {
        copies.program(
            "tar",
            &format!("case $1 in --version) exec \"$real\" --version;; esac\n\"$real\" \"$@\" | head -c {bytes}"),
        );
        let refusal = copies.pull("~/out", "back").await.expect_err("cut");
        assert_eq!(refusal.cause, Cause::CopyBroken, "{bytes}: {refusal:?}");
        assert_eq!(names(&copies.here("")), [""; 0], "{bytes}");
    }
    // All of it is there, and nobody says how `tar` ended.
    copies.program("tar", "\"$real\" \"$@\"; kill -9 $PPID");
    assert_cause(copies.pull("~/out", "back").await, Cause::CopyBroken);
    assert_eq!(names(&copies.here("")), [""; 0]);
    // The stream is whole, and `tar` could not read one of the files.
    copies.no_program("tar");
    fs::set_permissions(
        copies.there("out/b"),
        std::os::unix::fs::PermissionsExt::from_mode(0o000),
    )
    .expect("set");
    let refusal = assert_cause(copies.pull("~/out", "back").await, Cause::CopyBroken);
    assert!(refusal.message.contains("ermission denied"), "{refusal:?}");
    assert_eq!(names(&copies.here("")), [""; 0]);
    assert!(copies.outcomes().iter().all(|one| *one == BROKEN));
}

/// The connection breaks while the server still waits for more.
#[tokio::test]
#[cfg_attr(
    not(target_os = "linux"),
    ignore = "only Linux can end what still runs on the played server"
)]
async fn a_connection_that_breaks_leaves_the_last_copy() {
    let mut copies = Copies::with_a_copy().await;
    copies.rig.limits.lost = SOON;
    // It takes the beginning and then nothing more, so the stream stands still before its end.
    fs::write(copies.here("app/big"), vec![7; MORE_THAN_FITS]).expect("written");
    let mark = copies.there("../begun");
    copies.program(
        "tar",
        &format!("head -c 600000 >/dev/null; >'{}'; sleep 20", mark.display()),
    );
    let (pushed, ()) = tokio::join!(copies.push(), async {
        until("the stream", || mark.exists()).await;
        copies.rig.doors.cut();
    });
    assert_cause(pushed, Cause::CopyBroken);
    copies.rig.mend();
    copies.assert_the_last_one_stands("cut");
    assert_eq!(copies.outcomes(), [WHOLE, BROKEN]);
    copies.no_program("tar");
    assert_cause(copies.run(None).await, Cause::CopyBroken);
    copies.push().await.expect("pushed");
    copies.assert_the_new_one_stands("after that");
}

/// All of it is there when the connection breaks, so the server goes on alone.
#[tokio::test]
async fn files_take_their_place_without_a_connection() {
    let copies = Copies::with_a_copy().await;
    let (begun, go) = (copies.there("../begun"), copies.there("../go"));
    // The first `mv` of a file waits, and then the connection is gone.
    copies.program(
        "mv",
        &format!(
            "case $1 in -f) >'{}'; while [ ! -e '{}' ]; do sleep 0.01; done;; esac\nexec \"$real\" \"$@\"",
            begun.display(),
            go.display()
        ),
    );
    let (pushed, ()) = tokio::join!(copies.push(), async {
        until("the files move", || begun.exists()).await;
        copies.rig.doors.cut();
        sleep(Duration::from_millis(300)).await;
        write(&go, "");
        copies.rig.mend();
    });
    pushed.expect("the server has it all");
    // Its last step there is to take the copy before away, and nobody waits for that.
    copies.ends_its_step().await;
    copies.assert_the_new_one_stands("without a connection");
    assert_eq!(copies.outcomes(), [WHOLE, WHOLE]);
}

/// The step that moves the files is killed at each of its programs, and the next one goes on from there.
#[tokio::test]
async fn a_step_that_was_killed_halfway_is_finished() {
    for at in 1..=9 {
        let copies = Copies::with_a_copy().await;
        copies.write(&[("dir/x", "two"), ("dir/y/z", "two")]);
        let count = copies.there("../count");
        // Everything after the copy is whole counts, and the one in question ends the whole step.
        for name in ["mv", "mkdir", "touch", "rm", "rmdir"] {
            copies.program(
                name,
                &format!(
                    "for one; do case $one in */placing|*/placing/*|./*|new|dir) \
                     if [ -e '{there}/.app.anyrig/placing' ]; then echo >>'{count}'; \
                     [ $(wc -l <'{count}') -eq {at} ] && kill -9 $PPID; fi; break;; esac; done\n\
                     exec \"$real\" \"$@\"",
                    there = copies.there("work").display(),
                    count = count.display(),
                ),
            );
        }
        let pushed = copies.push().await;
        for name in ["mv", "mkdir", "touch", "rm", "rmdir"] {
            copies.no_program(name);
        }
        let what = format!("killed at {at}");
        // Nobody can say `placed` any more, so the server is asked, and that finishes it.
        pushed.expect(&what);
        copies.assert_the_new_one_stands(&what);
        let there = copies.there("work/app").display().to_string();
        assert_eq!(copies.run(None).await.expect("it runs"), there, "{what}");
    }
}

/// The same with an anyrig that died too. Whoever comes next, a command or a push, finishes it first.
#[tokio::test]
async fn whoever_comes_next_finishes_it() {
    for next in ["command", "push", "pull"] {
        let copies = Copies::with_a_copy().await;
        copies.program(
            "mv",
            "case $1 in -f) kill -9 $PPID;; esac\nexec \"$real\" \"$@\"",
        );
        let refusal = assert_cause(copies.push().await, Cause::CopyBroken);
        assert!(
            refusal.message.contains("All files have arrived"),
            "{refusal:?}"
        );
        assert!(copies.there("work/.app.anyrig/placing").exists());
        assert_eq!(copies.outcomes(), [WHOLE, Some(CopyOutcome::NotKnown)]);
        // A look changes nothing, so it does not finish it either.
        let picked = Picked::of(&copies.here("app")).expect("picked");
        let host = copies.rig.host();
        let would = host.would_push(&picked, Target::default()).await;
        assert_cause(would, Cause::Busy);
        // With a folder named, somebody can look although the step cannot be finished.
        assert_cause(copies.run(None).await, Cause::CopyBroken);
        copies.run(Some("/")).await.expect("it was named");
        copies.run(Some(".")).await.expect("it was named");
        copies.no_program("mv");
        match next {
            "command" => drop(copies.run(None).await.expect("it runs")),
            "push" => drop(copies.push().await.expect("pushed")),
            _ => {
                copies.pull(".", "back").await.expect("pulled");
                assert_eq!(tree(&copies.here("back")), tree(&copies.here("app")));
            }
        }
        copies.assert_the_new_one_stands(next);
        copies.run(None).await.expect("it runs");
        assert_eq!(copies.outcomes()[..2], [WHOLE, WHOLE], "{next}");
    }
}

#[tokio::test]
async fn a_file_that_changes_meanwhile_breaks_it_off() {
    let copies = Copies::with_a_copy().await;
    let big = copies.here("app/big");
    let picked = |size: usize| {
        fs::write(&big, vec![7; size]).expect("written");
        Picked::of(&copies.here("app")).expect("picked")
    };
    let push = async |picked: &Picked| {
        let progress = Arc::new(Progress::default());
        copies
            .rig
            .host()
            .push(picked, Target::default(), &progress, &Asked::default())
            .await
    };
    type Change = fn(&Path);
    let changes: [(&str, Change); 5] = [
        ("longer", |big| {
            fs::write(big, vec![7; 900]).expect("written")
        }),
        ("shorter", |big| {
            fs::write(big, vec![7; 100]).expect("written")
        }),
        ("gone", |big| fs::remove_file(big).expect("removed")),
        ("a link", |big| {
            fs::remove_file(big).expect("removed");
            link("a", big);
        }),
        ("a folder", |big| {
            fs::remove_file(big).expect("removed");
            fs::create_dir(big).expect("made");
        }),
    ];
    for (what, change) in changes {
        let _ = fs::remove_dir(&big);
        let _ = fs::remove_file(&big);
        let picked = picked(500);
        change(&big);
        let refusal = assert_cause(push(&picked).await, Cause::CopyBroken);
        assert!(refusal.message.contains("big"), "{what}: {refusal:?}");
        copies.assert_the_last_one_stands(what);
        copies.assert_only_the_list_is_left();
    }
    // While it is read: the server stops taking it until the file has changed.
    fs::remove_dir(&big).expect("removed");
    let (begun, go) = (copies.there("../begun"), copies.there("../go"));
    copies.program(
        "tar",
        &format!(
            ">'{}'; while [ ! -e '{}' ]; do sleep 0.01; done; exec \"$real\" \"$@\"",
            begun.display(),
            go.display()
        ),
    );
    for what in ["shrinks", "same size"] {
        // Its end is not read yet.
        let picked = picked(MORE_THAN_FITS);
        for mark in [&begun, &go] {
            let _ = fs::remove_file(mark);
        }
        let (pushed, ()) = tokio::join!(push(&picked), async {
            until("the stream", || begun.exists()).await;
            sleep(Duration::from_millis(50)).await;
            if what == "shrinks" {
                File::options()
                    .write(true)
                    .open(&big)
                    .expect("open")
                    .set_len(100)
                    .expect("cut");
            } else {
                let mut file = File::options()
                    .append(false)
                    .write(true)
                    .open(&big)
                    .expect("open");
                file.write_all(b"other").expect("written");
            }
            write(&go, "");
        });
        let refusal = assert_cause(pushed, Cause::CopyBroken);
        assert!(
            refusal.message.contains("changed while it was read"),
            "{what}: {refusal:?}"
        );
        copies.assert_the_last_one_stands(what);
    }
}

/// `tar` there says what went wrong, and a person gets to read it.
#[tokio::test]
async fn a_full_disk_there_leaves_the_last_copy() {
    let copies = Copies::with_a_copy().await;
    copies.program(
        "tar",
        "head -c 2000 >/dev/null; echo 'tar: files/a: Cannot write: No space left on device' >&2; exit 2",
    );
    let refusal = assert_cause(copies.push().await, Cause::CopyBroken);
    assert!(refusal.message.contains("No space left"), "{refusal:?}");
    copies.assert_the_last_one_stands("full");
    copies.assert_only_the_list_is_left();
    // There was room again for the last entry, and only the code of `tar` says that a file is missing.
    copies.program(
        "tar",
        "\"$real\" \"$@\"; rm files/a; echo 'tar: files/a: Cannot write' >&2; exit 2",
    );
    let refusal = assert_cause(copies.push().await, Cause::CopyBroken);
    assert!(refusal.message.contains("Cannot write"), "{refusal:?}");
    copies.assert_the_last_one_stands("full for a moment");
}

/// Nobody waits for it any more, so it must not take its place later, when the record says that it broke off.
#[tokio::test]
async fn a_stream_that_the_server_reads_too_late_is_worth_nothing() {
    let mut copies = Copies::with_a_copy().await;
    copies.rig.limits.lost = SOON;
    let marks = ["held", "begun", "go", "read"].map(|name| copies.there("..").join(name));
    let [held, begun, go, read] = &marks;
    // All of it is on the server before the connection breaks.
    copies.program(
        "tar",
        &format!(
            "cat >'{0}'; >'{1}'; while [ ! -e '{2}' ]; do sleep 0.01; done; \"$real\" \"$@\" <'{0}'; c=$?; \
             >'{3}'; exit $c",
            held.display(),
            begun.display(),
            go.display(),
            read.display()
        ),
    );
    let (pushed, ()) = tokio::join!(copies.push(), async {
        until("the stream", || begun.exists()).await;
        copies.rig.doors.cut();
    });
    if crate::IS_LINKED {
        // The script there does not go with a connection, and all of it had arrived. So nobody says that the copy
        // broke, and the next command finds it whole.
        assert_cause(pushed, Cause::ConnectionLost);
        write(go, "");
        until("the end of tar", || read.exists()).await;
        copies.rig.mend();
        copies.run(None).await.expect("it is asked for");
        copies.assert_the_new_one_stands("late");
        return assert_eq!(copies.outcomes(), [WHOLE, WHOLE]);
    }
    assert_cause(pushed, Cause::CopyBroken);
    write(go, "");
    until("the end of tar", || read.exists()).await;
    copies.ends_its_step().await;
    copies.assert_the_last_one_stands("too late");
    assert_eq!(copies.outcomes(), [WHOLE, BROKEN]);
}

/// Only this computer has the key, and still the server is asked again at the end.
#[tokio::test]
async fn a_folder_that_changed_hands_meanwhile_is_left_alone() {
    let copies = Copies::with_a_copy().await;
    copies.program(
        "tar",
        "\"$real\" \"$@\"; c=$?; echo 'anyrig-copy 1 another' >../last; exit $c",
    );
    assert_cause(copies.push().await, Cause::Busy);
    copies.assert_the_last_one_stands("another push");
    copies.assert_only_the_list_is_left();
}
