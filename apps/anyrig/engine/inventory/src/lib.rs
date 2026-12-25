//! What there is: servers, runs, cost, accounts, settings and problems, read from the home for every face
//! of anyrig. It asks no provider and changes no record.

mod damaged;
mod groups;
mod kept;
mod limits;
mod lost;
pub mod measure;
mod own;
mod problems;
pub mod samples;
mod spending;
pub mod standing;
pub mod view;
mod waiting;

use std::{collections::BTreeMap, path::PathBuf};

use anyrig_base::{clock::Clock, home::Home, node::Node, proof::Proof};
use anyrig_caps::{Book, Cost, KeptMoney, Money, Stated, sum};
use anyrig_config::{Config, FIELDS, Place};
use anyrig_store::{Damaged, Store};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::{NodeId, RecordId},
    record::{Body, Record},
    units,
};
use jiff::{Timestamp, tz::TimeZone};
use serde_json::Value;

use crate::{
    lost::Lost,
    problems::stuck,
    spending::{Calendar, add_up},
    view::{
        AccountView, Computer, CopyView, Limit, Notice, Problem, ProviderView, RunView, ServerView,
        ServiceView, SettingView, Settings, Snapshot, Spending, UnitsLimit,
    },
};

/// Said where servers are open and no service watches them. No end depends on it, so it is no problem.
const NOT_WATCHED: &str = "The background service does not run, so nobody watches while no terminal is open. Each \
     server still ends by itself. Start it: anyrig service start";

/// What the program knows and a home does not.
#[derive(Clone, Debug)]
pub struct Program {
    pub version: String,
    pub providers: Vec<ProviderView>,
    /// Gives the newer release that the last look found.
    pub newer: fn(&Home) -> Option<String>,
    /// Says how the background service stands.
    pub service: fn(&Home) -> ServiceView,
    /// What a person should know although nothing is wrong. None of these asks anybody.
    pub notices: &'static [Notices],
}

/// Says what is worth a word in this home. The crates that know such things build on this one, so the program hands
/// them in.
pub type Notices = fn(&Seen<'_>) -> Result<Vec<Notice>, Refusal>;

/// A home as it was just read. Whoever has something to say about it works from the same records, the same moment
/// and the same count of the money as every face.
pub struct Seen<'a> {
    pub home: &'a Home,
    pub store: &'a Store,
    pub config: &'a Config,
    pub book: &'a Book<'a>,
    pub zone: &'a TimeZone,
    pub snapshot: &'a Snapshot,
}

/// Reads one home. It opens the files anew each time, so it holds nothing between two looks.
pub struct Inventory {
    home: Home,
    program: Program,
    clock: Box<dyn Clock>,
    zone: Box<dyn Fn() -> TimeZone + Send + Sync>,
    place: Option<Place>,
}

impl Inventory {
    /// `zone` says when a day begins. Without one it is the system's, asked for at each look, because a
    /// laptop can move to another zone while the service runs.
    pub fn new(
        home: Home,
        program: Program,
        clock: Box<dyn Clock>,
        zone: impl Into<Option<TimeZone>>,
    ) -> Self {
        let zone = zone.into();
        Self {
            home,
            program,
            clock,
            zone: Box::new(move || zone.clone().unwrap_or_else(TimeZone::system)),
            place: None,
        }
    }

    /// The same, and it looks for a project file at this place.
    pub fn in_project(mut self, place: Place) -> Self {
        self.place = Some(place);
        self
    }

    pub const fn home(&self) -> &Home {
        &self.home
    }

    /// Changes one setting in the file, or takes it back to its default when `new` is null.
    pub fn change(&self, key: &str, new: &Value) -> Result<(), Refusal> {
        Config::change(&self.home, &self.provider_names(), key, new).map(drop)
    }

