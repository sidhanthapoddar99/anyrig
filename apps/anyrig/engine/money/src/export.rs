//! A report as a file that other programs read.

use std::{fs::OpenOptions, io::Write, os::unix::fs::OpenOptionsExt, path::Path, str::FromStr};

use anyrig_base::files;
use anyrig_caps::Book;
use anyrig_store::Records;
use anyrig_types::{
    answer::Envelope,
    cause::{Cause, Refusal},
    words::is_unseen,
};
use serde_json::{Map, Value};

use crate::{
    Desk, Report,
    report::{
        Ask, Cell, HoursSeen, IDLE, Known, Lines, WAITING, cost, days, idle_cells, kept, money,
        runs, servers, text, waiting_cells,
    },
};

/// What a program can read. Every table program reads the first, and every other program the second.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Csv,
    Json,
}

impl Format {
    /// By what the name of the file ends with.
    pub fn of(path: &Path) -> Result<Self, Refusal> {
        let end = path.extension().and_then(|end| end.to_str());
        match end.map(str::to_ascii_lowercase).as_deref() {
            Some("csv") => Ok(Self::Csv),
            Some("json") => Ok(Self::Json),
            _ => Err(Refusal::new(
                Cause::Usage,
                format!("{} does not say in which form to write it", path.display()),
                "Let its name end with .csv or .json",
            )),
        }
    }
}

impl Format {
    /// What the name of its file ends with.
    pub const fn word(self) -> &'static str {
        match self {
            Self::Csv => "csv",
            Self::Json => "json",
        }
    }
}

impl FromStr for Format {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        match text {
            "csv" => Ok(Self::Csv),
            "json" => Ok(Self::Json),
            _ => Err("use csv or json".to_owned()),
        }
    }
}

/// Which rows go into the file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Rows {
    /// Those of the report.
    #[default]
    Groups,
    Servers,
    /// The buckets, snapshots and images.
    Kept,
    /// With every command line, which can hold a secret.
    Runs,
    Days,
}

impl Rows {
    pub const WORDS: [&str; 5] = ["groups", "servers", "kept", "runs", "days"];

    pub const fn word(self) -> &'static str {
        Self::WORDS[self as usize]
    }
}

impl FromStr for Rows {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        match text {
            "groups" => Ok(Self::Groups),
            "servers" => Ok(Self::Servers),
            "kept" => Ok(Self::Kept),
            "runs" => Ok(Self::Runs),
            "days" => Ok(Self::Days),
            _ => Err(format!("use one of: {}", Self::WORDS.join(", "))),
        }
    }
}

/// The whole text of the file.
pub fn export(
    desk: Desk<'_>,
    records: &Records,
    book: &Book<'_>,
    ask: &Ask,
    seen: &HoursSeen,
    (rows, format): (Rows, Format),
) -> Result<String, Refusal> {
    let starters = desk.store.starters()?;
    let known = Known {
        hours: seen,
        starters: &starters,
    };
    let lines = match rows {
        Rows::Groups => {
            let report = Report::make(desk, book, ask, seen)?;
            if format == Format::Json {
                return json(&report);
            }
            groups(&report)
        }
        Rows::Servers => servers(book, ask, known)?,
        Rows::Kept => kept(book, ask, known)?,
        Rows::Runs => runs(records, book, ask, known),
        Rows::Days => days(desk, book, ask, known)?,
    };
    match format {
        Format::Csv => Ok(csv(&lines)),
        Format::Json => json(&objects(lines)),
    }
}

fn groups(report: &Report) -> Lines {
    let row = |row: &crate::ReportRow| {
        let units: Vec<_> = row.units.iter().map(|its| its.text.clone()).collect();
        let [amount, at_least] = cost(row);
        let mut cells = vec![
            text(&row.name),
            text(row.server.as_ref().map_or("", |id| id.as_str())),
            text(row.kept_id.as_ref().map_or("", |id| id.as_str())),
            Cell::Number(row.servers.to_string()),
            Cell::Number(row.kept.to_string()),
            Cell::Number(row.seconds.to_string()),
            amount,
            at_least,
            money(row.kept_cost.micros()),
            row.before
                .map_or_else(|| text(""), |before| money(before.micros())),
            text(units.join(" + ")),
        ];
        cells.extend(idle_cells(row.idle.as_ref()));
        cells.extend(waiting_cells(row.waiting.as_ref()));
        cells.push(text("USD"));
        cells
    };
    Lines {
        head: vec![
            "name",
            "server_id",
            "kept_id",
            "servers",
            "kept",
            "seconds",
            "cost_usd",
            "cost_is_at_least",
            "kept_cost_usd",
            "before_usd",
            "units",
            IDLE[0],
            IDLE[1],
            IDLE[2],
            IDLE[3],
            WAITING[0],
            WAITING[1],
            "currency",
        ],
        rows: report.rows.iter().map(row).collect(),
    }
}

