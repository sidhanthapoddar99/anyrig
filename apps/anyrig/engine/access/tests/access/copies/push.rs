//! What arrives, what is removed, and what stays.

use std::{
    ffi::OsString,
    fs,
    os::unix::{ffi::OsStringExt, fs::PermissionsExt},
    path::Path,
};

use anyrig_access::Target;
use anyrig_types::{cause::Cause, record::CopyOutcome};

use super::{Copies, Thing, assert_cause, link, names, set_time, text, time, tree, write};

fn to(folder: &str) -> Target<'_> {
    Target {
        folder: Some(folder.as_ref()),
        overwrites: false,
    }
}

fn over(folder: &str) -> Target<'_> {
    Target {
        overwrites: true,
        ..to(folder)
    }
}

/// Every name that a file can have, every kind of content, run bits, links and times.
#[tokio::test]
async fn files_arrive_byte_for_byte() {
    let copies = Copies::new().await;
    let mut odd = vec![
        OsString::from("two words"),
        "it's \"quoted\" `echo no` $(echo no) $HOME \\n %s * ?".into(),
        "line\nbreak".into(),
        "\nfirst".into(),
        "last\n".into(),
        "-rf".into(),
        "--".into(),
        "東京".into(),
        "~".into(),
        "\\".into(),
        "x".repeat(255).into(),
    ];
    // A Mac takes only names that are text.
    if cfg!(target_os = "linux") {
        odd.push(OsString::from_vec(vec![0xff, 0xfe, b'\t', 1, 0x80]));
    }
    let app = copies.here("app");
    for name in &odd {
        let folder = app.join("folder").join(name).join(name);
        fs::create_dir_all(&folder).expect("made");
        fs::write(folder.join(name), name.as_encoded_bytes()).expect("written");
        fs::write(app.join(name), "at the top").expect("written");
    }
    let every_byte: Vec<u8> = (0..=255).cycle().take(300_000).collect();
    fs::write(app.join("bytes"), &every_byte).expect("written");
    fs::write(app.join("block"), &every_byte[..512]).expect("written");
    fs::write(app.join("empty"), "").expect("written");
    fs::write(app.join("run"), "#!/bin/sh\necho it runs\n").expect("written");
    fs::set_permissions(app.join("run"), fs::Permissions::from_mode(0o755)).expect("set");
    fs::create_dir_all(app.join("nothing/in it")).expect("made");
    link("bytes", &app.join("inside"));
    link("/no/where", &app.join("nowhere"));
    link(&"deep/".repeat(40), &app.join("long"));
    set_time(&app.join("bytes"), 86_400);

    let pushed = copies.push().await.expect("pushed");
    assert_eq!(tree(&copies.there("work/app")), tree(&app));
    assert_eq!(Path::new(&pushed.to), copies.there("work/app"));
    assert_eq!(time(&copies.there("work/app/bytes")), 86_400);
    assert_eq!(pushed.files, 2 * odd.len() as u64 + 4 + 3);
    copies.assert_only_the_list_is_left();

    // The same once more, and again the other way.
    set_time(&copies.there("work/app/empty"), 1);
    copies.push().await.expect("pushed");
    assert_eq!(tree(&copies.there("work/app")), tree(&app));
    assert_eq!(time(&copies.there("work/app/empty")), 1);
    let pulled = copies.pull(".", "back").await.expect("pulled");
    let mut expected = tree(&app);
    expected.remove(Path::new("nowhere"));
    assert_eq!(tree(&copies.here("back")), expected);
    assert_eq!(time(&copies.here("back/bytes")), 86_400);
    let left_out: Vec<_> = pulled
        .left_out
        .iter()
        .map(|one| one.path.as_str())
        .collect();
    assert_eq!(left_out, ["nowhere"]);

    let (record, copy) = copies.records().swap_remove(0);
    assert_eq!(record.project.as_deref(), Some("loom"));
    assert_eq!(
        (record.name.as_str(), copy.outcome),
        ("app", Some(CopyOutcome::Whole))
    );
    assert_eq!(
        (copy.files, copy.bytes),
        (Some(pushed.files), Some(pushed.bytes))
    );
    assert_eq!((copy.from, copy.to), (app.display().to_string(), pushed.to));
    assert!(copy.ended_at.is_some());
}

