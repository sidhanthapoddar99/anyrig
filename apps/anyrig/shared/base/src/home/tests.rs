use std::os::unix::fs::PermissionsExt;

use super::*;

fn mode(path: &Path) -> u32 {
    fs::metadata(path).expect("it exists").permissions().mode() & 0o777
}

#[test]
fn makes_a_home_only_its_owner_can_open() {
    let dir = tempfile::tempdir().expect("a folder");
    let home = Home::at(&dir.path().join("home")).expect("a home");
    for folder in home.folders().into_iter().chain([home.root().to_owned()]) {
        assert_eq!(mode(&folder), 0o700, "{}", folder.display());
    }
    Home::at(home.root()).expect("the same home opens again");
}

#[test]
fn refuses_a_home_others_can_open_and_says_the_fix() {
    let dir = tempfile::tempdir().expect("a folder");
    let root = dir.path().join("home");
    Home::at(&root).expect("a home");
    fs::set_permissions(&root, fs::Permissions::from_mode(0o770)).expect("chmod");
    let refusal = Home::at(&root).expect_err("others can write to it");
    assert_eq!(refusal.cause, Cause::Home);
    assert_eq!(refusal.fix, format!("chmod 700 {}", root.display()));
}

#[test]
fn a_purge_deletes_only_what_anyrig_made() {
    let dir = tempfile::tempdir().expect("a folder");
    let root = dir.path().join("home");
    let home = Home::at(&root).expect("a home");
    let id = RecordId::from_parts(1, [1; 10]);
    for folder in [home.keys(&id), home.run(&id)] {
        fs::create_dir(&folder).expect("made");
        fs::write(folder.join("key"), "").expect("written");
    }
    fs::create_dir(home.prices()).expect("made");
    for path in [
        home.config(),
        home.database(),
        home.lock("setup"),
        home.web_sign_in(4711),
        home.proof(&id),
        home.backups().join("anyrig-version-1.db"),
        home.answer("offers-fake"),
        home.prices().join("aws-us-east-1.json"),
        home.way_in("1"),
        home.service_socket(),
        home.service_state(),
        home.service_log(),
        home.service_log().with_extension("old"),
    ] {
        fs::write(path, "").expect("written");
    }
    assert_eq!(home.purge().expect("purged"), Vec::<PathBuf>::new());
    assert!(!root.exists());

    let home = Home::at(&root).expect("a home");
    let (photo, copy) = (root.join("photo.jpg"), home.backups().join("work.tar"));
    let other = home.all_keys().join("of-my-own");
    for path in [&photo, &copy, &other] {
        fs::write(path, "").expect("written");
    }
    assert_eq!(
        home.purge().expect("purged"),
        [root.join("backups"), root.join("keys"), photo.clone()]
    );
    assert!(photo.exists() && copy.exists() && other.exists());
}

#[test]
fn lists_the_servers_that_have_a_proof_and_nothing_else() {
    let dir = tempfile::tempdir().expect("a folder");
    let home = Home::at(&dir.path().join("home")).expect("a home");
    let ids = [1, 2].map(|at| RecordId::from_parts(at, [7; 10]));
    for id in &ids {
        files::write_private(&home.proof(id), b"{}").expect("written");
    }
    for other in ["notes.json", "rec_1.json", ".json"] {
        fs::write(home.servers().join(other), "").expect("written");
    }
    // Half a file that a killed program left.
    fs::write(home.proof(&ids[0]).with_extension("json.7.new"), "").expect("written");
    assert_eq!(home.proofs().expect("read"), ids);
}

#[test]
fn refuses_a_link_in_place_of_a_folder() {
    let dir = tempfile::tempdir().expect("a folder");
    let root = dir.path().join("home");
    let home = Home::at(&root).expect("a home");
    fs::remove_dir(home.node()).expect("an empty folder");
    std::os::unix::fs::symlink(dir.path(), home.node()).expect("a link");
    assert_eq!(Home::at(&root).expect_err("a link").cause, Cause::Home);
    assert!(Home::at(&dir.path().join("missing").join("home")).is_err());
}
