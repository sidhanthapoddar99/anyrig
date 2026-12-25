//! The timer inside a server: set by the first boot, read back, and moved. The scripts run for real, on a small
//! systemd of the test's own.

use std::{fs, path::PathBuf};

use anyrig_base::clock::Clock;
use anyrig_fake::Trouble;
use anyrig_types::cause::Cause;
use jiff::{SignedDuration, Timestamp};

use crate::rig::Rig;

const HOUR: SignedDuration = SignedDuration::from_hours(1);

impl Rig {
    fn provider_id(&self) -> String {
        let server = self.record.server().expect("a server");
        server.provider_id.clone().expect("its ID")
    }

    /// The end that it was started with.
    fn first_end(&self) -> Timestamp {
        self.record.server().expect("a server").reserved_end
    }

    /// When the server really ends, whatever it says.
    fn real_end(&self) -> Option<Timestamp> {
        self.fake.end_of(&self.provider_id())
    }

    fn units(&self) -> PathBuf {
        self.doors.root().join("etc/systemd/system")
    }

    /// The files of its timers. systemd reads none that begins with a dot.
    fn files(&self) -> Vec<String> {
        let all = fs::read_dir(self.units()).expect("read").flatten();
        let mut names: Vec<_> = all
            .map(|one| one.file_name().into_string().expect("a name"))
            .filter(|name| name.starts_with("anyrig-end-"))
            .collect();
        names.sort();
        names
    }

    fn timer(at: Timestamp) -> String {
        format!("anyrig-end-{}.timer", at.as_second())
    }

    async fn own_end(&self) -> Result<Timestamp, String> {
        let end = self.access().own_end(&self.fake).await;
        end.map_err(|why| {
            assert_eq!(why.cause, Cause::EndNotProved, "{why:?}");
            why.message
        })
    }
}

#[tokio::test]
async fn a_server_ends_itself_with_nobody_there() {
    let rig = Rig::timed(None).await;
    let end = rig.first_end();
    assert_eq!(rig.own_end().await, Ok(end));
    assert_eq!(rig.files(), [Rig::timer(end)]);
    rig.fake.pass_time(HOUR);
    assert_eq!(rig.own_end().await, Ok(end));
    assert_eq!(rig.fake.left().len(), 1);
    rig.fake.pass_time(HOUR);
    assert_eq!((rig.fake.left(), rig.fake.disks()), (vec![], vec![]));
}

#[tokio::test]
async fn a_reboot_keeps_the_end_also_a_moved_one() {
    let rig = Rig::timed(None).await;
    rig.fake.reboot(&rig.provider_id());
    assert_eq!(rig.own_end().await, Ok(rig.first_end()));
    let later = rig.first_end() + HOUR;
    rig.access().move_own_end(later).await.expect("moved");
    rig.fake.reboot(&rig.provider_id());
    assert_eq!(rig.own_end().await, Ok(later), "the first boot is over");
    assert_eq!(rig.files(), [Rig::timer(later)]);
}

/// It is off while its time passes, so nothing in it can end it. It ends as soon as somebody turns it on.
#[tokio::test]
async fn an_end_that_passes_while_the_server_is_off_ends_it_at_the_next_boot() {
    let rig = Rig::timed(None).await;
    let id = rig.provider_id();
    rig.fake.break_timer(&id);
    rig.fake.pass_time(HOUR * 5);
    assert_eq!(rig.fake.left().len(), 1);
    rig.fake.reboot(&id);
    assert_eq!(rig.fake.left(), []);

    // Somebody took the timer away meanwhile, so the boot itself has to see it.
    let rig = Rig::timed(None).await;
    let id = rig.provider_id();
    rig.fake.break_timer(&id);
    fs::remove_file(rig.units().join(Rig::timer(rig.first_end()))).expect("removed");
    rig.fake.reboot(&id);
    assert_eq!(rig.fake.left(), [], "a server without an end is turned off");

    // A timer whose time is over and that does not go off is no reason to go on either.
    let rig = Rig::timed(None).await;
    let id = rig.provider_id();
    fs::write(rig.units().join(Rig::timer(rig.first_end())), "[Timer]\n").expect("written");
    rig.fake.break_timer(&id);
    rig.fake.pass_time(HOUR * 5);
    assert_eq!(rig.fake.left().len(), 1);
    rig.fake.reboot(&id);
    assert_eq!(rig.fake.left(), []);
}

#[tokio::test]
async fn a_move_leaves_exactly_the_new_end() {
    let rig = Rig::timed(None).await;
    for hours in 1..4 {
        let later = rig.first_end() + HOUR * hours;
        rig.access().move_own_end(later).await.expect("moved");
        assert_eq!(rig.own_end().await, Ok(later));
        assert_eq!(rig.real_end(), Some(later));
        assert_eq!(rig.files(), [Rig::timer(later)]);
    }
    // A part of a second never makes it later.
    let later = rig.first_end() + HOUR * 5;
    let access = rig.access();
    let part = SignedDuration::from_millis(900);
    access.move_own_end(later + part).await.expect("moved");
    assert_eq!(rig.own_end().await, Ok(later));
}

