//! What comes back, and what a hostile server cannot do.

use std::{
    fs,
    io::Write,
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::Path,
};

use anyrig_types::{cause::Cause, record::CopyOutcome};
use tar::{Builder, EntryType, Header};

use super::{Copies, Thing, assert_cause, link, names, text, tree, write};

/// One entry of a stream that no `tar` would write.
struct Entry {
    kind: EntryType,
    name: Vec<u8>,
    link: Vec<u8>,
    mode: u32,
    text: Vec<u8>,
    /// What the header says about the length of the text.
    size: Option<u64>,
}

fn file(name: &str) -> Entry {
    Entry {
        kind: EntryType::Regular,
        name: name.into(),
        link: Vec::new(),
        mode: 0o644,
        text: b"hostile".to_vec(),
        size: None,
    }
}

fn of(kind: EntryType, name: &str) -> Entry {
    Entry {
        kind,
        text: Vec::new(),
        ..file(name)
    }
}

fn to(kind: EntryType, name: &str, link: &str) -> Entry {
    Entry {
        link: link.into(),
        ..of(kind, name)
    }
}

fn note(kind: EntryType, text: &[u8]) -> Entry {
    Entry {
        text: text.to_vec(),
        ..file_of(kind)
    }
}

fn file_of(kind: EntryType) -> Entry {
    of(kind, "note")
}

fn stream(entries: Vec<Entry>) -> Vec<u8> {
    let mut all = Builder::new(Vec::new());
    for entry in entries {
        let mut header = Header::new_gnu();
        let places = header.as_old_mut();
        places.name[..entry.name.len()].copy_from_slice(&entry.name);
        places.linkname[..entry.link.len()].copy_from_slice(&entry.link);
        header.set_mode(entry.mode);
        header.set_uid(0);
        header.set_gid(0);
        header.set_mtime(1000);
        header.set_entry_type(entry.kind);
        header.set_size(entry.size.unwrap_or(entry.text.len() as u64));
        header.set_cksum();
        all.append(&header, &entry.text[..]).expect("written");
    }
    all.into_inner().expect("whole")
}

impl Copies {
    /// From now on the server sends this for every folder that is asked for.
    fn send_instead(&self, stream: &[u8]) {
        let file = self.there("../stream");
        fs::write(&file, stream).expect("written");
        self.program(
            "tar",
            &format!(
                "case $1 in --version) exit;; esac\ncat '{}'",
                file.display()
            ),
        );
    }

    /// Nothing stands beside the folder `back`, and nothing under its name.
    fn assert_nothing_stays(&self, what: &str) {
        let left = names(&self.here(""));
        assert_eq!(left, ["outside"], "{what}");
        assert_eq!(text(&self.here("outside/file")), "untouched", "{what}");
        assert_eq!(names(&self.here("outside")), ["file"], "{what}");
    }
}