#[tokio::test]
async fn a_second_push_changes_only_what_is_different() {
    let copies = Copies::new().await;
    copies.write(&[
        ("same", "same"),
        ("deep/same", "same"),
        ("changed", "one"),
        ("grown", "one"),
        ("gone", "one"),
        ("dir/gone", "one"),
        ("dir/deep/gone", "one"),
        ("mixed/gone", "one"),
        ("to-folder", "a file"),
        ("to-file/a", "one"),
        ("to-file/b/c", "one"),
        ("mode", "same"),
    ]);
    let app = copies.here("app");
    link("same", &app.join("soft"));
    link("same", &app.join("soft-gone"));
    copies.push().await.expect("pushed");
    let there = copies.there("work/app");
    for name in ["same", "deep/same", "changed", "grown", "mode"] {
        set_time(&there.join(name), 1000);
    }
    // What a command has made there.
    write(&there.join("out/result"), "a result");
    write(&there.join("mixed/result"), "a result");

    copies.write(&[
        ("changed", "two"),
        ("grown", "one and more"),
        ("new/file", "new"),
    ]);
    set_time(&app.join("changed"), 500);
    fs::set_permissions(app.join("mode"), fs::Permissions::from_mode(0o755)).expect("set");
    for path in ["gone", "soft-gone", "to-folder", "soft"] {
        fs::remove_file(app.join(path)).expect("removed");
    }
    for path in ["dir", "mixed", "to-file"] {
        fs::remove_dir_all(app.join(path)).expect("removed");
    }
    copies.write(&[("to-folder/x", "in a folder"), ("to-file", "a file")]);
    link("changed", &app.join("soft"));

    let pushed = copies.push().await.expect("pushed");
    let mut expected = tree(&app);
    let result = Thing::File(b"a result".to_vec(), false);
    for folder in ["out", "mixed"] {
        expected.insert(folder.into(), Thing::Folder);
        expected.insert(format!("{folder}/result").into(), result.clone());
    }
    assert_eq!(tree(&there), expected);
    assert_eq!(pushed.removed, 7);
    for name in ["same", "deep/same"] {
        assert_eq!(time(&there.join(name)), 1000, "{name} was not touched");
    }
    // A build goes by the times, so what is new there is newer than what was built.
    for name in ["changed", "grown", "new/file", "mode"] {
        assert!(time(&there.join(name)) > 1_000_000, "{name} is new");
    }
    copies.assert_only_the_list_is_left();
}

#[tokio::test]
async fn nothing_is_changed_through_a_link() {
    let copies = Copies::new().await;
    copies.write(&[
        ("a/one", "one"),
        ("a/two", "two"),
        ("b", "b"),
        ("c/deep/x", "x"),
    ]);
    copies.push().await.expect("pushed");
    let there = copies.there("work/app");
    // Somebody moved the folders away, and the links lead to where the same names are.
    for (name, path) in [("away", "a"), ("far", "c/deep")] {
        fs::rename(there.join(path), copies.there(name)).expect("moved");
        link(
            copies.there(name).to_str().expect("text"),
            &there.join(path),
        );
    }
    // One of them is not pushed any more, and the other one changes.
    fs::remove_dir_all(copies.here("app/a")).expect("removed");
    copies.write(&[("c/deep/x", "changed")]);
    let refusal = assert_cause(copies.push().await, Cause::InTheWay);
    assert!(refusal.message.contains("c/deep"), "{refusal:?}");
    assert_eq!(text(&copies.there("far/x")), "x");

    copies.push_to(over(&copies.app())).await.expect("pushed");
    assert_eq!(text(&there.join("c/deep/x")), "changed");
    assert_eq!(text(&copies.there("far/x")), "x");
    copies.push().await.expect("pushed");
    assert_eq!(names(&copies.there("away")), ["one", "two"]);
    assert_eq!(
        names(&there),
        ["a", "b", "c"],
        "the link is not from a push"
    );
}

/// The content is the same, and still it has to arrive where the link was.
#[tokio::test]
async fn a_folder_that_became_a_link_is_not_compared_through() {
    let copies = Copies::new().await;
    copies.write(&[("a/one", "one")]);
    copies.push().await.expect("pushed");
    let there = copies.there("work/app");
    fs::rename(there.join("a"), copies.there("away")).expect("moved");
    link("../../away", &there.join("a"));
    copies.push_to(over(&copies.app())).await.expect("pushed");
    assert_eq!(tree(&there), tree(&copies.here("app")));
    assert_eq!(text(&copies.there("away/one")), "one");
}

