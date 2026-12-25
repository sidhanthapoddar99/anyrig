//! Starts from an image over every way that leads to one: with a type, with what the job needs, several at once, for
//! a command alone, and in a project that names the image.

use anyrig_fake::{Operation, Trouble};
use anyrig_types::cause::Cause;
use serde_json::{Value, json};

use super::Keeps;
use crate::computer::PROJECT;

/// So many GiB on the disk of every server and of every copy of one.
const LARGE: u32 = 108;
/// $0.36 an hour, and five cents for the hundred GiB that no usual price has in it.
const HOUR: u64 = 410_000;

impl Keeps {
    fn with_an_image() -> Self {
        let keeps = Self::with_a_recipe(super::images::SETUP);
        keeps.computer.cloud().keeps_disks_of(LARGE);
        keeps.computer.result(&["image", "build", "tools"]);
        keeps
    }

    fn image(&self) -> Value {
        self.open("image")[0]["id"].clone()
    }

    /// What is set aside for all that is open.
    fn set_aside(&self) -> u64 {
        let all = self.computer.result(&["ps"]);
        let open = all["servers"].as_array().expect("a list").iter();
        open.map(|one| one["most_it_can_cost"].as_u64().expect("an amount"))
            .sum()
    }

    fn has_the_tools(&self, name: &str) {
        let said = self
            .computer
            .run(&["exec", name, "--", "test", "-e", "tools"]);
        assert!(said.status.success(), "{name} has not what the image has");
    }
}

#[test]
fn what_the_plan_says_is_set_aside_with_a_type_with_a_need_and_with_several() {
    let keeps = Keeps::with_an_image();
    let image = keeps.image();
    let need = ["--need", "cpus=2,mem=1G", "--account", "any"];
    let several = ["--count", "2", "--at-least", "1"];
    let cases = [
        (vec!["--type", "t3.small"], 1),
        (need.to_vec(), 1),
        ([&need[..], &several[..]].concat(), 2),
    ];
    for (words, servers) in cases {
        let up = ["up", "--image", "tools", "--for", "2h", "--name", "demo"];
        let up = [&up[..], &words].concat();
        let plan = keeps.computer.result(&[&up[..], &["--dry-run"]].concat());
        let most = match servers {
            1 => &plan["most_it_can_cost"],
            _ => &plan["most_they_can_cost"],
        };
        assert_eq!(*most, json!(HOUR * 2 * servers), "{words:?}: {plan}");
        let started = keeps.computer.result(&[&up[..], &["--yes"]].concat());
        assert_eq!(keeps.set_aside(), HOUR * 2 * servers, "{words:?}");
        let first = match servers {
            1 => &started,
            _ => &started["servers"][0],
        };
        assert_eq!(first["from"], image, "{started}");
        keeps.has_the_tools(first["id"].as_str().expect("an ID"));
        let disks = keeps.computer.cloud().disks_of_servers();
        assert!(
            disks
                .iter()
                .rev()
                .take(servers as usize)
                .all(|gib| *gib == LARGE)
        );
        let open = keeps.computer.result(&["ps"]);
        for one in open["servers"].as_array().expect("a list") {
            let id = one["id"].as_str().expect("an ID");
            keeps.computer.result(&["down", id]);
        }
    }
}

/// The project names the image once, and nobody has to say it again.
#[test]
fn a_project_with_an_image_starts_from_it_in_up_in_run_and_in_choose() {
    let keeps = Keeps::with_an_image();
    let project = format!("{PROJECT}image = \"tools\"\n");
    keeps.computer.project(&project);
    let need = ["--need", "cpus=2,mem=1G", "--for", "2h"];
    let chosen = keeps.computer.result(&[&["choose"], &need[..]].concat());
    assert_eq!(chosen["most"], json!(HOUR * 2), "{chosen}");
    let up = [&["up", "--name", "demo"], &need[..]].concat();
    let started = keeps.computer.result(&up);
    assert_eq!(started["from"], keeps.image(), "{started}");
    assert_eq!(started["most_it_can_cost"], json!(HOUR * 2), "{started}");
    keeps.has_the_tools("demo");
    keeps.computer.result(&["down", "demo"]);
    let run = ["run", "--need", "cpus=2,mem=1G", "--for", "1h", "--yes"];
    let words = [&run[..], &["--", "test", "-e", "tools"]].concat();
    let ran = keeps.computer.run(&words);
    assert!(
        ran.status.success(),
        "{}",
        String::from_utf8_lossy(&ran.stderr)
    );
    assert_eq!(keeps.computer.cloud().left(), []);
}

