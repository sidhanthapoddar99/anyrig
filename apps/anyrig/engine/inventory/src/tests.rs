use anyrig_base::{files, random};
use anyrig_types::{
    money::Usd,
    record::{RECORD_VERSION, Reservation, Run},
    server::{Account, Beside, Capacity, Server, ServerState},
};
use jiff::{SignedDuration, Timestamp};
use serde_json::json;

use super::*;

mod damaged;
mod groups;
mod limits;
mod lost;
mod problems;
mod samples;

/// Half past midnight on the 2nd in Kolkata, and still the 1st in UTC.
const NOW: &str = "2026-12-01T19:00:00Z";

struct Still(Timestamp);

#[async_trait::async_trait]
impl Clock for Still {
    fn now(&self) -> Timestamp {
        self.0
    }

    async fn sleep(&self, _: SignedDuration) {}
}

struct Rig {
    _dir: tempfile::TempDir,
    inventory: Inventory,
    node: Node,
}

impl Rig {
    fn new(config: &str) -> Self {
        let dir = tempfile::tempdir().expect("a folder");
        let home = Home::at(&dir.path().join("home")).expect("a home");
        files::write_private(&home.config(), config.as_bytes()).expect("written");
        let program = Program {
            version: "1.2.3".to_owned(),
            providers: vec![ProviderView {
                name: "aws".to_owned(),
                title: "AWS".to_owned(),
                built: false,
                tried: true,
            }],
            newer: |_| None,
            // It runs when a test says so.
            service: |home| ServiceView {
                runs: home.service_state().exists(),
                ..ServiceView::default()
            },
            notices: &[],
        };
        let clock = Still(at(NOW));
        let zone = TimeZone::get("Asia/Kolkata").expect("a zone");
        Self {
            node: Node::load(&home).expect("a node"),
            inventory: Inventory::new(home, program, Box::new(clock), zone),
            _dir: dir,
        }
    }

    fn write(&self, name: &str, created: &str, body: Body) -> RecordId {
        let created_at = at(created);
        let id = RecordId::from_parts(
            u64::try_from(created_at.as_millisecond()).expect("after 1970"),
            random::bytes().expect("random bytes"),
        );
        let record = Record {
            version: RECORD_VERSION,
            id: id.clone(),
            owner: self.node.id.clone(),
            requester: self.node.id.clone(),
            name: name.to_owned(),
            description: String::new(),
            project: (name != "loose").then(|| "weave".to_owned()),
            account: Account {
                provider: "aws".to_owned(),
                profile: "work".to_owned(),
                account_id: "1234".to_owned(),
            },
            labels: BTreeMap::new(),
            created_at,
            changed_at: created_at,
            body,
        };
        Store::open(self.inventory.home())
            .and_then(|store| store.write(|write| write.put(&record)))
            .expect("written");
        id
    }

    /// A server of two dollars an hour, and its reservation of eight.
    fn server(&self, name: &str, started: &str, end: &str, gone: Option<(&str, &str)>) -> RecordId {
        let id = self.write(
            name,
            started,
            Body::Server(Server {
                state: gone.map_or(ServerState::Proved, |_| ServerState::Gone),
                provider_id: Some("i-1".to_owned()),
                parts: Vec::new(),
                region: "us-east-1".to_owned(),
                server_type: "c7a.4xlarge".to_owned(),
                capacity: Capacity::OnDemand,
                price_per_hour: usd("2"),
                own_price: None,
                after_end_per_hour: None,
                beside: Beside::default(),
                reserved_end: at(end),
                proved_end: Some(at(end)),
                started_at: Some(at(started)),
                gone_at: gone.map(|(time, _)| at(time)),
                is_end_unknown: false,
                is_linked: false,
                not_running_since: None,
                request: None,
                group: None,
                job: None,
                from: None,
                taking: anyrig_types::server::Taking::default(),
            }),
        );
        self.write(
            name,
            started,
            Body::Reservation(Reservation {
                server: id.clone(),
                amount: usd("8"),
                spent: gone.map(|(_, spent)| usd(spent)),
            }),
        );
        id
    }

    /// A server that a stopped anyrig left in this state at `changed`, with a reservation of eight dollars.
    fn server_in(&self, state: ServerState, started: Option<&str>, changed: &str) -> RecordId {
        let id = self.write(
            "stuck",
            changed,
            Body::Server(Server {
                state,
                provider_id: Some("i-1".to_owned()),
                parts: Vec::new(),
                region: "us-east-1".to_owned(),
                server_type: "c7a.4xlarge".to_owned(),
                capacity: Capacity::OnDemand,
                price_per_hour: usd("2"),
                own_price: None,
                after_end_per_hour: None,
                beside: Beside::default(),
                reserved_end: at("2026-12-01T22:00:00Z"),
                proved_end: None,
                started_at: started.map(at),
                gone_at: (state == ServerState::Gone).then(|| at(changed)),
                is_end_unknown: false,
                is_linked: false,
                not_running_since: None,
                request: None,
                group: None,
                job: None,
                from: None,
                taking: anyrig_types::server::Taking::default(),
            }),
        );
        self.write(
            "stuck",
            changed,
            Body::Reservation(Reservation {
                server: id.clone(),
                amount: usd("8"),
                spent: (state == ServerState::Gone).then_some(Usd::ZERO),
            }),
        );
        id
    }