#[tokio::test]
async fn what_no_push_has_put_there_is_not_written_over() {
    let copies = Copies::new().await;
    copies.write(&[("a", "mine")]);
    write(&copies.there("work/app/a"), "theirs");
    write(&copies.there("work/app/result"), "a result");
    let refusal = assert_cause(copies.push().await, Cause::InTheWay);
    assert!(refusal.fix.contains("--overwrite"), "{refusal:?}");
    assert_eq!(copies.records(), []);
    assert_eq!(names(&copies.there("work")), ["app"]);

    copies
        .push_to(over(&format!("~/{}", copies.app())))
        .await
        .expect("pushed");
    assert_eq!(text(&copies.there("work/app/a")), "mine");
    // From now on it is a folder of ours, and what the command made still stays.
    copies.write(&[("b", "mine")]);
    fs::remove_file(copies.here("app/a")).expect("removed");
    copies.push().await.expect("pushed");
    assert_eq!(names(&copies.there("work/app")), ["b", "result"]);

    // A command made a file, and now one of the same name is pushed.
    copies.write(&[("result", "mine"), ("c", "c")]);
    let refusal = assert_cause(copies.push().await, Cause::InTheWay);
    assert!(refusal.message.contains("result"), "{refusal:?}");
    assert_eq!(names(&copies.there("work/app")), ["b", "result"]);
    copies.assert_only_the_list_is_left();
    copies.write(&[("result", "a result")]);
    copies
        .push()
        .await
        .expect("the same content is in nobody's way");
    // Over it nothing is ever removed, also not what a push has put there.
    fs::remove_file(copies.here("app/b")).expect("removed");
    copies.push_to(over(&copies.app())).await.expect("pushed");
    assert_eq!(names(&copies.there("work/app")), ["b", "c", "result"]);
    copies.push().await.expect("pushed");
    assert_eq!(names(&copies.there("work/app")), ["c", "result"]);
}

#[tokio::test]
async fn a_folder_with_things_of_a_command_never_makes_room_for_a_file() {
    let copies = Copies::new().await;
    copies.write(&[("a", "one"), ("src/b", "one")]);
    copies.push().await.expect("pushed");
    fs::remove_dir_all(copies.here("app/src")).expect("removed");
    copies.write(&[("a", "two")]);
    // One folder is the command's own, and in the other it has put something beside what was pushed.
    for name in ["build", "src"] {
        let made = copies.there("work/app").join(name).join("out");
        write(&made, "built");
        copies.write(&[(name, "a file")]);
        for target in [Target::default(), over(&copies.app())] {
            let refusal = assert_cause(copies.push_to(target).await, Cause::InTheWay);
            assert!(refusal.message.contains(name), "{refusal:?}");
            assert_eq!(text(&made), "built");
            assert_eq!(text(&copies.there("work/app/a")), "one");
            assert_eq!(text(&copies.there("work/app/src/b")), "one");
        }
        fs::remove_file(copies.here("app").join(name)).expect("removed");
        fs::remove_file(&made).expect("removed");
    }
    copies.write(&[("src", "a file")]);
    copies.push().await.expect("nothing of a command is in it");
    assert_eq!(text(&copies.there("work/app/src")), "a file");
}

/// What is there now is another folder with the same name.
#[tokio::test]
async fn a_folder_that_was_made_again_is_not_ours() {
    let copies = Copies::new().await;
    copies.write(&[("a", "one"), ("b", "one")]);
    copies.push().await.expect("pushed");
    let there = copies.there("work/app");
    fs::rename(&there, copies.there("old")).expect("moved");
    write(&there.join("a"), "theirs");
    fs::remove_file(copies.here("app/a")).expect("removed");
    assert_cause(copies.push().await, Cause::InTheWay);
    assert_eq!(text(&there.join("a")), "theirs");
    fs::remove_dir_all(&there).expect("removed");
    copies.push().await.expect("nothing is there any more");
    assert_eq!(names(&there), ["b"]);
}

#[tokio::test]
async fn a_target_may_be_a_link_or_empty_or_the_home() {
    let copies = Copies::new().await;
    copies.write(&[("a", "one")]);
    set_time(&copies.here("app/a"), 1000);
    fs::create_dir_all(copies.there("disk/real")).expect("made");
    link("disk/real", &copies.there("link"));
    let pushed = copies.push_to(to("~/link")).await.expect("pushed");
    assert_eq!(Path::new(&pushed.to), copies.there("disk/real"));
    assert_eq!(names(&copies.there("disk")), [".real.anyrig", "real"]);
    assert_eq!(time(&copies.there("disk/real/a")), 1000);

    link("no/where", &copies.there("dangling"));
    write(&copies.there("file"), "a file");
    for target in ["dangling", "file", "file/below", "dangling/below"] {
        assert_cause(copies.push_to(to(target)).await, Cause::InTheWay);
    }
    assert_cause(copies.push_to(to("no/../../up")).await, Cause::Usage);
    assert_cause(copies.push_to(to("a\nb")).await, Cause::Usage);
    assert_cause(copies.push_to(to("/proc/nothing")).await, Cause::NoFolder);
    assert_cause(copies.push_to(to("~")).await, Cause::InTheWay);
    copies.push_to(to("new/and/deep er")).await.expect("pushed");
    assert_eq!(text(&copies.there("new/and/deep er/a")), "one");
    assert!(!copies.there("no").exists());
}

