//! `anyrig report`: where the time and the money went, on the screen or in a file. It asks no provider.

use std::path::PathBuf;

use anyrig_actions::money;
use anyrig_base::home::Home;
use anyrig_config::Config;
use anyrig_money::{Ask, By, Format, Month, Net, ReportRow, Rows, Sort, write_file};
use anyrig_types::{
    cause::Refusal,
    words::{clean, cost},
};
use jiff::{Timestamp, tz::TimeZone};
use schemars::JsonSchema;
use serde::Serialize;

use crate::{
    commands::{PROVIDERS, cost::hours},
    output::{Answer, Output},
    since::{Since, since},
    table::table,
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
    /// What comes first
    #[arg(long, value_enum, value_name = "WHAT", default_value = "cost")]
    sort: First,
    /// Only so many lines. The total still counts all of them
    #[arg(long, value_name = "NUMBER")]
    top: Option<usize>,
    /// Only the servers of this project
    #[arg(long, value_name = "NAME")]
    project: Option<String>,
    /// Only the servers of this account in config.toml
    #[arg(long, value_name = "NAME")]
    account: Option<String>,
    /// Write it to this file, whose name ends with .csv or .json
    #[arg(long, value_name = "FILE")]
    export: Option<PathBuf>,
    /// What goes into the file: groups, servers, runs or days. The runs hold every command line, and one can hold
    /// a secret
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

#[derive(Clone, Copy, Debug, clap::ValueEnum)]
enum First {
    Cost,
    Hours,
    Name,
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
            sort: match asked.sort {
                First::Cost => Sort::Cost,
                First::Hours => Sort::Hours,
                First::Name => Sort::Name,
            },
            top: asked.top,
            project: asked.project.clone(),
            account: asked.account.clone(),
        })
    };
    let Some(file) = &asked.export else {
        return output.answer(&money::report(PROVIDERS, &home, &config, ask)?);
    };
    // Its name is looked at first, so that a wrong one costs no work.
    let what = (asked.rows, Format::of(file)?);
    let content = money::report_file(PROVIDERS, &home, &config, ask, what)?;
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

fn row(row: &ReportRow) -> [String; 7] {
    let units: Vec<_> = row.units.iter().map(|its| its.text.clone()).collect();
    let or_none = |text: Option<String>| text.unwrap_or_else(|| "-".to_owned());
    let at_least = if row.at_least { "at least " } else { "" };
    [
        row.name.clone(),
        row.servers.to_string(),
        hours(row.seconds),
        format!("{at_least}{}", cost(row.cost)),
        or_none(row.before.map(cost)),
        or_none(Some(units.join(" + ")).filter(|text| !text.is_empty())),
        or_none(row.billed.map(Net::text)),
    ]
}

impl Answer for anyrig_money::Report {
    fn text(&self) -> String {
        if self.rows.is_empty() {
            let at_least = if self.at_least {
                " The cost of some server cannot be told."
            } else {
                ""
            };
            return format!("Nothing ran in that time.{at_least}\n");
        }
        let columns = [
            ("Name", false),
            ("Servers", true),
            ("Time", true),
            ("Cost", true),
            ("The time before", true),
            ("Units", true),
            ("The bill", true),
        ];
        let mut rows: Vec<_> = self.rows.iter().map(row).collect();
        rows.push(row(&self.total));
        // A column that says nothing in any line is left out.
        let is_used = |at: usize| rows.iter().any(|row| row[at] != "-");
        let mut text = if is_used(5) || is_used(6) {
            table(columns, &rows)
        } else {
            let short =
                |row: &[String; 7]| -> [String; 5] { std::array::from_fn(|at| row[at].clone()) };
            let rows: Vec<_> = rows.iter().map(short).collect();
            table(std::array::from_fn::<_, 5, _>(|at| columns[at]), &rows)
        };
        if self.at_least {
            text += "\nThe cost of some server cannot be told, so the sums are the least it can be. To see the past \
                     ones: anyrig cost --not-known\n";
        }
        if self.total.idle_seconds.is_none() {
            text += "\nHow long the servers stood idle is not known.\n";
        }
        text
    }
}
