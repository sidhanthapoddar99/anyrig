//! `anyrig report`: where the time and the money went, on the screen or in a file. It asks no provider.

use std::path::PathBuf;

use anyrig_actions::money;
use anyrig_base::home::Home;
use anyrig_config::Config;
use anyrig_money::{Ask, By, Format, Idle, Month, Net, ReportRow, Rows, Sort, write_file};
use anyrig_types::{
    cause::Refusal,
    words::{clean, cost, hours},
};
use anyrig_usage::hours_seen;
use jiff::{Timestamp, tz::TimeZone};
use schemars::JsonSchema;
use serde::Serialize;

use crate::{
    commands::PROVIDERS,
    output::{Answer, Output},
    since::{Since, since},
    table::{NONE, table_of_used},
};

#[derive(Debug, clap::Args)]
pub(crate) struct Report {
    /// One month, such as 2026-12. The default is the one that runs now
    #[arg(long, value_name = "MONTH", conflicts_with = "since")]
    month: Option<Month>,
    /// Since then instead, such as 24h, 7d or 2026-12-01
    #[arg(long, value_name = "WHEN", value_parser = since)]
    since: Option<Since>,
    /// What each line stands for: day, month, project, account, provider, type, region, asker, server or
    /// label:<name>
    #[arg(long, value_name = "WHAT", default_value = "project")]
    by: By,
    /// What comes first: cost, hours, idle, idle-cost or name
    #[arg(long, value_name = "WHAT", default_value = "cost")]
    sort: Sort,
    /// Only so many lines. The total still counts all of them
    #[arg(long, value_name = "NUMBER")]
    top: Option<usize>,
    /// Only what belongs to this project
    #[arg(long, value_name = "NAME")]
    project: Option<String>,
    /// Only what stands on this account in config.toml
    #[arg(long, value_name = "NAME")]
    account: Option<String>,
    /// Write it to this file, whose name ends with .csv or .json
    #[arg(long, value_name = "FILE")]
    export: Option<PathBuf>,
    /// What goes into the file: groups, servers, kept, runs or days. The runs hold every command line, and one
    /// can hold a secret
    #[arg(
        long,
        value_name = "WHAT",
        default_value = "groups",
        requires = "export"
    )]
    rows: Rows,
    /// Write over a file that is there already
    #[arg(long, requires = "export")]
    force: bool,
}

/// The file that was written.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct Exported {
    pub(crate) file: String,
    pub(crate) bytes: usize,
}

/// From when until when a report goes.
pub(super) fn times(
    month: Option<Month>,
    since: Option<Since>,
    now: Timestamp,
    zone: &TimeZone,
) -> Result<(Timestamp, Timestamp), Refusal> {
    match since {
        Some(since) => Ok((since.at(now, zone)?, now)),
        None => month.unwrap_or_else(|| Month::at(now, zone)).edges(zone),
    }
}

pub(crate) fn run(asked: &Report, output: Output) -> Result<(), Refusal> {
    let home = Home::open()?;
    let config = Config::read(&home.config(), PROVIDERS.names)?;
    let ask = |now: Timestamp, zone: &TimeZone| {
        let (from, to) = times(asked.month, asked.since, now, zone)?;
        Ok(Ask {
            from,
            to,
            by: asked.by.clone(),
            sort: asked.sort,
            top: asked.top,
            project: asked.project.clone(),
            account: asked.account.clone(),
        })
    };
    let Some(file) = &asked.export else {
        return output.answer(&money::report(PROVIDERS, &home, &config, hours_seen, ask)?);
    };
    // Its name is looked at first, so that a wrong one costs no work.
    let what = (asked.rows, Format::of(file)?);
    let content = money::report_file(PROVIDERS, &home, &config, hours_seen, ask, what)?;
    write_file(file, &content, asked.force)?;
    output.answer(&Exported {
        file: file.display().to_string(),
        bytes: content.len(),
    })
}

impl Answer for Exported {
    fn text(&self) -> String {
        format!("Written to {}. Only you can read it.\n", clean(&self.file))
    }
}

/// Each cell of a line. `knows_idle` is false when nobody knows it of any line, and a sentence says so instead.
fn row(row: &ReportRow, knows_idle: bool) -> [String; 11] {
    let units: Vec<_> = row.units.iter().map(|its| its.text.clone()).collect();
    let or_none = |text: Option<String>| text.unwrap_or_else(|| NONE.to_owned());
    let at_least = if row.at_least { "at least " } else { "" };
    let idle = |words: fn(&Idle) -> &String| match &row.idle {
        Some(its) => words(its).clone(),
        None if knows_idle => "not known".to_owned(),
        None => NONE.to_owned(),
    };
    [
        row.name.clone(),
        row.servers.to_string(),
        hours(row.seconds),
        format!("{at_least}{}", cost(row.cost)),
        or_none((row.kept > 0).then(|| cost(row.kept_cost))),
        idle(|its| &its.time_words),
        idle(|its| &its.cost_words),
        or_none(row.waiting.as_ref().map(|its| its.text.clone())),
        or_none(row.before.map(cost)),
        or_none(Some(units.join(" + ")).filter(|text| !text.is_empty())),
        or_none(row.billed.map(Net::text)),
    ]
}

impl Answer for anyrig_money::Report {
    fn text(&self) -> String {
        if self.rows.is_empty() {
            let at_least = if self.at_least {
                " The cost of something cannot be told."
            } else {
                ""
            };
            return format!("Nothing ran and nothing was kept in that time.{at_least}\n");
        }
        let columns = [
            ("Name", false),
            ("Servers", true),
            ("Time", true),
            ("Cost", true),
            ("Of it kept", true),
            ("Idle", true),
            ("Idle cost", true),
            ("Waited in a pool", true),
            ("The time before", true),
            ("Units", true),
            ("The bill", true),
        ];
        let knows_idle = self.rows.iter().any(|one| one.idle.is_some());
        let all = self.rows.iter().chain([&self.total]);
        let rows: Vec<_> = all.map(|one| row(one, knows_idle)).collect();
        let mut text = table_of_used(columns, &rows);
        if self.at_least {
            text += "\nThe cost of something cannot be told, so the sums are the least it can be. To see the past \
                     ones: anyrig cost --not-known\n";
        }
        text += match &self.total.idle {
            _ if !knows_idle => "\nHow long the servers stood idle is not known.\n",
            Some(its) if !its.at_least => "",
            _ => {
                "\nNobody saw some of the time. It counts neither as idle nor as busy, so the servers may have stood \
                 idle for longer.\n"
            }
        };
        text
    }
}
