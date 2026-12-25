//! Deleting the folders of pushes on a person's own server. Whatever else stands there has to stay as it is.
//!
//! The scripts see only the processes of the test here. Another program of this computer, such as a browser that hides
//! where it works, would keep every folder from being deleted.

use std::{
    fs,
    os::unix::fs::symlink,
    path::{Path, PathBuf},
    process::Command,
};

use anyrig_access::{Cleaned, Folder, KeptFolder, Stands, Target};
use anyrig_base::stop::Asked;
use anyrig_fake::Setup;
use anyrig_types::cause::{Cause, Refusal};

use crate::copies::{Copies, Tree, assert_cause, names, text, tree, write};

/// Copies on a server where a clean can tell who works in a folder.
pub(crate) async fn ready() -> Copies {
    let copies = Copies::new().await;
    let setup = Setup {
        sees: true,
        ..Setup::default()
    };
    copies.rig.doors.show_its_own(0);
    copies.rig.doors.set_up(0, &setup);
    copies.write(&[("a", "one"), ("b/c", "one")]);
    copies.push().await.expect("pushed");
    copies
}

impl Copies {
    /// A look at these folders, or at all of them, at the processes that are there now.
    pub(crate) async fn folders(&self, names: &[&str]) -> Vec<Folder> {
        self.rig.doors.show_its_own(0);
        let names: Vec<_> = names.iter().map(|name| (*name).to_owned()).collect();
        self.rig.host().folders(&names).await.expect("asked")
    }

    pub(crate) async fn folder(&self, name: &str) -> Folder {
        self.folders(&[name]).await.remove(0)
    }

    /// Cleans it as the look before has found it.
    pub(crate) async fn clean(&self, folder: &Folder) -> Cleaned {
        self.rig.doors.show_its_own(0);
        self.rig.host().clean(folder).await.expect("asked")
    }

    /// Cleans it although the look says that it stays, as somebody would who does not ask first.
    pub(crate) async fn clean_anyway(&self, name: &str) -> Option<Refusal> {
        let folder = Folder {
            stays: None,
            ..self.folder(name).await
        };
        self.clean(&folder).await.problem
    }
}

/// What stands in this computer's own folder there and is not from a push, by its name.
fn make_others(copies: &Copies) -> Vec<(&'static str, KeptFolder)> {
    let work = copies.there("work");
    let elsewhere = copies.there("elsewhere");
    write(&elsewhere.join("file"), "a person's own");
    // A person made it.
    write(&work.join("mine/file"), "a person's own");
    // It has a copy of the marks of another folder, or a link to them.
    let copied = Command::new("cp")
        .arg("-r")
        .args([work.join(".app.anyrig"), work.join(".marked.anyrig")])
        .status();
    assert!(copied.expect("cp starts").success());
    write(&work.join("marked/file"), "a person's own");
    write(&work.join("linked/file"), "a person's own");
    symlink(".app.anyrig", work.join(".linked.anyrig")).expect("a link");
    // Links to a folder, to the pushed one, and to nothing.
    symlink(&elsewhere, work.join("way-out")).expect("a link");
    symlink("app", work.join("way-in")).expect("a link");
    symlink("/no/where", work.join("nowhere")).expect("a link");
    write(&work.join("it's a \"name\" $HOME `x` *"), "a file");
    vec![
        ("mine", KeptFolder::NotOurs),
        ("marked", KeptFolder::NotOurs),
        ("linked", KeptFolder::NotOurs),
        ("way-out", KeptFolder::Link),
        ("way-in", KeptFolder::Link),
        ("nowhere", KeptFolder::Link),
        ("it's a \"name\" $HOME `x` *", KeptFolder::NotOurs),
    ]
}

/// Everything in the home there but the folder of the push, and what lies beside that.
fn but_the_push(copies: &Copies) -> Tree {
    let app = PathBuf::from(copies.app());
    let beside = app.with_file_name(".app.anyrig");
    let mut all = tree(&copies.rig.doors.home());
    all.retain(|path, _| !path.starts_with(&app) && !path.starts_with(&beside));
    all
}

