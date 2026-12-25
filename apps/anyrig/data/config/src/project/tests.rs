use std::{fs, os::unix::fs::symlink, process::Command};

use super::*;

const PROVIDERS: &[&str] = &["aws", "gcp"];
const GOOD: &str = "\
name = \"loom\"
providers = [\"aws\"]
region = \"eu-west-1\"

[caps]
day = 5
hours = 3

[labels]
team = \"red\"
";

fn parse(text: &str) -> Result<Project, Refusal> {
    Project::parse(text, "anyrig.toml", PROVIDERS)
}

fn read(folder: &Path, top: &Path) -> Result<Option<Project>, Refusal> {
    Place::at(folder.to_owned(), Some(top.to_owned())).read(PROVIDERS)
}

#[test]
fn it_says_what_a_start_may_do() {
    let project = parse(GOOD).expect("a good file");
    assert_eq!(project.name, "loom");
    assert_eq!(project.day, Usd::parse("5"));
    assert_eq!(project.labels["team"], "red");
    assert_eq!(
        project.text(),
        "only aws, only eu-west-1, at most $5.00 in 24 hours, an end within 3 hours"
    );
    let empty = parse("name = \"loom\"").expect("a name is enough");
    assert_eq!(empty.text(), "no provider", "nothing is allowed by itself");
    let amount =
        |text: &str| parse(&format!("name = \"a\"\ncaps.day = {text}\n")).map(|its| its.day);
    assert_eq!(amount("0.1"), Ok(Usd::parse("0.1")));
    assert_eq!(amount("\"0.35\""), Ok(Usd::parse("0.35")));
}

#[test]
fn whatever_could_send_a_login_or_work_elsewhere_is_refused_with_its_line() {
    for key in [
        "host = \"example.com\"",
        "address = \"192.0.2.1\"",
        "account = \"work\"",
        "accounts = { work = { provider = \"aws\" } }",
        "profile = \"default\"",
        "endpoint = \"https://example.com\"",
        "endpoint-url = \"https://example.com\"",
        "ProxyCommand = \"nc\"",
        "proxy_command = \"nc\"",
        "command = \"sh\"",
        "servers = {}",
        "ssh.host = \"x\"",
        "via = \"gate\"",
        "key = \"~/.ssh/id_ed25519\"",
        "tunnel = \"cloudflared\"",
    ] {
        let refusal = parse(&format!("name = \"loom\"\n\n{key}\n")).expect_err(key);
        assert_eq!(refusal.cause, Cause::Project);
        assert!(
            refusal.message.starts_with("anyrig.toml:3: `"),
            "{refusal:?}"
        );
        if !key.starts_with("ProxyCommand") {
            assert!(refusal.message.contains("may not stand"), "{refusal:?}");
        }
    }
    for (text, line, says) in [
        ("[caps]\nmonth = 5", 2, "is no key of a project file"),
        ("[hosts]", 1, "may not stand"),
        ("capz.day = 5", 1, "is no key"),
        ("caps = 5", 1, "is no key"),
        ("[labels]\nrun = 7", 2, "is no text"),
        ("[labels]\nidle-ok = \"yes\"", 2, "may not stand"),
        ("[labels.deep]\nrun = \"7\"", 1, "is no text"),
        ("name = \"\"", 1, "is empty"),
        ("name = [\"a\"]", 1, "is no text"),
        ("name = \"a\\u202eb\"", 1, "nobody can see"),
        ("name = \"a\\u001b[2Jb\"", 1, "nobody can see"),
        ("# a\n# \u{202e}b", 2, "nobody can see"),
        ("\u{feff}name = \"a\"", 1, "nobody can see"),
        ("providers = \"aws\"", 1, "is no list"),
        (
            "providers = [\"ftp\"]",
            1,
            "names no provider anyrig knows: ftp",
        ),
        ("caps.hours = 0", 1, "no number of hours"),
        ("caps.hours = 25", 1, "no number of hours"),
        ("caps.hours = -1", 1, "no number of hours"),
        ("name = \"a\"\ncaps.day = -1", 2, "is no amount"),
        ("name = \"a\"\ncaps.day = nan", 2, "is no amount"),
        ("name = \"a\"\ncaps.day = inf", 2, "is no amount"),
        ("name = \"a\"\ncaps.day = 1e3", 2, "is no amount"),
        ("name = \"a\"\ncaps.day = 0x10", 2, "is no amount"),
        (
            "name = \"a\"\ncaps.day = 99999999999999999999",
            2,
            "more than anyrig can count",
        ),
        ("name = \"a\"\nname = \"b\"", 2, "duplicate key"),
        ("name = ", 1, ""),
    ] {
        let refusal = parse(text).expect_err(text);
        assert_eq!(refusal.cause, Cause::Project);
        let place = format!("anyrig.toml:{line}: ");
        assert!(refusal.message.starts_with(&place), "{text}: {refusal:?}");
        assert!(refusal.message.contains(says), "{text}: {refusal:?}");
        let shown = format!("{}{}", refusal.message, refusal.fix);
        assert!(!shown.chars().any(is_unseen), "{refusal:?}");
    }
    let nameless = parse("[caps]\nday = 5").expect_err("no name");
    assert!(nameless.message.contains("no `name`"), "{nameless:?}");
}

#[test]
fn a_login_in_it_is_refused_and_never_repeated() {
    let key = ["AKIA", "ABCDEFGHIJKLMNOP"].concat();
    for text in [
        format!("name = \"{key}\""),
        format!("[labels]\nx = \"{key}\""),
        "[labels]\npassword = \"hunter2\"".to_owned(),
        "secret_token = \"hunter2\"".to_owned(),
    ] {
        let refusal = parse(&text).expect_err("a login");
        assert!(
            refusal.message.contains("never holds a login"),
            "{refusal:?}"
        );
        assert!(!refusal.message.contains(&key), "{refusal:?}");
        assert!(!refusal.message.contains("hunter2"), "{refusal:?}");
    }
}

/// What an enemy writes ends in an answer, and neither in a crash nor in a long wait.
#[test]
fn a_file_that_is_made_to_hurt_is_only_refused() {
    let long = "a".repeat(60_000);
    let labels: String = (0..21).map(|i| format!("l{i} = \"x\"\n")).collect();
    for text in [
        format!("providers = {}", "[".repeat(60_000)),
        format!("name = {}", "{a=".repeat(20_000)),
        format!("{}x = 1", "a.".repeat(30_000)),
        format!("{long} = 1"),
        format!("name = \"{long}\""),
        format!("[labels]\n{labels}"),
    ] {
        let refusal = parse(&text).expect_err("no file");
        assert!(refusal.message.len() < 400, "{}", refusal.message.len());
    }
}

#[test]
fn the_nearest_file_counts_and_nothing_above_the_home_folder_does() {
    let dir = tempfile::tempdir().expect("a folder");
    let user = dir.path().join("user");
    let deep = user.join("code/loom/src/deep");
    fs::create_dir_all(&deep).expect("made");
    let write = |folder: &Path, name: &str| {
        fs::write(folder.join(FILE), format!("name = \"{name}\"\n")).expect("written");
    };
    let name = |folder: &Path| {
        let project = read(folder, &user).expect("a good file or none");
        project.map(|its| its.name)
    };
    write(dir.path(), "above");
    assert_eq!(name(&deep), None, "nothing above the home folder is read");
    write(&user, "home");
    assert_eq!(name(&deep), Some("home".to_owned()));
    write(&user.join("code/loom"), "loom");
    assert_eq!(name(&deep), Some("loom".to_owned()));
    assert_eq!(name(&user.join("code")), Some("home".to_owned()));
    // A way in over a link leads to the folders above the real one.
    let link = dir.path().join("link");
    symlink(&deep, &link).expect("linked");
    assert_eq!(name(&link), Some("loom".to_owned()));
}

#[test]
fn the_search_ends_where_a_folder_belongs_to_somebody_else() {
    let dir = tempfile::tempdir().expect("a folder");
    let real = dir.path().canonicalize().expect("a folder");
    let mine = real.join("shared/mine");
    let deep = mine.join("deep");
    fs::create_dir_all(&deep).expect("made");
    fs::write(real.join("shared").join(FILE), "name = \"theirs\"\n").expect("written");
    let place = Place::at(deep, None);
    let whose = |folder: &Path| Some(if folder.starts_with(&mine) { 1 } else { 2 });
    assert_eq!(place.file(whose), None);
    let all_mine = place.file(|_| Some(1)).expect("a file");
    assert_eq!(all_mine, real.join("shared").join(FILE));
    assert_eq!(place.file(|_| None), None, "nobody can tell whose it is");
}

#[test]
fn only_a_small_real_file_is_read() {
    let dir = tempfile::tempdir().expect("a folder");
    let file = dir.path().join(FILE);
    let refused = |says: &str| {
        let refusal = read(dir.path(), dir.path()).expect_err(says);
        assert_eq!(refusal.cause, Cause::Project);
        assert!(refusal.message.contains(says), "{refusal:?}");
        let _ = fs::remove_file(&file);
        let _ = fs::remove_dir(&file);
    };
    let other = dir.path().join("other.toml");
    fs::write(&other, GOOD).expect("written");
    symlink(&other, &file).expect("linked");
    refused("is a link");
    symlink("/nowhere/at/all", &file).expect("linked");
    refused("is a link");
    fs::create_dir(&file).expect("made");
    refused("is not a file");
    // Nobody writes into this pipe, so whoever waited for it would wait for good.
    let made = Command::new("mkfifo").arg(&file).status().expect("mkfifo");
    assert!(made.success());
    refused("is not a file");
    fs::write(&file, vec![b'#'; 70_000]).expect("written");
    refused("is larger than");
    fs::write(&file, b"name = \"\xff\"").expect("written");
    refused("not text in UTF-8");
    fs::write(&file, "n\0a\0m\0e\0").expect("written");
    refused("nobody can see");
    assert_eq!(read(dir.path(), dir.path()), Ok(None));
}