/// One object for each line, by the names of the columns. An empty cell is null, because nobody knows it.
fn objects(lines: Lines) -> Vec<Value> {
    let Lines { head, rows } = lines;
    let object = |row: Vec<Cell>| {
        let cells = head.iter().zip(row).map(|(name, cell)| {
            let value = match cell {
                Cell::Text(text) if text.is_empty() => Value::Null,
                Cell::Text(text) => Value::String(text),
                // An amount stays a text, because a reader of JSON may round a number with six decimals.
                Cell::Number(number) => match number.parse::<i64>() {
                    Ok(number) => Value::from(number),
                    Err(_) => Value::String(number),
                },
                Cell::Is(is) => Value::Bool(is),
            };
            ((*name).to_owned(), value)
        });
        Value::Object(cells.collect::<Map<_, _>>())
    };
    rows.into_iter().map(object).collect()
}

/// The same envelope as every other JSON answer.
fn json(result: &impl serde::Serialize) -> Result<String, Refusal> {
    serde_json::to_string_pretty(&Envelope::new(Ok(result)))
        .map(|text| text + "\n")
        .map_err(|e| Refusal::internal(format!("The report could not be written: {e}")))
}

/// Names first, then the lines, as RFC 4180 has it.
fn csv(lines: &Lines) -> String {
    let mut out = lines.head.join(",");
    out.push_str("\r\n");
    for row in &lines.rows {
        let cells: Vec<_> = row.iter().map(cell).collect();
        out.push_str(&cells.join(","));
        out.push_str("\r\n");
    }
    out
}

fn cell(cell: &Cell) -> String {
    let text = match cell {
        Cell::Number(number) => return number.clone(),
        Cell::Is(is) => return is.to_string(),
        Cell::Text(text) => text,
    };
    // Nothing in it may change the terminal of somebody who prints the file. The end of a line is a part of a command.
    let hides = |c: char| is_unseen(c) && !matches!(c, '\n' | '\r' | '\t');
    let text = text.replace(hides, "?");
    // A table program runs a text that begins like a formula, some also behind spaces or with the wide signs of East
    // Asian keyboards. Anybody can call a server so.
    let first = text.trim_start().chars().next();
    let is_formula = text.starts_with(['\t', '\r', '\n'])
        || matches!(
            first,
            Some('=' | '+' | '-' | '@' | '＝' | '＋' | '－' | '＠')
        );
    let text = if is_formula { format!("'{text}") } else { text };
    // Some countries' table programs cut a line at a semicolon, and what follows would be a cell of its own.
    if text.contains([',', ';', '"', '\t', '\r', '\n']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text
    }
}

/// Writes it so that only this person can read it. A file that is there already stays, unless `force` says so.
pub fn write_file(path: &Path, content: &str, force: bool) -> Result<(), Refusal> {
    if force {
        return files::write_private(path, content.as_bytes());
    }
    let made = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(files::FILE_MODE)
        .open(path);
    let mut file = made.map_err(|e| {
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            return Refusal::new(
                Cause::Usage,
                format!(
                    "{} is there already, and it was not written over",
                    path.display()
                ),
                "Name another file, or add --force",
            );
        }
        files::refusal(path, "made", &e)
    })?;
    file.write_all(content.as_bytes())
        .and_then(|()| file.sync_all())
        .map_err(|e| files::refusal(path, "written", &e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_never_becomes_a_formula_and_comes_back_whole() {
        for (name, written) in [
            ("=1+1", "'=1+1"),
            ("@SUM(A1)", "'@SUM(A1)"),
            ("plain", "plain"),
            ("a,\"b\"\nc", "\"a,\"\"b\"\"\nc\""),
            ("-1,2", "\"'-1,2\""),
            (" =1+1", "' =1+1"),
            ("＝1+1", "'＝1+1"),
            ("a;=1+1", "\"a;=1+1\""),
            ("a\u{1b}[2Jb", "a?[2Jb"),
        ] {
            assert_eq!(cell(&text(name)), written);
        }
        // A number is one, also below zero.
        assert_eq!(cell(&Cell::Number("-1".to_owned())), "-1");
    }
}