#[tokio::test]
async fn only_the_folder_of_a_push_goes() {
    let copies = ready().await;
    let others = make_others(&copies);
    // Names that a line or a word of a shell could be torn at, and the folder of another computer.
    let work = copies.there("work");
    for name in ["a\nb", "\n", "-rf", " ", ".hidden", "x\n/app"] {
        write(&work.join(name).join("file"), "a person's own");
    }
    let other = work.with_file_name("node_of_another");
    write(&other.join("app/file"), "another computer's");
    let before = but_the_push(&copies);

    let all = copies.folders(&[]).await;
    let find = |name: &str| all.iter().find(|one| one.name == name);
    for (name, why) in &others {
        assert_eq!(find(name).expect(name).stays, Some(*why), "{name}");
    }
    let may_go: Vec<_> = all.iter().filter(|one| one.stays.is_none()).collect();
    let [app] = may_go[..] else {
        panic!("{may_go:?}");
    };
    assert_eq!((app.name.as_str(), app.has_more), ("app", false));
    assert!(app.kib.is_some() && app.pushed_at.is_some());
    // Also when nobody listens to what the look says.
    for one in all.iter().filter(|one| one.name != "app") {
        let anyway = Folder {
            stays: None,
            ..one.clone()
        };
        let problem = copies.clean(&anyway).await.problem;
        assert_eq!(
            problem.expect(&one.name).cause,
            Cause::InTheWay,
            "{}",
            one.name
        );
    }
    assert_eq!(but_the_push(&copies), before);
    copies.assert_the_new_one_stands_beside(&before);

    assert_eq!(copies.clean(app).await.problem, None);
    assert_eq!(but_the_push(&copies), before, "nothing else has changed");
    assert!(!work.join("app").exists() && !work.join(".app.anyrig").exists());
}

impl Copies {
    fn assert_the_new_one_stands_beside(&self, others: &Tree) {
        assert!(!others.is_empty());
        assert_eq!(tree(&self.there("work/app")), tree(&self.here("app")));
    }
}

/// Such as when a folder came with all its marks from another server, or from the copy of a home.
#[tokio::test]
async fn a_mark_that_names_anything_else_is_none() {
    let copies = ready().await;
    let mark = copies.there("work/.app.anyrig/owner");
    let whole = text(&mark);
    let lines: Vec<_> = whole.lines().collect();
    assert_eq!(lines.len(), 5, "{whole}");
    // The fourth one is the time of the push, and that says nothing about whose it is.
    let mut wrong: Vec<_> = [0, 1, 2, 4]
        .into_iter()
        .map(|at| {
            let mut lines = lines.clone();
            let other = format!("{}x", lines[at]);
            lines[at] = &other;
            lines.join("\n") + "\n"
        })
        .collect();
    wrong.extend([String::new(), lines[..4].join("\n")]);
    for text in wrong {
        write(&mark, &text);
        assert_eq!(
            copies.folder("app").await.stays,
            Some(KeptFolder::NotOurs),
            "{text}"
        );
        let problem = copies.clean_anyway("app").await.expect("it stays");
        assert_eq!(problem.cause, Cause::InTheWay, "{text}");
        assert_eq!(tree(&copies.there("work/app")), tree(&copies.here("app")));
    }
    write(&mark, &whole);
    assert_eq!(copies.clean_anyway("app").await, None);
}

#[tokio::test]
async fn a_way_elsewhere_is_no_name() {
    let copies = ready().await;
    let before = tree(&copies.rig.doors.home());
    let long = "x".repeat(10_000);
    let host = copies.rig.host();
    for name in [
        "../app", "..", ".", "", "/etc", "a/b", "-rf", "a\nb", "a\0b", &long,
    ] {
        let asked = host.folders(&[name.to_owned()]).await;
        assert_cause(asked, Cause::Usage);
        // The look before could have been a lie of the server.
        let lie = Folder {
            path: format!("{}/{name}", copies.there("work").display()),
            name: name.to_owned(),
            stays: None,
            ..copies.folder("app").await
        };
        copies.rig.doors.show_its_own(0);
        if let Ok(cleaned) = host.clean(&lie).await {
            let is_there = Path::new(&lie.path).exists();
            assert!(cleaned.problem.is_some() || !is_there, "{name:?}");
        }
        assert_eq!(tree(&copies.rig.doors.home()), before, "{name:?}");
    }
    let gone = copies.folder("never there").await;
    assert_eq!(gone.stays, Some(KeptFolder::Gone));
}