/// Every rule by a stream that breaks it, and nothing of any of them stays.
#[tokio::test]
async fn a_hostile_server_leaves_nothing_here() {
    use EntryType::{
        Block, Char, Directory, GNULongLink, GNULongName, GNUSparse, Link, Symlink, XGlobalHeader,
        XHeader,
    };
    let copies = Copies::new().await;
    write(&copies.there("out/a"), "honest");
    write(&copies.here("outside/file"), "untouched");
    let outside = copies.here("outside");
    let outside = outside.to_str().expect("text");
    let huge = Entry {
        size: Some(u64::MAX / 2),
        ..file("huge")
    };
    let setuid = |mode| Entry {
        mode,
        ..file("setuid")
    };
    let deep = "d/".repeat(45);
    let deeper = [deep.as_bytes(), deep.as_bytes(), deep.as_bytes(), b"x"].concat();
    let hostile: Vec<(&str, &str, Vec<Entry>)> = vec![
        (
            "a whole path",
            "leaves the folder",
            vec![file(&format!("{outside}/new"))],
        ),
        (
            "a way up",
            "leaves the folder",
            vec![file("../outside/file")],
        ),
        (
            "a way up in the middle",
            "leaves the folder",
            vec![file("a/../../outside/file")],
        ),
        (
            "a folder above",
            "leaves the folder",
            vec![of(Directory, "..")],
        ),
        (
            "a long name that goes up",
            "leaves the folder",
            vec![note(GNULongName, b"../outside/file\0"), file("a")],
        ),
        (
            "a note that goes up",
            "leaves the folder",
            vec![note(XHeader, b"24 path=../outside/file\n"), file("a")],
        ),
        (
            "a note for all",
            "another path",
            vec![note(XGlobalHeader, b"9 path=b\n"), file("a")],
        ),
        (
            "a note with a size",
            "another size",
            vec![note(XHeader, b"9 size=1\n"), file("a")],
        ),
        (
            "a note that is none",
            "cannot be read",
            vec![note(XHeader, b"99 path=b\n"), file("a")],
        ),
        (
            "a link inside, and a file through it",
            "no folder",
            vec![of(Directory, "d"), to(Symlink, "l", "d"), file("l/file")],
        ),
        (
            "a link that leaves, and a file through it",
            "no folder",
            vec![to(Symlink, "l", outside), file("l/file")],
        ),
        (
            "a link up, and a folder in its place",
            "twice",
            vec![
                to(Symlink, "l", "../../outside"),
                of(Directory, "l"),
                file("l/file"),
            ],
        ),
        (
            "a file that becomes a link",
            "twice",
            vec![file("f"), to(Symlink, "f", "g")],
        ),
        (
            "a link that becomes a file",
            "twice",
            vec![to(Symlink, "f", "g"), file("f")],
        ),
        (
            "a folder that becomes a link",
            "twice",
            vec![of(Directory, "d"), to(Symlink, "d", "g")],
        ),
        ("a file twice", "twice", vec![file("f"), file("./f")]),
        (
            "a folder in a file",
            "no folder",
            vec![file("f"), file("f/g")],
        ),
        (
            "a second name of something outside",
            "leaves the folder",
            vec![to(Link, "h", &format!("{outside}/file"))],
        ),
        (
            "a second name that goes up",
            "leaves the folder",
            vec![to(Link, "h", "../../outside/file")],
        ),
        (
            "a second name of a link",
            "did not come",
            vec![to(Symlink, "l", "x"), to(Link, "h", "l")],
        ),
        (
            "a second name through a link",
            "did not come",
            vec![to(Symlink, "l", outside), to(Link, "h", "l/file")],
        ),
        (
            "a second name of nothing",
            "did not come",
            vec![to(Link, "h", "nothing")],
        ),
        (
            "a long target of a second name",
            "leaves the folder",
            vec![
                note(GNULongLink, format!("{outside}/file\0").as_bytes()),
                to(Link, "h", "x"),
            ],
        ),
        ("a device", "is a device", vec![of(Char, "null")]),
        ("a disk", "is a device", vec![of(Block, "sda")]),
        (
            "a program of somebody else",
            "somebody else",
            vec![setuid(0o4755)],
        ),
        (
            "a program of another group",
            "somebody else",
            vec![setuid(0o2755)],
        ),
        ("a file with holes", "of a kind", vec![of(GNUSparse, "s")]),
        (
            "a kind that is none",
            "of a kind",
            vec![of(EntryType::new(b'Q'), "q")],
        ),
        ("a file without a name", "no name", vec![file(".")]),
        (
            "folders without an end",
            "is no name",
            vec![note(GNULongName, &deeper), file("a")],
        ),
        ("a size beyond all", "much more", vec![huge]),
        (
            "a name beyond all",
            "longer than any",
            vec![note(GNULongName, &[b'x'; 9000]), file("a")],
        ),
        (
            "more names than it said",
            "much more",
            (0..3000).map(|at| file(&format!("f{at}"))).collect(),
        ),
        (
            "folders again and again",
            "much more",
            (0..9000).map(|_| of(Directory, "d")).collect(),
        ),
    ];
    for (what, why, entries) in hostile {
        copies.send_instead(&stream(entries));
        let refusal = copies.pull("~/out", "back").await.expect_err(what);
        assert_eq!(refusal.cause, Cause::UnsafeCopy, "{what}: {refusal:?}");
        assert!(refusal.message.contains(why), "{what}: {refusal:?}");
        copies.assert_nothing_stays(what);
    }
    assert!(
        copies
            .outcomes()
            .iter()
            .all(|one| *one == Some(CopyOutcome::BrokenOff))
    );

    // A stream that makes no sense at all, and one that goes on behind its end.
    copies.send_instead(&[b'x'; 4096]);
    assert_cause(copies.pull("~/out", "back").await, Cause::UnsafeCopy);
    copies.program(
        "tar",
        "case $1 in --version) exit;; esac\nexec cat /dev/zero",
    );
    assert_cause(copies.pull("~/out", "back").await, Cause::UnsafeCopy);
    copies.assert_nothing_stays("zeros");
}