    /// Everything, as it stands now. An error in the config or in one record is part of the answer and does
    /// not stop it, because a person must still see that a server is open.
    pub fn read(&self) -> Result<Snapshot, Refusal> {
        let now = self.clock.now();
        let node = Node::load(&self.home)?;
        let proofs = self.home.proofs()?;
        let kept_proofs = self.home.kept_proofs()?;
        let store = Store::open(&self.home)?;
        let records = store.list(false)?;
        let mut reasons = store.choices()?;
        let starters = store.starters()?;
        let mut lost = Lost::among(proofs, &records, &self.home);
        let (lost_kept, lost_problems) = kept::lost(kept_proofs, &records, &self.home);
        let mut problems: Vec<Problem> = Vec::new();
        let mut config =
            Config::read(&self.home.config(), &self.provider_names()).unwrap_or_else(|e| {
                // One cause, whatever is wrong with the file, because it says that the defaults here are
                // not what the person has set.
                let cause = Cause::Config;
                problems.push(Refusal { cause, ..e }.into());
                Config::default()
            });
        match self
            .place
            .as_ref()
            .map(|its| its.read(&self.provider_names()))
        {
            Some(Ok(project)) => config.project = project,
            // Nothing starts from here until it is right, and everything else goes on.
            Some(Err(why)) => problems.push(why.into()),
            None => {}
        }
        if let Some(warning) = node.warning {
            problems.push(
                Refusal::new(
                    Cause::Home,
                    warning,
                    "Set ANYRIG_HOME to a new folder on this computer",
                )
                .into(),
            );
        }
        problems.append(&mut lost.problems);
        problems.extend(lost_problems);
        problems.extend(records.sound.iter().filter_map(|record| stuck(record, now)));
        problems.extend(
            records
                .sound
                .iter()
                .filter_map(|record| kept::problem(record, now)),
        );
        let zone = (self.zone)();
        let calendar = Calendar::at(now, zone.clone())?;
        let book = Book::open(&records, &lost.ids, &config, now, &zone)?.and_lost_kept(&lost_kept);
        let is_missed = |one: &Money<'_>| one.record.is_open() && one.reservation.is_none();
        problems.extend(damaged::problems(
            &records.damaged,
            book.servers.iter().any(is_missed),
            &book.hidden,
            calendar.oldest,
        ));
        let mut costs: Vec<_> = book
            .servers
            .iter()
            .map(|money| {
                let mut server = server_view(money, &node.id);
                server.chosen_because = reasons.remove(&server.id);
                server.started_for = starters.of(money.record);
                (server, money.cost)
            })
            .collect();
        costs.sort_by_key(|(server, _)| {
            let soonest = server.open.then_some(server.reserved_end);
            (!server.open, soonest, std::cmp::Reverse(server.created_at))
        });
        let names: BTreeMap<_, _> = costs
            .iter()
            .map(|(server, _)| (server.id.clone(), server.name.clone()))
            .chain(own::names(&records.sound))
            .collect();
        let damaged = &records.damaged;
        let stated: Vec<_> = book.stated().collect();
        let spending = add_up(&costs, &stated, &book.kept, &calendar, &book.hidden)?;
        let is_lost = !lost.ids.is_empty();
        let servers: Vec<_> = costs.iter().map(|(server, _)| server).collect();
        let groups = groups::among(&servers)?;
        let waiting = waiting::among(&servers)?;
        let open_servers = costs.iter().filter(|(server, _)| server.open).count()
            + damaged::open_servers(damaged).count()
            + lost.ids.len();
        let mut service = (self.program.service)(&self.home);
        if open_servers > 0 && !service.runs {
            service.note = Some(NOT_WATCHED.to_owned());
        }
        let mut kept: Vec<_> = book
            .kept
            .iter()
            .map(|money| kept::view(money, now))
            .collect();
        kept::sort(&mut kept);
        // Something kept that nobody can read here may cost more every day.
        let is_kept_hidden = !lost_kept.is_empty() || damaged::open_kept(damaged).next().is_some();
        let mut snapshot = Snapshot {
            read_at: now,
            computer: Computer {
                id: node.id,
                name: rustix::system::uname()
                    .nodename()
                    .to_string_lossy()
                    .into_owned(),
                system: std::env::consts::OS.to_owned(),
                processor: std::env::consts::ARCH.to_owned(),
                version: self.program.version.clone(),
                newer: (self.program.newer)(&self.home),
                home: self.home.root().display().to_string(),
            },
            groups,
            waiting,
            runs: runs(&records.sound, &names, &self.home, now),
            copies: copies(&records.sound, &names),
            kept,
            spending: Spending {
                at_least: spending.at_least
                    || is_lost
                    || is_kept_hidden
                    || damaged::open_servers(damaged).next().is_some(),
                open_at_least: spending.open_at_least
                    || is_lost
                    || damaged::open_servers(damaged).next().is_some(),
                kept_at_least: is_kept_hidden,
                ..spending
            },
            limits: book.taken()?.into_iter().map(Limit::from).collect(),
            units: book
                .units_taken()
                .into_iter()
                .map(UnitsLimit::from)
                .collect(),
            providers: self.program.providers.clone(),
            accounts: accounts(
                &config,
                &costs,
                (&stated, &book.kept),
                &calendar,
                damaged,
                &lost.proofs,
            )?,
            own_servers: own::own_servers(&config, &records.sound, now),
            settings: self.settings(&config),
            project: config.project.clone(),
            open_servers,
            service,
            servers: costs.into_iter().map(|(server, _)| server).collect(),
            problems,
            notices: Vec::new(),
        };
        let seen = Seen {
            home: &self.home,
            store: &store,
            config: &config,
            book: &book,
            zone: &zone,
            snapshot: &snapshot,
        };
        let told: Vec<_> = self.program.notices.iter().map(|its| its(&seen)).collect();
        for its in told {
            match its {
                Ok(notices) => snapshot.notices.extend(notices),
                // A note that cannot be read hides no server.
                Err(why) => snapshot.problems.push(why.into()),
            }
        }
        Ok(snapshot)
    }

