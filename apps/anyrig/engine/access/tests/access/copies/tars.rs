//! Copies with each `tar` of this computer, and one of very many files.

use std::{fs, sync::Arc, time::Instant};

use anyrig_access::{Fetch, Progress};
use anyrig_base::stop::Asked;

use super::{Copies, link, set_time, time, tree};

/// Each `tar` that is on this computer, in the place of the server's own. With busybox its shell and its other
/// programs too.
#[tokio::test]
async fn every_tar_of_this_computer_does() {
    let mut tried = Vec::new();
    for tool in ["tar", "bsdtar", "busybox", "toybox"] {
        let found = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
            .map(|folder| folder.join(tool))
            .find(|path| path.exists());
        let Some(found) = found else {
            continue;
        };
        tried.push(tool);
        let copies = Copies::new().await;
        let programs: &[&str] = match tool {
            "busybox" => &[
                "sh",
                "tar",
                "mv",
                "rm",
                "mkdir",
                "rmdir",
                "find",
                "ls",
                "sha256sum",
                "cmp",
                "cat",
                "sed",
                "head",
                "tail",
                "wc",
                "touch",
                "df",
                "stat",
                "printf",
                "grep",
                "sleep",
            ],
            _ => &["tar"],
        };
        for name in programs {
            link(
                found.to_str().expect("text"),
                &copies.rig.doors.programs().join(name),
            );
        }
        copies.write(&[
            ("same", "same"),
            ("a b/it's\nc", "one"),
            ("gone/x", "one"),
            ("d", "one"),
        ]);
        let long = "long/".repeat(30);
        copies.write(&[(&format!("{long}{}", "n".repeat(120)), "one")]);
        link("../same", &copies.here("app/gone/up"));
        copies.push().await.expect(tool);
        assert_eq!(
            tree(&copies.there("work/app")),
            tree(&copies.here("app")),
            "{tool}"
        );
        set_time(&copies.there("work/app/same"), 1000);
        copies.write(&[("a b/it's\nc", "two"), ("d2", "two")]);
        fs::remove_dir_all(copies.here("app/gone")).expect("removed");
        copies.push().await.expect(tool);
        assert_eq!(
            tree(&copies.there("work/app")),
            tree(&copies.here("app")),
            "{tool}"
        );
        assert_eq!(time(&copies.there("work/app/same")), 1000, "{tool}");
        copies.assert_only_the_list_is_left();
        copies.pull(".", "back").await.expect(tool);
        assert_eq!(
            tree(&copies.here("back")),
            tree(&copies.here("app")),
            "{tool}"
        );
    }
    assert!(tried.contains(&"tar"));
    eprintln!("tried: {tried:?}");
}

/// It says how long that takes.
#[tokio::test]
async fn twenty_thousand_small_files() {
    let copies = Copies::new().await;
    for at in 0..20_000 {
        let path = copies
            .here("app")
            .join(format!("{}/{}/{at}", at % 20, at % 300));
        fs::create_dir_all(path.parent().expect("a folder")).expect("made");
        fs::write(path, format!("file {at}")).expect("written");
    }
    let timed = async |what: &str| {
        let start = Instant::now();
        let pushed = copies.push().await.expect("pushed");
        eprintln!("{what}: {:.2?}", start.elapsed());
        pushed
    };
    assert_eq!(timed("the first push").await.files, 20_000);
    timed("the same again").await;
    for at in 0..20 {
        fs::remove_dir_all(copies.here(&format!("app/{at}/{at}"))).expect("removed");
    }
    copies.write(&[("0/20/20", "changed"), ("0/20/new", "new")]);
    let pushed = timed("with changes").await;
    assert!(pushed.removed > 1000, "{pushed:?}");
    let start = Instant::now();
    let to = copies.here("back");
    let fetch = Fetch {
        from: ".".as_ref(),
        to: Some(&to),
        is_save: false,
    };
    let progress = Arc::new(Progress::default());
    let pulled = copies
        .rig
        .host()
        .pull(fetch, &progress, &Asked::default())
        .await
        .expect("pulled");
    eprintln!("the pull: {:.2?}", start.elapsed());
    assert_eq!(progress.now(), (pulled.files, pulled.bytes, pulled.bytes));
    assert_eq!(tree(&to), tree(&copies.here("app")));
    assert_eq!(tree(&copies.there("work/app")), tree(&copies.here("app")));
}