/// One file was asked for, so exactly that one may come.
#[tokio::test]
async fn a_server_sends_nothing_but_the_file_that_was_named() {
    let copies = Copies::new().await;
    write(&copies.there("out/a"), "honest");
    write(&copies.here("outside/file"), "untouched");
    let hostile: Vec<(&str, Vec<Entry>)> = vec![
        ("b was not asked for", vec![file("a"), file("b")]),
        ("b was not asked for", vec![file("b")]),
        (
            "a was not asked for",
            vec![to(EntryType::Symlink, "a", "/etc/passwd")],
        ),
        (
            "a was not asked for",
            vec![of(EntryType::Directory, "a"), file("a/b")],
        ),
        ("did not come", Vec::new()),
    ];
    for (why, entries) in hostile {
        copies.send_instead(&stream(entries));
        let refusal = assert_cause(copies.pull("~/out/a", "back").await, Cause::UnsafeCopy);
        assert!(refusal.message.contains(why), "{why}: {refusal:?}");
        copies.assert_nothing_stays(why);
    }
}

/// The same way of sending, and nothing wrong with it.
#[tokio::test]
async fn an_honest_stream_in_an_old_form_is_taken() {
    use EntryType::{Continuous, Directory, Fifo, Link, Symlink, XGlobalHeader, XHeader};
    let copies = Copies::new().await;
    write(&copies.there("out/a"), "honest");
    copies.send_instead(&stream(vec![
        note(XGlobalHeader, b"15 comment=abc\n"),
        of(Directory, "./"),
        Entry {
            mode: 0o2777,
            ..of(Directory, "./d/")
        },
        note(XHeader, b"15 path=d/long\n"),
        file("short"),
        of(Directory, "d"),
        file("not/named/before"),
        Entry {
            kind: Continuous,
            mode: 0o6,
            ..file("odd-rights")
        },
        to(Link, "d/again", "./d/long"),
        to(Symlink, "d/up", "../d/long"),
        to(Symlink, "d/out", "../../etc"),
        to(Symlink, "whole", "/etc/passwd"),
        of(Fifo, "pipe"),
        of(Directory, ".x.anyrig"),
        file(".x.anyrig/last"),
        of(Directory, ".git"),
        file(".git/config"),
        file("d/.GIT"),
        to(Symlink, "not/.git", "../d"),
    ]));
    let pulled = copies.pull("~/out", "back").await.expect("pulled");
    let back = copies.here("back");
    let hostile = |run| Thing::File(b"hostile".to_vec(), run);
    let expected = [
        ("d", Thing::Folder),
        ("d/again", hostile(false)),
        ("d/long", hostile(false)),
        ("d/up", Thing::Link("../d/long".into())),
        ("not", Thing::Folder),
        ("not/named", Thing::Folder),
        ("not/named/before", hostile(false)),
    ];
    let mut found = tree_without(&back, "odd-rights");
    assert!(
        found
            .remove(Path::new("d"))
            .is_some_and(|d| d == Thing::Folder)
    );
    let expected = expected.map(|(path, thing)| (path.into(), thing));
    assert_eq!(
        found,
        expected
            .into_iter()
            .filter(|(path, _)| *path != Path::new("d"))
            .collect()
    );
    // It has the rights that every new folder of this person has, whatever the server says.
    let mode = |path: &str| {
        fs::symlink_metadata(copies.here(path))
            .expect("there")
            .mode()
    };
    fs::create_dir(copies.here("new")).expect("made");
    assert_eq!(mode("back/d"), mode("new"));
    let same = |path: &str| fs::metadata(back.join(path)).expect("there").ino();
    assert_eq!(same("d/again"), same("d/long"));
    let left: Vec<_> = pulled
        .left_out
        .iter()
        .map(|one| one.path.as_str())
        .collect();
    assert_eq!(
        left,
        [
            ".git",
            ".x.anyrig",
            "d/.GIT",
            "d/out",
            "not/.git",
            "pipe",
            "whole"
        ]
    );
    assert_eq!(pulled.files, 5);
}