/// The look has agreed to it, and by the time of the delete another one stands there.
#[tokio::test]
async fn a_folder_that_changed_after_the_look_stays() {
    let copies = ready().await;
    let (app, elsewhere) = (copies.there("work/app"), copies.there("elsewhere"));
    write(&elsewhere.join("file"), "a person's own");
    let looked = copies.folder("app").await;
    assert_eq!(looked.stays, None);
    let aside = copies.there("aside");
    fs::rename(&app, &aside).expect("moved");

    symlink(&elsewhere, &app).expect("a link");
    let problem = copies.clean(&looked).await.problem.expect("it stays");
    assert_eq!(problem.cause, Cause::InTheWay, "{problem:?}");
    assert_eq!(text(&elsewhere.join("file")), "a person's own");
    fs::remove_file(&app).expect("removed");

    write(&app.join("file"), "a person's own");
    let problem = copies.clean(&looked).await.problem.expect("it stays");
    assert_eq!(problem.cause, Cause::InTheWay, "{problem:?}");
    assert_eq!(text(&app.join("file")), "a person's own");
    assert_eq!(names(&aside), ["a", "b"]);

    // The folder above is a link now, so the same path leads elsewhere.
    fs::remove_dir_all(&app).expect("removed");
    fs::rename(&aside, &app).expect("moved");
    let work = copies.there("work");
    let moved = copies.there("moved");
    fs::rename(&work, &moved).expect("moved");
    symlink(&moved, &work).expect("a link");
    let problem = copies.clean(&looked).await.problem.expect("it stays");
    assert_eq!(problem.cause, Cause::InTheWay, "{problem:?}");
    assert_eq!(names(&moved.join("app")), ["a", "b"]);
}

/// A delete takes the links in a folder, and never what they lead to.
#[tokio::test]
async fn a_link_in_the_folder_leads_the_delete_nowhere() {
    let copies = ready().await;
    let (app, elsewhere) = (copies.there("work/app"), copies.there("elsewhere"));
    write(&elsewhere.join("deep/file"), "a person's own");
    symlink(&elsewhere, app.join("out")).expect("a link");
    symlink("../../../elsewhere/deep", app.join("b/out")).expect("a link");
    let looked = copies.folder("app").await;
    assert!(looked.has_more && looked.stays.is_none(), "{looked:?}");
    assert_eq!(copies.clean(&looked).await.problem, None);
    assert!(!app.exists());
    assert_eq!(text(&elsewhere.join("deep/file")), "a person's own");
}

#[tokio::test]
async fn a_clean_forgets_the_push_and_the_next_one_begins_anew() {
    let copies = ready().await;
    let looked = copies.folder("app").await;
    assert_eq!(copies.clean(&looked).await.problem, None);
    let work = format!("~/work/{}", copies.rig.node);
    let stands = copies.rig.host().stands().await.expect("it is known");
    assert_eq!(stands, Stands::AtWork(work));
    let ran = copies
        .run(None)
        .await
        .expect("it runs in the folder of this computer");
    assert_eq!(Path::new(&ran), copies.there("work"));
    // Once more is no error.
    let looked = copies.folder("app").await;
    assert_eq!(looked.stays, Some(KeptFolder::Gone));
    assert_eq!(copies.clean(&looked).await.problem, None);
    copies.push().await.expect("pushed");
    copies.assert_the_new_one_stands("after a clean");
}