    /// Damages a record the way a broken disk or another version can, which the store itself never does.
    fn damage(&self, id: &RecordId, to: &str) {
        let sql = format!("UPDATE records SET {to} WHERE id = ?1");
        let changed = rusqlite::Connection::open(self.inventory.home().database())
            .and_then(|database| database.execute(&sql, [id.as_str()]))
            .expect("damaged");
        assert_eq!(changed, 1);
    }

    /// The record of what is set aside for this server.
    fn reservation(&self, server: &RecordId) -> RecordId {
        let records = Store::open(self.inventory.home()).and_then(|store| store.list(false));
        let mut records = records.expect("read").sound.into_iter();
        records
            .find(|one| matches!(&one.body, Body::Reservation(its) if its.server == *server))
            .expect("a reservation")
            .id
    }

    fn read(&self) -> Snapshot {
        self.inventory.read().expect("a snapshot")
    }
}

fn at(time: &str) -> Timestamp {
    time.parse().expect("a time")
}

fn usd(text: &str) -> Usd {
    Usd::parse(text).expect("an amount")
}

const CONFIG: &str = "[caps]\nday = 5\n\n[defaults]\naccount = \"main\"\n\n[accounts.main]\nprovider = \"aws\"\nprofile = \"work\"\nmonth = 50\n\n[servers.homelab]\nssh = \"sid@homelab\"\n";

#[test]
fn an_empty_home_shows_nothing_and_no_problem() {
    let snapshot = Rig::new("").read();
    assert!(snapshot.servers.is_empty() && snapshot.problems.is_empty());
    assert_eq!(snapshot.spending.month, Usd::ZERO);
    assert_eq!(snapshot.spending.days.len(), 30);
    assert_eq!(snapshot.spending.days[29].date, "2026-12-02");
    assert!(!snapshot.spending.at_least);
}

#[test]
fn a_cost_is_split_at_midnight_and_adds_up() {
    let rig = Rig::new(CONFIG);
    // Two hours: from half past ten in the evening until now, so one and a half before midnight.
    rig.server(
        "build",
        "2026-12-01T17:00:00Z",
        "2026-12-01T21:00:00Z",
        None,
    );
    let snapshot = rig.read();
    let spending = &snapshot.spending;
    assert_eq!(snapshot.servers[0].cost_so_far, Some(usd("4")));
    assert_eq!(spending.today, usd("1"));
    assert_eq!(spending.days[28].cost, usd("3"));
    assert_eq!(spending.month, usd("4"));
    assert_eq!(spending.per_hour, usd("2"));
    assert_eq!(spending.still_reserved, usd("4"));
    assert_eq!(spending.by_account[0].name, "main");
    assert_eq!(spending.by_account[0].seconds, 7200);
    assert_eq!(snapshot.accounts[0].today, usd("1"));
    assert_eq!(snapshot.accounts[0].open_servers, 1);
    assert!(snapshot.accounts[0].default);
}

#[test]
fn a_finished_server_costs_what_was_written_down_and_only_in_its_month() {
    let rig = Rig::new(CONFIG);
    // From one hour before December until one hour into it, in Kolkata.
    rig.server(
        "loose",
        "2026-11-30T17:30:00Z",
        "2026-11-30T21:30:00Z",
        Some(("2026-11-30T19:30:00Z", "3")),
    );
    let spending = rig.read().spending;
    assert_eq!(spending.month, usd("1.5"));
    assert_eq!(spending.days[27].cost, usd("1.5"));
    assert_eq!(spending.days[28].cost, usd("1.5"));
    assert_eq!(spending.today, Usd::ZERO);
    assert_eq!(spending.by_project[0].name, "");
    assert_eq!(spending.per_hour, Usd::ZERO);
}

#[test]
fn a_server_past_its_end_goes_on_costing_until_it_is_gone() {
    let rig = Rig::new(CONFIG);
    rig.server("late", "2026-12-01T13:00:00Z", "2026-12-01T17:00:00Z", None);
    let snapshot = rig.read();
    assert_eq!(snapshot.servers[0].cost_so_far, Some(usd("12")));
    assert_eq!(snapshot.spending.still_reserved, Usd::ZERO);
}

#[test]
fn a_server_says_what_is_still_set_aside_for_it() {
    let rig = Rig::new("");
    let gone = Some(("2026-12-01T17:00:00Z", "2"));
    rig.server("gone", "2026-12-01T16:00:00Z", "2026-12-01T20:00:00Z", gone);
    // One hour of four, and six hours of four.
    rig.server("new", "2026-12-01T18:00:00Z", "2026-12-01T22:00:00Z", None);
    rig.server("late", "2026-12-01T13:00:00Z", "2026-12-01T17:00:00Z", None);
    let snapshot = rig.read();
    let aside = |name: &str| {
        let mut servers = snapshot.servers.iter();
        let server = servers.find(|one| one.name == name).expect("it is there");
        server.still_reserved
    };
    assert_eq!(aside("gone"), None);
    assert_eq!(aside("new"), Some(usd("6")));
    assert_eq!(aside("late"), Some(Usd::ZERO));
    assert_eq!(snapshot.spending.still_reserved, usd("6"));
}

