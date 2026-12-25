//! Files that go to a session in parts and come back as raw bytes.

use std::fs;

use anyrig_google_colab_stand_in::Fault;
use anyrig_provider_contract::{FailureKind, link::Part};

use crate::rig::Rig;

#[tokio::test]
async fn a_file_goes_up_in_parts_and_comes_back() {
    let rig = Rig::new();
    let (id, link) = rig.session().await;
    let path = rig.path(&id, "a folder/data ü.bin");
    let parts = [
        (Part::First, vec![0_u8, 1, 255]),
        (Part::Next(2), vec![2; 1000]),
        (Part::Last, vec![3; 10]),
    ];
    let mut whole = Vec::new();
    for ((part, bytes), chunk) in parts.into_iter().zip([1, 2, -1]) {
        link.put(&path, part, &bytes).await.expect("sent");
        assert_eq!(rig.stand_in.last("contents.put").json["chunk"], chunk);
        whole.extend(bytes);
        assert_eq!(
            link.size(&path).await.expect("known"),
            Some(whole.len() as u64)
        );
    }
    let all = whole.len() as u64;
    assert_eq!(link.read(&path, 0..all + 50).await.expect("read"), whole);
    assert_eq!(link.read(&path, 2..5).await.expect("read"), whole[2..5]);
    assert_eq!(
        rig.stand_in.last("files.get").header("range"),
        Some("bytes=2-4")
    );
    assert!(
        link.read(&path, all..all + 5)
            .await
            .expect("read")
            .is_empty()
    );
    link.put(&path, Part::Whole, b"new").await.expect("sent");
    assert!(
        rig.stand_in
            .last("contents.put")
            .json
            .get("chunk")
            .is_none()
    );
    assert_eq!(link.read(&path, 0..100).await.expect("read"), b"new");
    for _ in 0..2 {
        link.remove(&path).await.expect("gone");
        assert_eq!(link.size(&path).await.expect("known"), None);
    }
}

#[tokio::test]
async fn only_the_first_part_makes_folders() {
    let rig = Rig::new();
    let (id, link) = rig.session().await;
    let path = rig.path(&id, "one/two/data");
    for part in [Part::Next(2), Part::Last] {
        link.put(&path, part, b"x")
            .await
            .expect_err("no file to add to");
        assert!(!rig.stand_in.files(&id).join("one").exists());
    }
    link.put(&path, Part::First, b"x").await.expect("sent");
    assert_eq!(fs::read(&path).expect("there"), b"x");
}

#[tokio::test]
async fn an_old_token_never_hides_a_file() {
    let rig = Rig::new();
    let (id, link) = rig.session().await;
    let path = rig.path(&id, "data");
    link.put(&path, Part::First, b"one").await.expect("sent");
    rig.stand_in.forget_session_tokens(&id);
    assert_eq!(link.size(&path).await.expect("known"), Some(3));
    rig.stand_in.forget_session_tokens(&id);
    link.put(&path, Part::Last, b"two").await.expect("sent");
    // The part was refused once and taken once.
    assert_eq!(fs::read(&path).expect("there"), b"onetwo");
    rig.stand_in.forget_session_tokens(&id);
    assert_eq!(link.read(&path, 0..10).await.expect("read"), b"onetwo");
}

#[tokio::test]
async fn nobody_calls_a_file_missing_without_a_new_token() {
    let rig = Rig::new();
    let (id, link) = rig.session().await;
    let path = rig.path(&id, "data");
    assert_eq!(link.size(&path).await.expect("known"), None);
    assert_eq!(rig.stand_in.count("contents.get"), 2);
    rig.stand_in.take_away(&id);
    let failure = link.size(&path).await.expect_err("nobody knows");
    assert_eq!(failure.kind, FailureKind::NoAnswer, "{failure}");
}

#[tokio::test]
async fn a_read_takes_nothing_but_its_range() {
    let rig = Rig::new();
    let (id, link) = rig.session().await;
    let path = rig.path(&id, "data");
    link.put(&path, Part::Whole, &[7; 100]).await.expect("sent");
    // A range over all of the file, or past its end, is answered with the file as a whole.
    for range in [0..100, 0..5000] {
        let read = link.read(&path, range).await.expect("read");
        assert_eq!(read, [7; 100]);
    }
    assert_eq!(link.read(&path, 90..5000).await.expect("read"), [7; 10]);
    rig.stand_in.fail("files.get", Fault::Cut);
    let failure = link.read(&path, 0..50).await.expect_err("cut");
    assert_eq!(failure.kind, FailureKind::NoAnswer);
    rig.stand_in.ignores_ranges();
    let failure = link.read(&path, 0..50).await.expect_err("the whole file");
    assert_eq!(failure.kind, FailureKind::NoAnswer);
}

#[tokio::test]
async fn a_part_without_an_answer_may_have_come() {
    let rig = Rig::new();
    let (id, link) = rig.session().await;
    let path = rig.path(&id, "data");
    link.put(&path, Part::First, b"one").await.expect("sent");
    rig.stand_in.fail("contents.put", Fault::Silent);
    let failure = link
        .put(&path, Part::Next(2), b"two")
        .await
        .expect_err("silent");
    assert!(failure.may_have_happened());
    // The size tells what is true.
    assert_eq!(link.size(&path).await.expect("known"), Some(6));
}

#[tokio::test]
async fn a_strange_path_or_a_large_part_is_never_sent() {
    let rig = Rig::new();
    let (id, link) = rig.session().await;
    let asked = rig.stand_in.asked().len();
    for path in [
        "data",
        "",
        "/",
        "/content/../etc/passwd",
        "/content//a",
        "/content/a\nb",
    ] {
        let failure = link.size(path).await.expect_err("refused");
        assert_eq!(failure.kind, FailureKind::Unsupported, "{path:?}");
    }
    let path = rig.path(&id, "data");
    let large = vec![0; (16 << 20) + 1];
    link.put(&path, Part::Whole, &large)
        .await
        .expect_err("too large");
    link.read(&path, 0..(16 << 20) + 1)
        .await
        .expect_err("too large");
    assert_eq!(rig.stand_in.asked().len(), asked);
}
