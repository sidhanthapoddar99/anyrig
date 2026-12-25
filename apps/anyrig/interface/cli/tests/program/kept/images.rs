//! Snapshots and images: which machines have one, what a build leaves, and what a server never starts from.

use std::fs;

use anyrig_fake::{Operation, Trouble};
use anyrig_types::cause::Cause;
use serde_json::json;

use super::Keeps;
use crate::computer::{CONFIG, text, write_config};

impl Keeps {
    /// One recipe that writes a file, beside a file that holds secrets.
    pub(super) fn with_a_recipe(setup: &str) -> Self {
        let keeps = Self::new();
        keeps.write("recipe/setup.sh", setup);
        keeps.write("recipe/.env", "TOKEN=x");
        let recipe = keeps.here("recipe");
        let image = format!(
            "\n[images.tools]\nrecipe = \"{}\"\ntype = \"t3.small\"\ncheck = \"test -e ~/tools\"\n",
            recipe.display()
        );
        write_config(&keeps.computer, &format!("{CONFIG}{image}"));
        keeps
    }
}

pub(super) const SETUP: &str = "test ! -e .env && touch ~/tools\n";

#[test]
fn an_image_is_built_tried_and_started_from() {
    let keeps = Keeps::with_a_recipe(SETUP);
    let cloud = keeps.computer.cloud();
    let plan = keeps
        .computer
        .result(&["image", "build", "tools", "--dry-run"]);
    // Two servers for an hour each.
    assert_eq!(plan["servers_cost_at_most"], 720_000, "{plan}");
    let built = keeps.computer.result(&["image", "build", "tools"]);
    assert_eq!(built["is_tried"], true, "{built}");
    assert_eq!(cloud.left(), [], "both servers are ended");
    keeps.agrees();
    keeps.computer.up("demo", &["--image", "tools"]);
    let said = keeps
        .computer
        .run(&["exec", "demo", "--", "test", "-e", "tools"]);
    assert!(said.status.success(), "{}", text(&said.stderr));
    keeps.computer.result(&["down", "demo"]);
    // The new one takes the place of the old one only once it works.
    let old = keeps.place("image", "tools");
    let again = keeps.computer.result(&["image", "refresh", "tools"]);
    assert_eq!(again["replaced"].as_array().map(Vec::len), Some(1));
    assert_ne!(keeps.place("image", "tools"), old);
    keeps.agrees();
}

#[test]
fn a_build_that_fails_or_is_killed_leaves_no_server_and_no_image_that_nobody_counts() {
    let keeps = Keeps::with_a_recipe("exit 3\n");
    let build = ["image", "build", "tools"];
    let (code, answer) = keeps.computer.json(&build);
    assert_eq!(code, i32::from(Cause::NotHealthy.exit_code()), "{answer}");
    let cloud = keeps.computer.cloud();
    assert_eq!((cloud.left().len(), cloud.kept_left().len()), (0, 0));

    for step in ["start.pending", "keep.recorded", "keep.asked", "keep.ready"] {
        let keeps = Keeps::with_a_recipe(SETUP);
        let cloud = keeps.computer.cloud();
        drop(
            keeps
                .computer
                .until(step, &["image", "build", "tools", "--yes"]),
        );
        cloud.pass_time(super::LATE);
        keeps.settles();
        keeps.agrees();
        cloud.pass_time(jiff::SignedDuration::from_hours(2));
        assert_eq!(cloud.left(), [], "{step}");
    }
}

#[test]
fn a_snapshot_that_the_provider_gives_up_on_is_deleted_again() {
    let keeps = Keeps::new();
    let cloud = keeps.computer.cloud();
    keeps.computer.up("demo", &[]);
    cloud.make_trouble(Operation::Keep, Trouble::GivesUp);
    let make = ["snapshot", "make", "demo", "--name", "disk"];
    let (code, answer) = keeps.computer.json(&make);
    assert_eq!(code, i32::from(Cause::NotHealthy.exit_code()), "{answer}");
    let message = answer["error"]["message"].to_string();
    assert!(message.contains("gave up"), "{message}");
    assert_eq!(cloud.kept_left(), [] as [String; 0]);
    keeps.agrees();
    keeps.computer.result(&make);
    keeps.agrees();
}

/// `--end` waits for the snapshot, because without it the disk would be lost with the server.
#[test]
fn a_server_ends_only_once_its_snapshot_is_ready() {
    let keeps = Keeps::new();
    let cloud = keeps.computer.cloud();
    keeps.computer.up("demo", &["--for", "3h"]);
    let late = Trouble::ReadyLate { minutes: 20 };
    cloud.make_trouble(Operation::Keep, late);
    let make = ["snapshot", "make", "demo", "--name", "disk", "--and-end"];
    let made = keeps.computer.result(&make);
    assert_eq!(made["state"], "ready", "{made}");
    assert_eq!(cloud.left(), []);
    keeps.agrees();
}

#[test]
fn nothing_starts_from_a_disk_that_is_gone_or_that_everybody_can_use() {
    let keeps = Keeps::new();
    let cloud = keeps.computer.cloud();
    keeps.computer.up("demo", &[]);
    for name in ["gone", "open"] {
        keeps
            .computer
            .result(&["snapshot", "make", "demo", "--name", name]);
    }
    keeps.computer.result(&["down", "demo"]);
    cloud.delete_in_console(&keeps.place("snapshot", "gone"));
    cloud.open_to_all(&keeps.place("snapshot", "open"));
    let starts = cloud.starts();
    for (name, cause) in [("gone", Cause::NoImage), ("open", Cause::NotPrivate)] {
        let (code, answer) = keeps
            .computer
            .json(&["up", "--type", "t3.small", "--from", name]);
        assert_eq!(code, i32::from(cause.exit_code()), "{name}: {answer}");
    }
    assert_eq!(cloud.starts(), starts);
    assert_eq!(cloud.left(), []);
}

/// The record alone says it, so nobody is asked.
#[test]
fn a_command_in_a_container_needs_docker_on_the_server() {
    let keeps = Keeps::new();
    let cloud = keeps.computer.cloud();
    keeps.computer.up("demo", &[]);
    cloud.take_docker(&cloud.left()[0].id);
    let words = ["exec", "--in", "ubuntu:24.04", "demo", "--", "true"];
    let (code, answer) = keeps.computer.json_of(&words);
    assert_eq!(code, i32::from(Cause::NoContainers.exit_code()), "{answer}");
}

#[test]
fn a_recipe_that_changed_since_shows() {
    let keeps = Keeps::with_a_recipe(SETUP);
    keeps.computer.result(&["image", "build", "tools"]);
    let shown = keeps.computer.result(&["image", "show", "tools"]);
    assert_eq!(shown["recipe_changed"], json!(false), "{shown}");
    fs::write(keeps.here("recipe/setup.sh"), "true\n").expect("written");
    let shown = keeps.computer.result(&["image", "show", "tools"]);
    assert_eq!(shown["recipe_changed"], json!(true), "{shown}");
}
