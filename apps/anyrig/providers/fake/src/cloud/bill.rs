//! What the fake cloud bills. Every amount follows from what ran, so a test can add it up by hand.

use anyrig_provider_contract::{Bill, Line, LineKind, Part, Tags, Thing};
use anyrig_types::{id::RecordId, money::Usd};
use jiff::{SignedDuration, Timestamp, ToSpan, civil::Date, tz::TimeZone};
use serde::{Deserialize, Serialize};

use super::{Cloud, Server};
use crate::{BILL_CREDIT, DISK_PRICE, TRAFFIC, Trouble, types};

/// After this long the bill of a month does not change any more.
const FINAL_AFTER: SignedDuration = SignedDuration::from_hours(3 * 24);
/// How far behind the bill is when a test asks for that.
const LATE: SignedDuration = SignedDuration::from_hours(2 * 24);

/// What the account has left, and what it was asked about money.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Purse {
    /// What is left of the one credit, and its last moment.
    pub(crate) credit: Usd,
    pub(crate) credit_expires: Option<Timestamp>,
    /// The units that are left, in thousandths, when it is paid in units.
    pub(crate) units: Option<u64>,
    pub(crate) bill_questions: usize,
}

impl Default for Purse {
    fn default() -> Self {
        Self {
            credit: Usd::from_micros(100_000_000),
            credit_expires: Some("2026-03-01T00:00:00Z".parse().expect("a time")),
            units: None,
            bill_questions: 0,
        }
    }
}

pub(super) fn midnight(day: Date) -> Timestamp {
    let day = day.to_zoned_datetime(TimeZone::UTC);
    day.expect("a day in the calendar").timestamp()
}

fn price_of(server: &Server) -> Usd {
    let price = types::price(&server.server_type);
    if server.is_spot {
        types::as_spot(price)
    } else {
        price
    }
}

/// What something at this price cost from `start` until `to`, so that the days next to each other add up to the
/// whole.
fn until(price: Usd, start: Timestamp, to: Timestamp) -> u64 {
    let cost = price.per_hour_for(to.duration_since(start));
    cost.expect("a small sum").micros()
}

impl Cloud {
    /// What the servers cost that anyrig started, all of them or those of one project.
    pub(crate) fn bill(&self, project: Option<&str>) -> Usd {
        let is_meant = |s: &&Server| project.is_none() || s.project.as_deref() == project;
        self.servers
            .iter()
            .filter(|s| s.ours)
            .filter(is_meant)
            .fold(Usd::ZERO, |sum, server| {
                let ended = server.gone_at.unwrap_or(self.now);
                let cleared = server.disk_gone_at.unwrap_or(self.now).max(ended);
                let price = price_of(server);
                let hours = price.per_hour_for(ended.duration_since(server.started_at));
                let after = DISK_PRICE.per_hour_for(cleared.duration_since(ended));
                [hours, after].into_iter().fold(sum, |sum, cost| {
                    sum.checked_add(cost.expect("a small sum"))
                        .expect("a small sum")
                })
            })
    }

    /// The type of each server of the open account that runs.
    pub(crate) fn running_types(&self) -> Vec<String> {
        self.visible().map(|s| s.server_type.clone()).collect()
    }

    /// The bill of the days from `from` until before `end`, by the second: each server, the disk that it left,
    /// its traffic, what is kept, tax of 10 percent and one credit. Tax and credit are for the whole account and carry no tag.
    pub(crate) fn bill_for(&self, from: Date, end: Date, trouble: Option<Trouble>) -> Bill {
        let counted = match trouble {
            Some(Trouble::CountsLate) => self.now - LATE,
            _ => self.now,
        };
        let to = midnight(end).min(counted);
        let mut lines = Vec::new();
        for server in &self.servers {
            if server.account_id == self.account_id {
                self.lines_of(server, (from, to), &mut lines);
            }
        }
        let of_servers = lines.len();
        self.kept_lines((from, to), &mut lines);
        // Such a line says no more than what was used.
        if matches!(trouble, Some(Trouble::TagsOff | Trouble::KeptTagOff)) {
            for line in &mut lines[of_servers..] {
                (line.tag, line.thing) = (None, None);
            }
        }
        let used: u64 = lines.iter().map(|line| line.amount.micros()).sum();
        let mut whole = |what: &str, kind, micros| {
            if micros > 0 {
                lines.push(Line {
                    day: from,
                    what: what.to_owned(),
                    kind,
                    part: Part::Other,
                    tag: None,
                    amount: Usd::from_micros(micros),
                    thing: None,
                });
            }
        };
        whole("fake: tax", LineKind::Tax, used / 10);
        whole(
            "fake: credit",
            LineKind::Credit,
            BILL_CREDIT.micros().min(used),
        );
        if trouble == Some(Trouble::TagsOff) {
            for line in &mut lines {
                line.tag = None;
            }
        }
        Bill {
            lines,
            is_final: trouble != Some(Trouble::CountsLate)
                && self.now >= midnight(end) + FINAL_AFTER,
            tags: match trouble {
                Some(Trouble::TagsOff) => Tags::NotSwitchedOn {
                    fix: "Switch anyrig's tag on for the bill in the fake's console".to_owned(),
                },
                Some(Trouble::KeptTagOff) => Tags::SeenOfServers {
                    fix: "Switch the tag of what is kept on in the fake's console".to_owned(),
                },
                _ => Tags::Seen,
            },
            counted_until: Some(counted),
            as_of: self.now,
        }
    }

    fn lines_of(&self, server: &Server, (from, to): (Date, Timestamp), lines: &mut Vec<Line>) {
        let ended = server.gone_at.unwrap_or(self.now);
        let cleared = server.disk_gone_at.unwrap_or(self.now).max(ended);
        let disk = server.disks.first();
        for (thing, id, price, start, stop) in [
            (
                Thing::Server,
                Some(&server.id),
                price_of(server),
                server.started_at,
                ended,
            ),
            (Thing::Disk, disk, DISK_PRICE, ended, cleared),
        ] {
            let mut day = from;
            while midnight(day) < to {
                let next = day.checked_add(1.day()).expect("a day in the calendar");
                let first = midnight(day).clamp(start, stop.max(start));
                let last = midnight(next).min(to).clamp(start, stop.max(start));
                let micros = until(price, start, last) - until(price, start, first);
                if micros > 0 {
                    lines.push(line(server.tag.as_ref(), day, thing, id, micros));
                }
                day = next;
            }
        }
        let began = server.started_at.to_zoned_datetime(TimeZone::UTC).date();
        if server.tag.is_some() && server.started_at < to && began >= from {
            lines.push(Line {
                part: Part::Traffic,
                what: "fake: traffic out".to_owned(),
                ..line(
                    server.tag.as_ref(),
                    began,
                    Thing::Server,
                    Some(&server.id),
                    TRAFFIC.micros(),
                )
            });
        }
    }
}

fn line(tag: Option<&RecordId>, day: Date, thing: Thing, id: Option<&String>, micros: u64) -> Line {
    Line {
        day,
        what: match thing {
            Thing::Disk => "fake: disk",
            _ => "fake: server",
        }
        .to_owned(),
        kind: LineKind::Use,
        part: Part::Of(thing),
        tag: tag.cloned(),
        amount: Usd::from_micros(micros),
        thing: id.cloned(),
    }
}
