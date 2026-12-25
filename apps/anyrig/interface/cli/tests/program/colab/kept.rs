//! What is kept without a server, for the two kinds of machine that have no disk at a provider: a session at Google Colab
//! and a person's own server. Neither can be kept as a snapshot. Both send files to a bucket and fetch them.

use anyrig_fake::{Fake, Operation, OwnServers};

use super::*;

/// An account beside the one at Colab, with a bucket named `one`.
const WORK: &str =
    "[accounts.work]\nprovider = \"fake\"\nprofile = \"default\"\nregion = \"nowhere-1\"\n";

/// A session named `demo`, the person's own server named `box`, and the provider that has the bucket.
fn all_three() -> (Lab, OwnServers, Fake) {
    let lab = Lab::new();
    let its = &lab.computer;
    let config = fs::read_to_string(its.home().join("config.toml")).expect("read");
    write_config(its, &(config + WORK));
    its.project("name = \"weave\"\nproviders = [\"google-colab\", \"fake\"]\n");
    let servers = OwnServers::new(its.dir.path(), 1);
    lab.adds("box", &servers);
    lab.up();
    let cloud = its.cloud();
    its.result(&["bucket", "make", "one", "--account", "work"]);
    (lab, servers, cloud)
}

#[test]
fn files_go_to_a_bucket_and_back_on_both() {
    let (lab, _servers, cloud) = all_three();
    let _links = cloud.answer_links();
    let its = &lab.computer;
    for name in ["box", "demo"] {
        let write = "mkdir -p out && printf text >out/a && printf s >out/.env";
        its.result_of(&["exec", name, "--", "sh", "-c", write]);
        let there = format!("bucket:one/{name}");
        let from = format!("server:{name}:out");
        let sent = its.result(&["bucket", "copy", &from, &there]);
        assert_eq!(
            (&sent["files"], &sent["left_out"]),
            (&json!(1), &json!([".env"])),
            "{name}: {sent}"
        );
        assert_eq!(its.result(&["bucket", "copy", &from, &there])["same"], 1);
        let to = format!("server:{name}:back");
        let back = its.result(&["bucket", "copy", &there, &to]);
        assert_eq!(back["files"], 1, "{name}: {back}");
        let output = its.run(&["exec", name, "--", "cat", "back/a"]);
        assert_eq!(text(&output.stdout), "text", "{name}");
        // A second one never writes over the first.
        let again = ["bucket", "copy", &there, &to, "--yes"];
        its.refused(&again, Cause::CopyBroken);
        // The home is named with ~, as for a pull.
        let to = format!("server:{name}:~/from a bucket/new");
        its.result(&["bucket", "copy", &there, &to]);
        let sent = its.result(&["bucket", "copy", &to, &there]);
        assert_eq!((&sent["files"], &sent["same"]), (&json!(0), &json!(1)));
    }
    let bucket = cloud.kept_left().remove(0);
    let files = cloud.files_in(&bucket);
    assert_eq!(files.keys().collect::<Vec<_>>(), ["box/a", "demo/a"]);
    its.result(&["down", "demo", "--yes"]);
}

#[test]
fn neither_has_a_snapshot_or_containers_and_nobody_is_asked() {
    let (lab, servers, cloud) = all_three();
    let its = &lab.computer;
    let (asked, was) = (lab.google.asked().len(), servers.log(0));
    cloud.count();
    for name in ["box", "demo"] {
        for more in [&["--dry-run"][..], &["--yes"], &["--and-end", "--yes"]] {
            let make = [&["snapshot", "make", name], more].concat();
            let why = its.refused(&make, Cause::Unsupported);
            let said = why["message"].as_str().expect("text");
            assert!(said.contains(name) && said.contains("snapshot"), "{said}");
        }
        let exec = ["exec", "--in", "ubuntu:24.04", name, "--", "true"];
        let (code, answer) = its.json_of(&exec);
        assert_eq!(code, i32::from(Cause::NoContainers.exit_code()), "{answer}");
    }
    assert_eq!(cloud.calls(Operation::Keep), 0);
    assert_eq!(lab.google.asked().len(), asked);
    assert_eq!(servers.log(0), was);
    let ps = its.result(&["ps"]);
    assert_eq!(ps["own_runs"], json!([]), "no run was written down");
    its.result(&["down", "demo", "--yes"]);
}
