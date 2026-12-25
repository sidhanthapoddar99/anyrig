//! A folder of a push stays while somebody works in it, while another disk is in it, and when it is another user's.

use std::{
    fs,
    path::Path,
    process::{Child, Command, Stdio},
};

use anyrig_access::{Folder, KeptFolder};
use anyrig_fake::Setup;
use anyrig_types::cause::Cause;

use crate::{
    cleaning::ready,
    copies::{Copies, tree, write},
};

/// A program of a person that works in a folder.
struct Worker(Child);

impl Worker {
    fn new(copies: &Copies, folder: &Path) -> Self {
        // The mark of the doors, so that the scripts there see it.
        let doors = copies.rig.doors.proc(0);
        let doors = doors.ancestors().nth(2).expect("the folder of all doors");
        let mut sleep = Command::new("sleep");
        sleep.arg("300").current_dir(folder);
        sleep.env("ANYRIG_TEST_DOORS", doors).stdin(Stdio::null());
        Self(sleep.spawn().expect("sleep starts"))
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[tokio::test]
async fn a_folder_in_use_stays() {
    let copies = ready().await;
    let app = copies.there("work/app");
    let looked = copies.folder("app").await;
    for folder in [app.clone(), app.join("b")] {
        // It began after the look.
        let worker = Worker::new(&copies, &folder);
        let problem = copies.clean(&looked).await.problem.expect("it stays");
        assert_eq!(problem.cause, Cause::InTheWay, "{problem:?}");
        assert_eq!(copies.folder("app").await.stays, Some(KeptFolder::Used));
        copies.assert_the_new_one_stands("in use");
        drop(worker);
    }
    // One beside it, whose path begins with the same letters, is no reason.
    let beside = copies.there("work/app-2");
    fs::create_dir(&beside).expect("made");
    let _worker = Worker::new(&copies, &beside);
    assert_eq!(copies.folder("app").await.stays, None);

    // A run whose end nobody saw is one too, and nobody has to look at the processes for that.
    let is_like = |sees| {
        let setup = Setup {
            sees,
            ..Setup::default()
        };
        copies.rig.doors.set_up(0, &setup);
        copies.rig.doors.cut();
    };
    is_like(false);
    let run = copies.rig.lose("echo up; sleep 300", None).await;
    is_like(true);
    let looked = copies.folder("app").await;
    assert_eq!(looked.stays, Some(KeptFolder::Run));
    assert!(copies.clean(&looked).await.problem.is_some());
    assert!(
        copies.clean_anyway("app").await.is_some(),
        "its process works there"
    );
    copies.assert_the_files_stand();
    is_like(false);
    copies.rig.host().stop_run(&run).await.expect("asked");
    is_like(true);
    assert_eq!(copies.clean_anyway("app").await, None);
    assert!(!app.exists() && beside.exists());
}

/// Such as a browser, which keeps to itself where it works. Nobody can tell then, so everything stays.
#[tokio::test]
async fn a_program_that_does_not_say_where_it_works_may_work_there() {
    let copies = ready().await;
    let looked = copies.folder("app").await;
    let mine = fs::read_to_string("/proc/self/loginuid").unwrap_or_default();
    let mine = mine.trim();
    // Without a number of its own login a script cannot tell who belongs to another one.
    let tells = !matches!(mine, "" | "4294967295");
    let system = Some("4294967295");
    for (stat, login, may_go) in [
        ("77 (browser) S 1 77", Some(mine), false),
        ("77 (browser) S 1 77", None, false),
        ("77 (a) sshd) S 1 77", Some(mine), false),
        ("77 (browser) S 1 77", system, tells),
        ("77 (browser) Z 1 77", Some(mine), true),
        ("77 (sshd-session) S 1 77", Some(mine), true),
    ] {
        copies.rig.doors.show_its_own(0);
        let its = copies.rig.doors.proc(0).join("77");
        write(&its.join("stat"), &format!("{stat}\n"));
        // It is no link here, so reading where it leads fails.
        write(&its.join("cwd"), "");
        if let Some(login) = login {
            write(&its.join("loginuid"), login);
        }
        let host = copies.rig.host();
        let folders = host.folders(&["app".to_owned()]).await.expect("asked");
        let stays = (!may_go).then_some(KeptFolder::Used);
        assert_eq!(folders[0].stays, stays, "{stat} {login:?}");
        if !may_go {
            let problem = host.clean(&looked).await.expect("asked").problem;
            assert_eq!(problem.expect("it stays").cause, Cause::InTheWay, "{stat}");
            copies.assert_the_files_stand();
        }
    }
}

impl Copies {
    fn assert_the_files_stand(&self) {
        assert_eq!(tree(&self.there("work/app")), tree(&self.here("app")));
    }
}

/// What the kernel says of the disks there comes with its odd letters written as numbers.
#[tokio::test]
async fn a_folder_with_another_disk_in_it_stays() {
    let copies = ready().await;
    let app = copies.there("work/app");
    let its = copies.rig.doors.proc(0).join("self");
    let show = |place: &str| {
        copies.rig.doors.show_its_own(0);
        fs::remove_file(&its).expect("removed");
        fs::create_dir(&its).expect("made");
        fs::copy("/proc/self/stat", its.join("stat")).expect("copied");
        let line = format!("36 35 98:0 / {place} rw,noatime master:1 - ext4 /dev/x rw\n");
        fs::write(its.join("mountinfo"), line).expect("written");
    };
    let host = copies.rig.host();
    let look = || async {
        host.folders(&["app".to_owned()])
            .await
            .expect("asked")
            .remove(0)
    };
    for place in [
        app.display().to_string(),
        format!("{}/b", app.display()),
        format!("{}/a\\040disk\\011here", app.display()),
    ] {
        show(&place);
        let looked = look().await;
        assert_eq!(looked.stays, Some(KeptFolder::Disk), "{place}");
        let anyway = Folder {
            stays: None,
            ..looked
        };
        let cleaned = host.clean(&anyway).await.expect("asked");
        assert!(cleaned.problem.is_some(), "{place}");
        copies.assert_the_new_one_stands(&place);
    }
    show(&format!("{}-2", app.display()));
    assert_eq!(look().await.stays, None);
}

/// Somebody else's folder, as far as one user of this computer can play two: the server says another number for
/// whoever asks.
#[tokio::test]
async fn a_folder_of_another_user_stays() {
    let copies = ready().await;
    copies.program(
        "id",
        "case $1 in -u) echo 12345;; *) exec \"$real\" \"$@\";; esac",
    );
    assert_eq!(copies.folder("app").await.stays, Some(KeptFolder::NotYours));
    assert!(copies.clean_anyway("app").await.is_some());
    copies.assert_the_new_one_stands("of another user");
}