/// The same key gives the same server, and with another image it is another request.
#[test]
fn a_key_stands_for_its_image_too() {
    let keeps = Keeps::with_an_image();
    let up = ["up", "--need", "cpus=2,mem=1G", "--for", "2h", "--key", "k"];
    let with = [&up[..], &["--image", "tools"]].concat();
    let first = keeps.computer.result(&with);
    let again = keeps.computer.result(&with);
    assert_eq!(
        (&again["id"], &again["outcome"]),
        (&first["id"], &json!("reused"))
    );
    let starts = keeps.computer.cloud().starts();
    let (code, answer) = keeps.computer.json(&up);
    assert_ne!(code, 0, "{answer}");
    assert_eq!(keeps.computer.cloud().starts(), starts);
}

#[test]
fn an_image_that_lies_elsewhere_or_is_on_no_list_starts_nothing() {
    let keeps = Keeps::with_an_image();
    keeps.computer.cloud().go_wide();
    let starts = keeps.computer.cloud().starts();
    let need = ["up", "--need", "cpus=2,mem=1G", "--image", "tools", "--yes"];
    let far = [&need[..], &["--region", "elsewhere-1"]].concat();
    let why = keeps.computer.refused(&far, Cause::WrongRegion);
    assert!(why["fix"].to_string().contains("nowhere-1"), "{why}");
    let unknown = ["up", "--type", "t3.small", "--image", "other", "--yes"];
    let (code, answer) = keeps.computer.json(&unknown);
    assert_ne!(code, 0, "{answer}");
    assert_eq!(keeps.computer.cloud().starts(), starts);
}

/// A disk starts on no smaller one. So what somebody says of its size counts only as far as nobody knows better.
#[test]
fn a_size_that_was_said_too_small_never_leads_to_too_small_a_disk() {
    for is_said in [true, false] {
        let keeps = Keeps::new();
        let cloud = keeps.computer.cloud();
        cloud.keeps_disks_of(LARGE);
        keeps.computer.up("demo", &[]);
        let make = ["snapshot", "make", "demo", "--name", "disk"];
        let small = [&make[..], &["--most", "30G"]].concat();
        if is_said {
            // What it costs a month follows the disk too, and a person sees that first.
            let plan = keeps
                .computer
                .result(&[&small[..], &["--dry-run"]].concat());
            assert_eq!(plan["per_month"], json!(u64::from(LARGE) * 50_000));
        } else {
            cloud.hides_disks();
            let asked = [&make[..], &["--dry-run"]].concat();
            keeps.computer.refused(&asked, Cause::CannotTell);
        }
        // Until it is ready nobody knows how large it is either.
        cloud.make_trouble(Operation::Keep, Trouble::ReadyLate { minutes: 20 });
        keeps.computer.result(&small);
        let least = &keeps.open("snapshot")[0]["disk_gib"];
        assert_eq!(*least, json!(if is_said { LARGE } else { 30 }));
        cloud.pass_time(super::DAY);
        keeps.settles();
        let one = &keeps.open("snapshot")[0];
        assert_eq!(one["disk_gib"], json!(LARGE), "{one}");
        keeps.computer.up("again", &["--from", "disk"]);
        assert_eq!(cloud.disks_of_servers().last(), Some(&LARGE));
    }
}

/// It would make a copy and every later server dearer for nothing.
#[test]
fn a_size_that_was_said_too_large_changes_nothing() {
    let keeps = Keeps::new();
    keeps.computer.up("demo", &[]);
    let make = ["snapshot", "make", "demo", "--name", "disk", "--dry-run"];
    let plan = [&make[..], &["--most", "30G"]].concat();
    let plan = keeps.computer.result(&plan);
    assert_eq!(plan["per_month"], json!(8 * 50_000));
}
