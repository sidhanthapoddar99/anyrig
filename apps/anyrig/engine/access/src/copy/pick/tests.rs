//! Which files are taken, over real folders and the real git.

use std::os::unix::{fs::symlink, net::UnixListener};

use super::{super::names::INSIDE, git::git, *};

struct Tree(tempfile::TempDir);

impl Tree {
    fn new(files: &[&str]) -> Self {
        let tree = Self(tempfile::tempdir().expect("a folder"));
        tree.write(files);
        tree
    }

    fn at(&self, path: &str) -> PathBuf {
        self.0.path().join(path)
    }

    fn write(&self, files: &[&str]) {
        for file in files {
            let file = self.at(file);
            fs::create_dir_all(file.parent().expect("a folder")).expect("made");
            fs::write(file, "some text").expect("written");
        }
    }

    /// Runs git here, away from the settings of whoever runs the tests.
    fn git(&self, folder: &str, words: &[&str]) {
        let mut command = git(&self.at(folder));
        command.env("GIT_CONFIG_GLOBAL", "/dev/null");
        command.args(["-c", "user.name=a", "-c", "user.email=a@example.com"]);
        command.args(["-c", "protocol.file.allow=always"]);
        let done = command.args(words).output().expect("git starts");
        assert!(done.status.success(), "{words:?}: {done:?}");
    }

    fn picked(&self, path: &str) -> Picked {
        Picked::of(&self.at(path)).expect("picked")
    }

    fn files(&self, path: &str) -> Vec<String> {
        let mut files = self.picked(path).files();
        files.sort();
        files
    }

    fn left_out(&self, path: &str) -> Vec<(String, Why)> {
        let all = self.picked(path).left_out.into_iter();
        all.map(|one| (one.path, one.why)).collect()
    }
}

#[test]
fn git_says_what_goes() {
    let tree = Tree::new(&["a.rs", "src/b.rs", "src/gone.rs", "out/big", "new.rs"]);
    tree.git("", &["init", "-q"]);
    fs::write(tree.at(".gitignore"), "/out/\n*.log\n").expect("written");
    tree.git("", &["add", "a.rs", "src"]);
    fs::remove_file(tree.at("src/gone.rs")).expect("removed");
    tree.write(&["src/x.log"]);
    assert_eq!(tree.files(""), [".gitignore", "a.rs", "new.rs", "src/b.rs"]);
    assert_eq!(tree.files("src"), ["b.rs"]);
    // Named itself, an ignored folder goes with everything in it, and so does an ignored file.
    tree.write(&["out/deep/x.log", "out/.git/config"]);
    assert_eq!(tree.files("out"), ["big", "deep/x.log"]);
    assert_eq!(tree.files("out/deep"), ["x.log"]);
    assert_eq!(tree.files("src/x.log"), ["x.log"]);
    assert_eq!(tree.left_out(""), []);
}

#[test]
fn outside_git_everything_goes() {
    let tree = Tree::new(&["a", "b/.hidden", "b/c/d"]);
    fs::create_dir(tree.at("empty")).expect("made");
    assert_eq!(tree.files(""), ["a", "b/.hidden", "b/c/d"]);
    let entries = tree.picked("").entries;
    let folders = entries.iter().filter(|entry| entry.kind == Kind::Folder);
    let folders: Vec<_> = folders.map(|entry| shown(&entry.path)).collect();
    assert_eq!(folders, ["b", "empty", "b/c"]);
}

/// Without its answer nobody knows what it ignores.
#[test]
fn a_checkout_that_git_cannot_read_is_refused() {
    let tree = Tree::new(&["a", ".git"]);
    let refusal = Picked::of(&tree.at("")).expect_err("no repository");
    assert_eq!(refusal.cause, Cause::Usage);
    assert!(refusal.message.contains("git"), "{refusal:?}");
    for path in [".git", "x/.git/hooks"] {
        fs::create_dir_all(tree.at("x/.git/hooks")).expect("made");
        let refusal = Picked::of(&tree.at(path)).expect_err(path);
        assert!(refusal.message.contains("belongs to git"), "{refusal:?}");
    }
}