/// Whatever comes first, no half of a folder is ever left.
#[tokio::test]
async fn cleans_and_a_push_at_the_same_moment_do_not_meet() {
    let copies = ready().await;
    for _ in 0..4 {
        copies.push().await.expect("pushed");
        let looked = copies.folder("app").await;
        assert_eq!(looked.stays, None);
        let host = copies.rig.host();
        copies.rig.doors.show(0, &[], None);
        let (one, two, pushed) =
            tokio::join!(host.clean(&looked), host.clean(&looked), copies.push());
        pushed.expect("pushed");
        for cleaned in [one, two] {
            let problem = cleaned.expect("asked").problem;
            assert!(problem.is_none_or(|why| why.cause == Cause::InTheWay));
        }
        let app = copies.there("work/app");
        if app.exists() {
            copies.assert_the_new_one_stands("a push after a clean");
            assert_eq!(
                copies.run(None).await.expect("it runs"),
                app.display().to_string()
            );
        } else {
            assert_eq!(names(&copies.there("work")), [""; 0]);
            copies.run(None).await.expect("it runs in the work folder");
        }
    }
}

/// The delete is killed at each of its programs, or cannot finish. Whoever comes next goes on with it, and a push
/// puts its files there whole.
#[tokio::test]
async fn a_delete_that_broke_off_is_finished() {
    for (next, at) in [
        ("clean", 1),
        ("push", 1),
        ("clean", 2),
        ("push", 2),
        ("clean", 3),
    ] {
        let what = format!("{next} after {at}");
        let copies = ready().await;
        write(&copies.there("elsewhere/file"), "a person's own");
        let count = copies.there("../count");
        for name in ["mv", "rm"] {
            copies.program(
                name,
                &format!(
                    "case $* in *placing*|*.gone-*) echo >>'{0}'; \
                     [ $(wc -l <'{0}') -eq {at} ] && kill -9 $PPID;; esac\nexec \"$real\" \"$@\"",
                    count.display()
                ),
            );
        }
        let looked = copies.folder("app").await;
        let problem = copies.clean(&looked).await.problem;
        assert_eq!(problem.expect(&what).cause, Cause::CannotTell, "{what}");
        for name in ["mv", "rm"] {
            copies.no_program(name);
        }
        if next == "push" {
            copies.push().await.expect(&what);
            copies.assert_the_new_one_stands(&what);
        } else {
            let looked = copies.folder("app").await;
            let cleaned = copies.clean(&looked).await;
            assert!(cleaned.problem.is_none(), "{what}: {looked:?} {cleaned:?}");
            assert!(!copies.there("work/app").exists(), "{what}");
            let looked = copies.folder("app").await;
            assert_eq!(looked.stays, Some(KeptFolder::Gone), "{what}");
        }
        assert_eq!(text(&copies.there("elsewhere/file")), "a person's own");
    }
}

/// A folder that a push was told to take has no mark of a clean, and a file that cannot be deleted is told.
#[tokio::test]
async fn what_a_push_did_not_make_and_what_cannot_be_deleted_is_told() {
    use std::os::unix::fs::PermissionsExt;
    let copies = ready().await;
    write(&copies.there("work/theirs/file"), "a person's own");
    let path = format!("~/{}", copies.app().replace("/app", "/theirs"));
    let target = Target {
        folder: Some(path.as_ref()),
        overwrites: true,
    };
    copies
        .push_with("app", target, &Asked::default())
        .await
        .expect("pushed");
    let looked = copies.folder("theirs").await;
    assert!(
        looked.has_more || looked.stays.is_some(),
        "the person's file is told before it goes: {looked:?}"
    );

    copies.push().await.expect("pushed");
    let set = |mode| {
        let folder = copies.there("work/app/b");
        fs::set_permissions(folder, fs::Permissions::from_mode(mode))
    };
    set(0o500).expect("set");
    let looked = copies.folder("app").await;
    let problem = copies.clean(&looked).await.problem.expect("it cannot");
    assert_eq!(problem.cause, Cause::CannotTell, "{problem:?}");
    let left = copies.there("work/.app.anyrig/placing/gone/b");
    fs::set_permissions(left, fs::Permissions::from_mode(0o700)).expect("set");
    let looked = copies.folder("app").await;
    assert_eq!(copies.clean(&looked).await.problem, None);
}