    fn provider_names(&self) -> Vec<&str> {
        self.program
            .providers
            .iter()
            .map(|provider| provider.name.as_str())
            .collect()
    }

    fn settings(&self, config: &Config) -> Settings {
        let in_force = config.settings();
        let defaults = Config::default().settings();
        let value = |all: &[anyrig_config::Setting], key: &str| {
            all.iter()
                .find(|setting| setting.key == key)
                .map_or((Value::Null, None), |one| (one.value.clone(), one.line))
        };
        Settings {
            file: self.home.config().display().to_string(),
            fields: FIELDS
                .iter()
                .map(|field| {
                    let (now, line) = value(&in_force, field.key);
                    SettingView {
                        field: *field,
                        value: now,
                        default: value(&defaults, field.key).0,
                        line,
                    }
                })
                .collect(),
            in_force,
        }
    }
}

fn server_view(money: &Money<'_>, this: &NodeId) -> ServerView {
    let (record, server) = (money.record, money.server);
    let account = &record.account;
    ServerView {
        id: record.id.clone(),
        name: record.name.clone(),
        description: record.description.clone(),
        project: record.project.clone(),
        labels: record.labels.clone(),
        provider: account.provider.clone(),
        account: money.account.map(ToOwned::to_owned),
        profile: account.profile.clone(),
        account_id: account.account_id.clone(),
        region: server.region.clone(),
        server_type: server.server_type.clone(),
        capacity: server.capacity,
        state: server.state,
        open: record.is_open(),
        provider_id: server.provider_id.clone(),
        price_per_hour: server.price_per_hour,
        own_price: server.own_price.as_deref().cloned(),
        price: server.price(),
        created_at: record.created_at,
        started_at: server.started_at,
        proved_end: server.proved_end,
        reserved_end: server.reserved_end,
        gone_at: server.gone_at,
        is_end_unknown: server.is_end_unknown,
        has_ssh: !server.is_linked,
        not_running_since: server.not_running_since,
        taking: server.taking.clone(),
        cost_so_far: money.cost.map(|cost| cost.amount),
        cost: money.cost.map(|cost| {
            let used = money.units_since(Timestamp::MIN);
            units::spent(cost.amount, server.own_price.as_deref(), used)
        }),
        most_it_can_cost: money.most(),
        still_reserved: money.still_reserved,
        requester: record.requester.clone(),
        mine: record.requester == *this,
        group: server.group.clone(),
        is_of_a_job: server.job.is_some(),
        chosen_because: None,
        started_for: None,
    }
}