/// The script stops for good before each program that it calls, and each of them fails once.
#[tokio::test]
async fn a_move_that_stops_anywhere_leaves_the_old_end_or_the_new_one() {
    for how in ["dies", "fails"] {
        let rig = Rig::timed(None).await;
        let fuse = rig.doors.root().join("fuse");
        let (mut old, mut ends) = (rig.first_end(), [0, 0]);
        for calls in 0.. {
            assert!(calls < 60, "a move never came to its end");
            let new = old + HOUR;
            fs::write(&fuse, format!("{how} {calls}\n")).expect("written");
            let moved = rig.access().move_own_end(new).await;
            // The fuse is still there when the script came to its end before it.
            let is_whole = fs::remove_file(&fuse).is_ok() && moved.is_ok();
            let real = rig.real_end().expect("an end at every moment");
            assert!([old, new].contains(&real), "{how} {calls}: {real}");
            // It may still go from the old one to the new one here, when the old one was taken away halfway.
            let settled = rig.access().settle_own_end(&rig.fake).await;
            let real = rig.real_end().expect("an end afterwards");
            assert!([old, new].contains(&real), "{how} {calls}: {real}");
            assert_eq!(settled.expect("an end"), real, "{how} {calls}");
            assert_eq!(rig.own_end().await, Ok(real), "{how} {calls}");
            assert_eq!(rig.files(), [Rig::timer(real)], "{how} {calls}");
            ends[usize::from(real == new)] += 1;
            old = real;
            if is_whole {
                break;
            }
        }
        assert!(ends[0] > 5 && ends[1] > 1, "{how}: {ends:?}");
    }
}

#[tokio::test]
async fn a_first_boot_in_which_anything_fails_turns_the_server_off() {
    let mut turned_off = 0;
    for calls in 0.. {
        assert!(calls < 60, "a boot never came to its end");
        let rig = Rig::timed(Some(Trouble::BootFails { calls })).await;
        if rig.doors.root().join("fuse").exists() {
            // It came to its end before the call that would have failed.
            assert_eq!(rig.own_end().await, Ok(rig.first_end()));
            break;
        }
        if rig.fake.left().is_empty() {
            turned_off += 1;
        } else {
            // The call was one that takes nothing away, such as a look for leftovers.
            assert_eq!(rig.own_end().await, Ok(rig.first_end()), "call {calls}");
        }
    }
    assert!(turned_off > 10, "{turned_off}");
}

#[tokio::test]
async fn a_first_boot_that_was_cut_off_is_done_again() {
    for calls in 0.. {
        assert!(calls < 60, "a boot never came to its end");
        let rig = Rig::timed(Some(Trouble::BootDies { calls })).await;
        if !rig.doors.root().join("blown").exists() {
            break;
        }
        // Whatever stands there by then, nothing but the whole end is taken for one.
        if let Ok(end) = rig.access().own_end(&rig.fake).await {
            assert_eq!((end, rig.real_end()), (rig.first_end(), Some(end)));
        }
        rig.fake.reboot(&rig.provider_id());
        assert_eq!(rig.own_end().await, Ok(rig.first_end()), "call {calls}");
        assert_eq!(rig.files(), [Rig::timer(rig.first_end())], "call {calls}");
    }
}

#[tokio::test]
async fn a_timer_that_is_not_certain_is_no_end() {
    type Break = fn(&Rig, PathBuf, String);
    let breaks: [(&str, Break); 8] = [
        ("UnitFileState", |rig, _, timer| {
            let wants = rig.units().join("timers.target.wants");
            fs::remove_file(wants.join(timer)).expect("disabled");
        }),
        ("ActiveState", |rig, _, _| {
            rig.fake.break_timer(&rig.provider_id());
        }),
        ("NeedDaemonReload", |_, file, _| {
            fs::write(file, "[Timer]\nOnCalendar=daily\n").expect("written");
        }),
        ("DropInPaths", |_, file, _| {
            fs::create_dir(file.with_added_extension("d")).expect("made");
        }),
        ("no timer", |_, file, _| {
            fs::remove_file(file).expect("removed");
        }),
        ("2 timers", |_, file, _| {
            fs::copy(&file, file.with_file_name("anyrig-end-1.timer")).expect("copied");
        }),
        ("its clock says", |rig, _, _| {
            let by = SignedDuration::from_mins(-5);
            rig.fake.set_clock_off(&rig.provider_id(), by);
        }),
        ("ExecStart", |rig, _, _| {
            for folder in ["etc/systemd/system", "loaded"] {
                let unit = rig.doors.root().join(folder).join("anyrig-end.service");
                let text = fs::read_to_string(&unit).expect("read");
                fs::write(unit, text.replace("poweroff", "reboot")).expect("written");
            }
        }),
    ];
    for (says, break_it) in breaks {
        let rig = Rig::timed(None).await;
        let timer = Rig::timer(rig.first_end());
        break_it(&rig, rig.units().join(&timer), timer);
        let why = rig.own_end().await.expect_err(says);
        assert!(why.contains(says), "{says}: {why}");
    }
    let rig = Rig::timed(Some(Trouble::NoTimer)).await;
    let why = rig.own_end().await.expect_err("no timer");
    assert!(why.contains("no timer"), "{why}");
}

/// The answer is cut, or it comes with something else in it.
#[tokio::test]
async fn an_answer_that_cannot_be_read_is_no_end() {
    for busctl in ["#!/bin/sh\nexit 1\n", "#!/bin/sh\necho 's \"loaded\"'\n"] {
        let rig = Rig::timed(None).await;
        let program = rig.doors.root().with_file_name("system/busctl");
        fs::write(program, busctl).expect("written");
        rig.own_end().await.expect_err("unreadable");
    }
    let rig = Rig::timed(None).await;
    rig.fake.end_in_console(&rig.provider_id());
    let refusal = rig.access().own_end(&rig.fake).await.expect_err("gone");
    assert_eq!(refusal.cause, Cause::NoConnection);
    assert!(rig.fake.now() < rig.first_end());
}