/// Git runs what the settings of a repository name, also where no folder is called `.git`.
#[tokio::test]
async fn a_folder_that_git_would_open_is_refused() {
    use EntryType::{Directory, Symlink};
    let copies = Copies::new().await;
    write(&copies.there("out/a"), "honest");
    write(&copies.here("outside/file"), "untouched");
    let folder = |name: &str| of(Directory, name);
    for (what, entries) in [
        (
            "The folder on the server is",
            vec![file("HEAD"), folder("objects"), folder("refs")],
        ),
        (
            "a/b on the server is",
            vec![folder("a/b/refs"), folder("a/b/objects"), file("a/b/HEAD")],
        ),
        (
            "a on the server is",
            vec![
                to(Symlink, "a/head", "x"),
                folder("a/Refs"),
                folder("a/OBJECTS"),
            ],
        ),
        (
            "a on the server is",
            vec![file("a/HEAD"), file("a/commondir")],
        ),
    ] {
        copies.send_instead(&stream(entries));
        let refusal = assert_cause(copies.pull("~/out", "back").await, Cause::UnsafeCopy);
        assert!(refusal.message.starts_with(what), "{what}: {refusal:?}");
        copies.assert_nothing_stays(what);
    }
    // The same names in folders that do not belong together are only names.
    copies.send_instead(&stream(vec![
        file("a/HEAD"),
        folder("a/objects"),
        folder("b/refs"),
        file("b/commondir"),
    ]));
    copies.pull("~/out", "back").await.expect("pulled");

    for to in [".git", "back/.git", "back/.git/hooks"] {
        fs::create_dir_all(copies.here("back/.git")).expect("made");
        let refusal = assert_cause(copies.pull("~/out", to).await, Cause::Usage);
        assert!(
            refusal.message.contains("belongs to git itself"),
            "{refusal:?}"
        );
    }
    assert!(names(&copies.here("back/.git")).is_empty());
}

fn tree_without(folder: &Path, name: &str) -> super::Tree {
    fs::set_permissions(folder.join(name), fs::Permissions::from_mode(0o600)).expect("set");
    let mut all = tree(folder);
    all.remove(Path::new(name)).expect("it was there");
    all
}

#[tokio::test]
async fn a_target_that_is_in_use_is_left_alone() {
    let copies = Copies::new().await;
    write(&copies.there("out/a"), "from there");
    write(&copies.here("full/a"), "from here");
    write(&copies.here("file"), "from here");
    link("no/where", &copies.here("dangling"));
    for to in ["full", "file", "dangling"] {
        assert_cause(copies.pull("~/out", to).await, Cause::InTheWay);
        assert_cause(copies.pull("~/out/a", to).await, Cause::InTheWay);
    }
    fs::create_dir(copies.here("empty")).expect("made");
    link("empty", &copies.here("link"));
    assert_cause(copies.pull("~/out/a", "empty").await, Cause::InTheWay);
    assert_cause(copies.pull("~/out", "no/parent").await, Cause::Usage);
    assert_eq!(text(&copies.here("full/a")), "from here");
    assert_eq!(copies.records(), []);

    let pulled = copies.pull("~/out", "link").await.expect("pulled");
    assert_eq!(
        pulled.to,
        fs::canonicalize(copies.here("empty")).expect("real")
    );
    assert_eq!(text(&copies.here("empty/a")), "from there");
    let pulled = copies.pull("~/out/a", "one").await.expect("pulled");
    assert_eq!((pulled.files, pulled.bytes), (1, 10));
    assert_eq!(text(&copies.here("one")), "from there");
    link("a", &copies.there("out/named"));
    copies.pull("~/out/named", "two").await.expect("pulled");
    assert_eq!(
        tree(&copies.here(""))[Path::new("two")],
        Thing::File(b"from there".to_vec(), false)
    );
    let expected = ["dangling", "empty", "file", "full", "link", "one", "two"];
    assert_eq!(names(&copies.here("")), expected);
    for from in ["~/nothing", "/dev/null", "~/out/a/b"] {
        assert_cause(copies.pull(from, "three").await, Cause::NoFolder);
    }
}

/// The limit comes from what the server says first, and from the room that is here.
#[tokio::test]
async fn a_server_cannot_fill_the_disk() {
    let copies = Copies::new().await;
    write(&copies.there("out/a"), "small");
    copies.program(
        "tar",
        "case $1 in --version) exit;; esac\nexec cat /dev/zero",
    );
    // It says that a file is as long as nothing is, and then it is refused before anything comes.
    copies.program("stat", "case $3 in .) exit 0;; esac\necho 9000000000000000");
    let refusal = assert_cause(copies.pull("~/out", "back").await, Cause::CopyBroken);
    assert!(refusal.message.contains("are free here"), "{refusal:?}");
    assert_eq!(copies.records(), []);
    copies.no_program("stat");

    // A file that does not end: 200 MB of a file that is said to have 5 bytes.
    let mut begin = stream(vec![Entry {
        text: Vec::new(),
        size: Some(200 << 20),
        ..file("a")
    }]);
    begin.truncate(512);
    let head = copies.there("../head");
    fs::File::create(&head)
        .expect("made")
        .write_all(&begin)
        .expect("written");
    copies.program(
        "tar",
        &format!(
            "case $1 in --version) exit;; esac\ncat '{}'; exec cat /dev/zero",
            head.display()
        ),
    );
    assert_cause(copies.pull("~/out", "back").await, Cause::UnsafeCopy);
    assert_eq!(names(&copies.here("")), [""; 0]);
}
