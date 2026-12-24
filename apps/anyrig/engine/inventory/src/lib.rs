//! What there is: servers, runs, cost, accounts, settings and problems, read from the home for every face
//! of anyrig. It asks no provider and changes no record.

mod damaged;
mod limits;
mod problems;
mod spending;
pub mod view;

use std::collections::BTreeMap;

use anyrig_base::{clock::Clock, home::Home, node::Node};
use anyrig_config::{Config, FIELDS};
use anyrig_store::{Damaged, Store};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    money::Usd,
    record::{Body, Record, Reservation},
    server::Account,
};
use jiff::tz::TimeZone;
use serde_json::Value;

use crate::{
    limits::limits,
    problems::stuck,
    spending::{Calendar, Cost, add_up, sum},
    view::{
        AccountView, Computer, CopyView, OwnServerView, Problem, ProviderView, RunView, ServerView,
        SettingView, Settings, Snapshot,
    },
};

/// What the program knows and a home does not.
#[derive(Clone, Debug)]
pub struct Program {
    pub version: String,
    pub providers: Vec<ProviderView>,
    /// Gives the newer release that the last look found.
    pub newer: fn(&Home) -> Option<String>,
}

/// Reads one home. It opens the files anew each time, so it holds nothing between two looks.
pub struct Inventory {
    home: Home,
    program: Program,
    clock: Box<dyn Clock>,
    zone: Box<dyn Fn() -> TimeZone + Send + Sync>,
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
        }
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
        let records = Store::open(&self.home)?.list(false)?;
        let mut problems: Vec<Problem> = Vec::new();
        let config =
            Config::read(&self.home.config(), &self.provider_names()).unwrap_or_else(|e| {
                // One cause, whatever is wrong with the file, because it says that the defaults here are
                // not what the person has set.
                let cause = Cause::Config;
                problems.push(Refusal { cause, ..e }.into());
                Config::default()
            });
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
        problems.extend(records.sound.iter().filter_map(|record| stuck(record, now)));
        let calendar = Calendar::at(now, (self.zone)())?;
        problems.extend(damaged::problems(&records.damaged, calendar.oldest));

        let reservations = reservations(&records.sound);
        let mut costs: Vec<_> = records
            .sound
            .iter()
            .filter_map(|record| {
                let server = record.server()?;
                let reservation = reservations.get(&record.id).copied();
                let cost = Cost::of(record, server, reservation, now);
                let mut view = server_view(record, reservation, &config)?;
                view.mine = record.requester == node.id;
                view.cost_so_far = cost.as_ref().map(|cost| cost.amount);
                view.still_reserved = view.most_it_can_cost.filter(|_| view.open).map(|all| {
                    let spent = view.cost_so_far.map_or(0, Usd::micros);
                    Usd::from_micros(all.micros().saturating_sub(spent))
                });
                Some((view, cost))
            })
            .collect();
        costs.sort_by_key(|(server, _)| {
            let soonest = server.open.then_some(server.reserved_end);
            (!server.open, soonest, std::cmp::Reverse(server.created_at))
        });
        let names: BTreeMap<_, _> = costs
            .iter()
            .map(|(server, _)| (server.id.clone(), server.name.clone()))
            .collect();
        let damaged = &records.damaged;
        Ok(Snapshot {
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
            runs: runs(&records.sound, &names),
            copies: copies(&records.sound, &names),
            spending: add_up(&costs, &calendar, damaged)?,
            limits: limits(&costs, &calendar, &config, now, damaged)?,
            providers: self.program.providers.clone(),
            accounts: accounts(&config, &costs, &calendar, damaged)?,
            own_servers: own_servers(&config),
            settings: self.settings(&config),
            open_servers: costs.iter().filter(|(server, _)| server.open).count()
                + damaged::open_servers(damaged).count(),
            servers: costs.into_iter().map(|(server, _)| server).collect(),
            problems,
        })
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

/// The reservation of each server, by the server's record.
fn reservations(records: &[Record]) -> BTreeMap<&RecordId, &Reservation> {
    records
        .iter()
        .filter_map(|record| match &record.body {
            Body::Reservation(reservation) => Some((&reservation.server, reservation)),
            _ => None,
        })
        .collect()
}

/// The name in the config of the account that this one is.
fn name_of<'a>(account: &Account, config: &'a Config) -> Option<&'a String> {
    let mut all = config.accounts.iter();
    all.find(|(_, one)| one.provider == account.provider && one.profile == account.profile)
        .map(|(name, _)| name)
}

fn server_view(
    record: &Record,
    reservation: Option<&Reservation>,
    config: &Config,
) -> Option<ServerView> {
    let server = record.server()?;
    let account = &record.account;
    Some(ServerView {
        id: record.id.clone(),
        name: record.name.clone(),
        description: record.description.clone(),
        project: record.project.clone(),
        labels: record.labels.clone(),
        provider: account.provider.clone(),
        account: name_of(account, config).cloned(),
        profile: account.profile.clone(),
        account_id: account.account_id.clone(),
        region: server.region.clone(),
        server_type: server.server_type.clone(),
        capacity: server.capacity,
        state: server.state,
        open: record.is_open(),
        provider_id: server.provider_id.clone(),
        price_per_hour: server.price_per_hour,
        created_at: record.created_at,
        started_at: server.started_at,
        proved_end: server.proved_end,
        reserved_end: server.reserved_end,
        gone_at: server.gone_at,
        cost_so_far: None,
        most_it_can_cost: reservation.map(|one| one.amount),
        still_reserved: None,
        requester: record.requester.clone(),
        mine: false,
    })
}

fn runs(records: &[Record], names: &BTreeMap<RecordId, String>) -> Vec<RunView> {
    let mut out: Vec<_> = records
        .iter()
        .filter_map(|record| match &record.body {
            Body::Run(run) => Some(RunView {
                id: record.id.clone(),
                server: run.server.clone(),
                server_name: names.get(&run.server).cloned(),
                project: record.project.clone(),
                name: record.name.clone(),
                command: run.command.clone(),
                started_at: record.created_at,
                ended_at: run.ended_at,
                exit_code: run.exit_code,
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
                direction: copy.direction,
                from: copy.from.clone(),
                to: copy.to.clone(),
                bytes: copy.bytes,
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
    calendar: &Calendar,
    damaged: &[Damaged],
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
            let since = |from| {
                sum(its()
                    .filter_map(|(_, cost)| cost.as_ref())
                    .map(|cost| cost.between(from, calendar.end)))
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
                        .filter(|one| name_of(&one.account, config) == Some(name))
                        .count(),
            })
        })
        .collect()
}

fn own_servers(config: &Config) -> Vec<OwnServerView> {
    config
        .servers
        .iter()
        .map(|(name, server)| OwnServerView {
            name: name.clone(),
            ssh: server.ssh.clone(),
            description: server.description.clone(),
            price_per_hour: server.usd_per_hour,
        })
        .collect()
}

#[cfg(test)]
mod tests;