fn runs(
    records: &[Record],
    names: &BTreeMap<RecordId, String>,
    home: &Home,
    now: Timestamp,
) -> Vec<RunView> {
    let kept = |path: PathBuf| path.exists().then(|| path.display().to_string());
    let mut out: Vec<_> = records
        .iter()
        .filter_map(|record| match &record.body {
            Body::Run(run) => Some(RunView {
                id: record.id.clone(),
                server: run.server.clone(),
                server_name: names.get(&run.server).cloned(),
                provider: record.account.provider.clone(),
                requester: record.requester.clone(),
                project: record.project.clone(),
                name: record.name.clone(),
                command: run.command.clone(),
                folder: run.folder.clone(),
                started_at: record.created_at,
                ended_at: run.ended_at,
                exit_code: run.exit_code,
                ends_at: run.ends_at,
                ended_by: run.ended_by,
                may_still_run: run.ended_at.is_none() && run.lost_at.is_some(),
                cost: own::cost_of(record, run, now),
                stdout: kept(home.stdout(&record.id)),
                stderr: kept(home.stderr(&record.id)),
                is_sampled: run.sampled.is_some(),
            }),
            _ => None,
        })
        .collect();
    out.sort_by_key(|run| std::cmp::Reverse(run.started_at));
    out
}

fn copies(records: &[Record], names: &BTreeMap<RecordId, String>) -> Vec<CopyView> {
    let mut out: Vec<_> = records
        .iter()
        .filter_map(|record| match &record.body {
            Body::Copy(copy) => Some(CopyView {
                id: record.id.clone(),
                server: copy.server.clone(),
                server_name: names.get(&copy.server).cloned(),
                project: record.project.clone(),
                direction: copy.direction,
                from: copy.from.clone(),
                to: copy.to.clone(),
                files: copy.files,
                bytes: copy.bytes,
                outcome: copy.outcome,
                started_at: record.created_at,
                ended_at: copy.ended_at,
            }),
            _ => None,
        })
        .collect();
    out.sort_by_key(|copy| std::cmp::Reverse(copy.started_at));
    out
}

fn accounts(
    config: &Config,
    costs: &[(ServerView, Option<Cost>)],
    (stated, kept): (&[Stated<'_>], &[KeptMoney<'_>]),
    calendar: &Calendar,
    damaged: &[Damaged],
    lost: &[Proof],
) -> Result<Vec<AccountView>, Refusal> {
    config
        .accounts
        .iter()
        .map(|(name, account)| {
            let its = || {
                costs
                    .iter()
                    .filter(|(server, _)| server.account.as_ref() == Some(name))
            };
            let said = || {
                let its = |one: &&Stated<'_>| one.account == Some(name.as_str());
                stated.iter().filter(its).map(|one| &one.cost)
            };
            let since = |from| {
                let kept = kept.iter().filter(|one| one.account == Some(name));
                let kept = kept.map(|one| one.between(from, calendar.end));
                let kept = kept.collect::<Result<Vec<_>, _>>()?;
                sum(its()
                    .filter_map(|(_, cost)| cost.as_ref())
                    .chain(said())
                    .map(|cost| cost.between(from, calendar.end))
                    .chain(kept))
            };
            Ok(AccountView {
                name: name.clone(),
                provider: account.provider.clone(),
                profile: account.profile.clone(),
                region: account.region.clone(),
                default: config.defaults.account.as_ref() == Some(name),
                today: since(calendar.today)?,
                month: since(calendar.month)?,
                open_servers: its().filter(|(server, _)| server.open).count()
                    + damaged::open_servers(damaged)
                        .map(|one| (&one.account.provider, &one.account.profile))
                        .chain(lost.iter().map(|proof| (&proof.provider, &proof.profile)))
                        .filter(|its| *its == (&account.provider, &account.profile))
                        .count(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests;