#[test]
fn a_file_with_secrets_never_goes() {
    let secret = [
        ".env",
        "a/.env",
        "a/b/.ENV.local",
        "a/prod.env",
        "c/.env/key",
    ];
    let fine = [".env.example", "a/.env.template", "a/env.rs"];
    let tree = Tree::new(&[&secret[..], &fine[..]].concat());
    let expected = [".env", "a/.env", "a/b/.ENV.local", "a/prod.env", "c/.env"];
    let expected = expected.map(|path| (path.to_owned(), Why::Secrets));
    assert_eq!(tree.files(""), fine);
    assert_eq!(tree.left_out(""), expected);
    // Tracked by git, by mistake.
    tree.git("", &["init", "-q"]);
    tree.git("", &["add", "-f", "."]);
    assert_eq!(tree.files(""), fine);
    assert_eq!(tree.left_out("").len(), secret.len());
    for path in secret.into_iter().chain(["c/.env"]) {
        let refusal = Picked::of(&tree.at(path)).expect_err(path);
        assert_eq!(refusal.cause, Cause::Usage, "{path}");
        assert!(refusal.message.contains("secrets"), "{refusal:?}");
    }
}

#[test]
fn no_link_brings_the_secrets_along() {
    let tree = Tree::new(&["a/.env", "a/x", "b/y"]);
    symlink(".env", tree.at("a/soft")).expect("a link");
    symlink("a", tree.at("folder")).expect("a link");
    fs::hard_link(tree.at("a/.env"), tree.at("a/hard")).expect("a second name");
    fs::hard_link(tree.at("a/.env"), tree.at("b/far")).expect("a third name");
    fs::hard_link(tree.at("a/x"), tree.at("a/z")).expect("a second name");
    assert_eq!(tree.files(""), ["a/soft", "a/x", "a/z", "b/y", "folder"]);
    let names: Vec<_> = tree.left_out("").into_iter().map(|one| one.0).collect();
    assert_eq!(names, ["a/.env", "a/hard", "b/far"]);
    let entries = tree.picked("").entries;
    let soft = entries.iter().find(|one| one.path == Path::new("a/soft"));
    let target = OsString::from(".env");
    assert_eq!(soft.expect("it goes").kind, Kind::Link { target });
    Picked::of(&tree.at("a/soft")).expect_err("it leads to the secrets");
}

#[test]
fn a_submodule_goes_too_or_is_named() {
    let tree = Tree::new(&["lib/l.rs", "app/a.rs"]);
    for repo in ["lib", "app"] {
        tree.git(repo, &["init", "-q"]);
        tree.git(repo, &["add", "."]);
        tree.git(repo, &["commit", "-qm", "one"]);
    }
    let lib = tree.at("lib");
    let lib = lib.to_str().expect("text");
    tree.git("app", &["submodule", "--quiet", "add", lib, "dep/lib"]);
    tree.write(&["app/dep/lib/new.rs", "app/dep/lib/.env"]);
    let all = [".gitmodules", "a.rs", "dep/lib/l.rs", "dep/lib/new.rs"];
    assert_eq!(tree.files("app"), all);
    let secret = [("dep/lib/.env".to_owned(), Why::Secrets)];
    assert_eq!(tree.left_out("app"), secret);

    tree.git("app", &["submodule", "--quiet", "deinit", "-f", "dep/lib"]);
    assert_eq!(tree.files("app"), all[..2]);
    let empty = [("dep/lib".to_owned(), Why::EmptySubmodule)];
    assert_eq!(tree.left_out("app"), empty);
}

#[test]
fn what_is_no_file_is_named() {
    let tree = Tree::new(&["a", ".anyrig-copy/list"]);
    let _socket = UnixListener::bind(tree.at("socket")).expect("a socket");
    assert_eq!(tree.files(""), ["a"]);
    let expected = [
        (INSIDE.to_owned(), Why::OwnName),
        ("socket".to_owned(), Why::NoFile),
    ];
    assert_eq!(tree.left_out(""), expected);
    Picked::of(&tree.at("socket")).expect_err("no file");
    Picked::of(&tree.at("nothing")).expect_err("nothing there");
}

/// Git still lists what stood in a folder that is a link now.
#[test]
fn nothing_goes_through_a_link() {
    let tree = Tree::new(&["app/data/x", "away/x"]);
    tree.git("app", &["init", "-q"]);
    tree.git("app", &["add", "."]);
    fs::remove_dir_all(tree.at("app/data")).expect("removed");
    symlink("../away", tree.at("app/data")).expect("a link");
    assert_eq!(tree.files("app"), ["data"]);
}