#[test]
fn a_day_begins_where_the_computer_is_now() {
    let mut rig = Rig::new("");
    let moved = std::sync::atomic::AtomicBool::new(false);
    rig.inventory.zone = Box::new(move || {
        let is_first = !moved.swap(true, std::sync::atomic::Ordering::Relaxed);
        TimeZone::get(if is_first { "Asia/Kolkata" } else { "UTC" }).expect("a zone")
    });
    let today = || rig.read().spending.days.pop().expect("30 days").date;
    assert_eq!(today(), "2026-12-02");
    assert_eq!(today(), "2026-12-01");
}

#[test]
fn what_ends_soonest_is_on_top_and_past_ones_follow() {
    let rig = Rig::new("");
    rig.server(
        "old",
        "2026-11-28T10:00:00Z",
        "2026-11-28T14:00:00Z",
        Some(("2026-11-28T11:00:00Z", "2")),
    );
    rig.server(
        "later",
        "2026-12-01T18:00:00Z",
        "2026-12-01T23:00:00Z",
        None,
    );
    rig.server(
        "sooner",
        "2026-12-01T18:30:00Z",
        "2026-12-01T20:00:00Z",
        None,
    );
    let names: Vec<_> = rig.read().servers.into_iter().map(|one| one.name).collect();
    assert_eq!(names, ["sooner", "later", "old"]);
}

#[test]
fn a_person_with_open_servers_hears_when_nobody_watches_them() {
    let rig = Rig::new(CONFIG);
    let note = || rig.read().service.note;
    let from = "2026-12-01T18:00:00Z";
    let past = "2026-12-01T19:00:00Z";
    rig.server("past", from, past, Some((past, "2")));
    assert_eq!(note(), None, "there is nothing to watch");
    let id = rig.server("build", from, "2026-12-01T22:00:00Z", None);
    let says = note().expect("a note");
    assert!(says.contains("anyrig service start"), "{says}");
    rig.damage(&id, "body = 'x'");
    assert!(note().is_some(), "it is still open");
    files::write_private(&rig.inventory.home().service_state(), b"{}").expect("written");
    assert_eq!(note(), None);
}

#[test]
fn a_run_names_its_server() {
    let rig = Rig::new("");
    let server = rig.server(
        "build",
        "2026-12-01T18:00:00Z",
        "2026-12-01T22:00:00Z",
        None,
    );
    rig.write(
        "tests",
        "2026-12-01T18:10:00Z",
        Body::Run(Run::new(
            server,
            vec!["cargo".to_owned(), "test".to_owned()],
        )),
    );
    let runs = rig.read().runs;
    assert_eq!(runs[0].server_name.as_deref(), Some("build"));
}

#[test]
fn a_wrong_config_is_a_problem_and_hides_no_server() {
    let rig = Rig::new("[caps]\ndaily = 5\n");
    rig.server(
        "build",
        "2026-12-01T18:00:00Z",
        "2026-12-01T22:00:00Z",
        None,
    );
    let snapshot = rig.read();
    assert_eq!(snapshot.problems[0].refusal.cause, Cause::Config);
    assert_eq!(snapshot.servers.len(), 1);
    assert_eq!(snapshot.servers[0].account, None);
}

#[test]
fn a_config_that_must_not_be_read_is_a_problem_with_the_config() {
    use std::{fs, os::unix};
    let rig = Rig::new(CONFIG);
    let file = rig.inventory.home().config();
    fs::set_permissions(&file, unix::fs::PermissionsExt::from_mode(0o644)).expect("changed");
    let problem = rig.read().problems.remove(0).refusal;
    assert_eq!(problem.cause, Cause::Config);
    assert!(problem.fix.contains("chmod"), "{problem:?}");

    let elsewhere = file.with_extension("elsewhere");
    fs::rename(&file, &elsewhere).expect("moved");
    unix::fs::symlink(&elsewhere, &file).expect("a link");
    assert_eq!(rig.read().problems[0].refusal.cause, Cause::Config);
}

#[test]
fn a_changed_setting_shows_with_its_line() {
    let rig = Rig::new(CONFIG);
    rig.inventory
        .change("caps.day", &json!("7.5"))
        .expect("changed");
    let settings = rig.read().settings;
    let day = settings
        .fields
        .iter()
        .find(|one| one.field.key == "caps.day")
        .expect("the field");
    assert_eq!((day.value.clone(), day.line), (json!(7_500_000), Some(2)));
    let hours = settings
        .fields
        .iter()
        .find(|one| one.field.key == "caps.hours")
        .expect("the field");
    assert_eq!((hours.value == hours.default, hours.line), (true, None));
    assert!(
        settings
            .in_force
            .iter()
            .any(|one| one.key == "servers.homelab.ssh")
    );
}