/// Nothing can be made beside it there, as with a disk of its own.
#[tokio::test]
async fn a_folder_alone_keeps_the_list_inside() {
    let copies = Copies::new().await;
    copies.write(&[("a", "one"), ("b/c", "one")]);
    let disk = copies.there("disk");
    fs::create_dir_all(disk.join("app")).expect("made");
    let set = |mode| fs::set_permissions(&disk, fs::Permissions::from_mode(mode)).expect("set");
    set(0o555);
    copies.push_to(to("disk/app")).await.expect("pushed");
    copies.write(&[("a", "two")]);
    fs::remove_dir_all(copies.here("app/b")).expect("removed");
    copies.push_to(to("disk/app")).await.expect("pushed");
    assert_eq!(names(&disk.join("app")), [".anyrig-copy", "a"]);
    assert_eq!(text(&disk.join("app/a")), "two");
    copies.pull(".", "back").await.expect("pulled");
    assert_eq!(names(&copies.here("back")), ["a"]);
    set(0o755);
    // The list stays where it is, although there is room beside it now.
    copies.push_to(to("disk/app")).await.expect("pushed");
    assert_eq!(names(&disk), ["app"]);
}

#[tokio::test]
async fn one_file_goes_to_the_others() {
    let copies = Copies::new().await;
    copies.write(&[("a", "one"), ("b/c", "one"), (".env", "secret")]);
    copies.push().await.expect("pushed");
    copies.write(&[("a", "two"), ("b/c", "two")]);
    let send = async |path: &str| {
        let asked = anyrig_base::stop::Asked::default();
        copies.push_with(path, Target::default(), &asked).await
    };
    let pushed = send("app/a").await.expect("pushed");
    assert_eq!((pushed.files, pushed.removed), (1, 0));
    assert_eq!(text(&copies.there("work/app/a")), "two");
    assert_eq!(text(&copies.there("work/app/b/c")), "one");
    assert_cause(send("app/.env").await, Cause::Usage);
    // The list still knows the others.
    fs::remove_dir_all(copies.here("app/b")).expect("removed");
    copies.push().await.expect("pushed");
    assert_eq!(names(&copies.there("work/app")), ["a"]);
}

/// Two projects of one name would replace each other in silence.
#[tokio::test]
async fn another_folder_of_the_same_name_is_refused() {
    let copies = Copies::new().await;
    copies.write(&[("a", "one")]);
    copies.push().await.expect("pushed");
    write(&copies.here("other/app/b"), "two");
    let asked = anyrig_base::stop::Asked::default();
    let pushed = copies
        .push_with("other/app", Target::default(), &asked)
        .await;
    let refusal = assert_cause(pushed, Cause::InTheWay);
    assert!(refusal.fix.contains(&copies.app()), "{refusal:?}");
    let pushed = copies
        .push_with("other/app", to(&copies.app()), &asked)
        .await;
    assert_eq!(pushed.expect("it was named").removed, 1);
    assert_eq!(names(&copies.there("work/app")), ["b"]);
}

/// A look tells the same as the push, and leaves no trace.
#[tokio::test]
async fn a_look_changes_nothing() {
    let copies = Copies::new().await;
    copies.write(&[("a", "one"), ("b", "four")]);
    let picked = || anyrig_access::Picked::of(&copies.here("app")).expect("picked");
    let look = async || {
        let picked = picked();
        copies
            .rig
            .host()
            .would_push(&picked, Target::default())
            .await
    };
    let would = look().await.expect("it looks");
    assert_eq!((would.files, would.bytes, would.removed), (2, 7, 0));
    assert_eq!(Path::new(&would.to), copies.there("work/app"));
    assert!(!copies.there("work").exists());
    assert_eq!(copies.records(), []);
    copies.push().await.expect("pushed");
    fs::remove_file(copies.here("app/b")).expect("removed");
    let before = tree(&copies.there("work"));
    assert_eq!(look().await.expect("it looks").removed, 1);
    assert_eq!(tree(&copies.there("work")), before);
    assert_eq!(copies.records().len(), 1);
}
