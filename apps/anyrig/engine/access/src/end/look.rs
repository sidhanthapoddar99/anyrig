//! What systemd on a server says about the timer that ends it.

use std::iter;

use jiff::{SignedDuration, Timestamp};

use super::moment;

/// How far the server's clock may be from this one. Its end is late by as much.
const OFF: SignedDuration = SignedDuration::from_mins(1);
const FOLDER: &str = "/etc/systemd/system";
const SERVICE: &str = "anyrig-end.service";

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Look {
    clock: Timestamp,
    /// What is wrong with the unit that turns the server off.
    service: Option<String>,
    timers: Vec<Timer>,
}

#[derive(Debug, PartialEq, Eq)]
struct Timer {
    /// The moment in its name, in seconds.
    second: i64,
    /// What is wrong with it, when it is not certain to go off at that moment.
    flaw: Option<String>,
}

impl Look {
    /// Nothing when any part of the answer is missing or is something else than it should be.
    pub(super) fn read(said: &str) -> Option<Self> {
        let mut lines = said.lines();
        let clock = lines.next()?.strip_prefix("clock ")?.parse().ok()?;
        (lines.next()? == "service").then_some(())?;
        let service = flaw(&mut lines, &about(SERVICE), |line, expected| {
            line == expected
        })?;
        // After these words come the times of its last run.
        let action = "a(sasbttttuii) 1 \"/usr/bin/systemctl\" 3 \"/usr/bin/systemctl\" \"--no-block\" \
                      \"poweroff\" false ";
        let action = flaw(
            &mut lines,
            &[("ExecStart", action.to_owned())],
            |line, expected| line.starts_with(expected),
        )?;
        let mut timers = Vec::new();
        loop {
            let line = lines.next()?;
            if line == "end" {
                break;
            }
            let second: i64 = line.strip_prefix("timer ")?.parse().ok()?;
            let expected = expected(second)?;
            let flaw = flaw(&mut lines, &expected, |line, expected| line == expected)?;
            timers.push(Timer { second, flaw });
        }
        lines.next().is_none().then_some(Self {
            clock: Timestamp::from_second(clock).ok()?,
            service: service.or(action),
            timers,
        })
    }

    /// The one moment at which the server turns itself off, or why nobody can be certain of one. The question
    /// was asked and answered between these two moments.
    pub(super) fn end(&self, from: Timestamp, to: Timestamp) -> Result<Timestamp, String> {
        let [timer] = self.timers.as_slice() else {
            return Err(match self.timers.len() {
                0 => "it has no timer for that".to_owned(),
                many => format!("it has {many} timers for that, and only one may stand there"),
            });
        };
        if let Some(flaw) = self.service.as_ref().or(timer.flaw.as_ref()) {
            return Err(flaw.clone());
        }
        if self.clock < from - OFF || self.clock > to + OFF {
            return Err(format!(
                "its clock says {}, and here it is {to}",
                self.clock
            ));
        }
        Timestamp::from_second(timer.second).map_err(|e| e.to_string())
    }

    /// The first moment for which a timer is certain to go off.
    pub(super) fn first(&self) -> Option<i64> {
        let sound = self.timers.iter().filter(|timer| timer.flaw.is_none());
        let first = sound.map(|timer| timer.second).min();
        first.filter(|_| self.service.is_none())
    }

    /// Whether more than one timer stands there, as after a move that was cut off.
    pub(super) fn is_halfway(&self) -> bool {
        self.timers.len() > 1
    }
}

type Expected = (&'static str, String);

/// What systemd says about one of these units when it is what anyrig wrote, with nothing added.
fn about(unit: &str) -> Vec<Expected> {
    vec![
        ("LoadState", "s \"loaded\"".to_owned()),
        ("FragmentPath", format!("s \"{FOLDER}/{unit}\"")),
        ("DropInPaths", "as 0".to_owned()),
        ("NeedDaemonReload", "b false".to_owned()),
        ("Conditions", "a(sbbsi) 0".to_owned()),
        ("Asserts", "a(sbbsi) 0".to_owned()),
    ]
}

/// The same for the timer of this moment, once it is certain to go off then and at no other time.
fn expected(second: i64) -> Option<Vec<Expected>> {
    let [_, words] = moment(Timestamp::from_second(second).ok()?);
    let own = [
        ("UnitFileState", "s \"enabled\"".to_owned()),
        ("ActiveState", "s \"active\"".to_owned()),
        ("SubState", "s \"waiting\"".to_owned()),
        ("Unit", format!("s \"{SERVICE}\"")),
        ("TimersMonotonic", "a(stt) 0".to_owned()),
        ("RandomizedDelayUSec", "t 0".to_owned()),
        (
            "TimersCalendar",
            format!("a(sst) 1 \"OnCalendar\" \"{words} UTC\" {second}000000"),
        ),
        ("NextElapseUSecRealtime", format!("t {second}000000")),
    ];
    let about = about(&format!("anyrig-end-{second}.timer"));
    Some(about.into_iter().chain(own).collect())
}

/// Reads one line for each of these. Nothing when one is missing, and otherwise the first that differs.
fn flaw<'a>(
    lines: &mut impl Iterator<Item = &'a str>,
    expected: &[Expected],
    fits: impl Fn(&str, &str) -> bool,
) -> Option<Option<String>> {
    let said: Vec<_> = iter::from_fn(|| lines.next())
        .take(expected.len())
        .collect();
    if said.len() < expected.len() {
        return None;
    }
    let differs = said
        .iter()
        .zip(expected)
        .find(|(line, (_, expected))| !fits(line, expected));
    Some(differs.map(|(line, (name, expected))| {
        format!("the {name} of its timer is {line:?} and should be {expected:?}")
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: i64 = 1_767_240_000;

    /// What a server says that holds these timers and has the right time.
    fn said(timers: &[i64]) -> String {
        let mut lines = vec!["clock 1767225600".to_owned(), "service".to_owned()];
        let values = |all: Vec<Expected>| all.into_iter().map(|(_, value)| value);
        lines.extend(values(about(SERVICE)));
        lines.push(
            "a(sasbttttuii) 1 \"/usr/bin/systemctl\" 3 \"/usr/bin/systemctl\" \"--no-block\" \"poweroff\" \
             false 0 0 0 0 0 0 0"
                .to_owned(),
        );
        for second in timers {
            lines.push(format!("timer {second}"));
            lines.extend(values(expected(*second).expect("a time")));
        }
        lines.push("end\n".to_owned());
        lines.join("\n")
    }

    fn end(said: &str) -> Result<i64, String> {
        let now = "2026-01-01T00:00:00Z".parse().expect("a time");
        let look = Look::read(said).ok_or("unreadable")?;
        look.end(now, now).map(Timestamp::as_second)
    }

    #[test]
    fn one_whole_timer_is_an_end() {
        assert_eq!(end(&said(&[AT])), Ok(AT));
        // What runs between the question and the answer is not the server's fault.
        let look = Look::read(&said(&[AT])).expect("read");
        let at = |text: &str| text.parse::<Timestamp>().expect("a time");
        let long = look.end(at("2025-12-31T23:50:00Z"), at("2025-12-31T23:59:30Z"));
        assert!(long.is_ok(), "{long:?}");
    }

    #[test]
    fn anything_else_is_none() {
        for (from, to, says) in [
            ("s \"enabled\"", "s \"disabled\"", "UnitFileState"),
            ("s \"active\"", "s \"inactive\"", "ActiveState"),
            ("s \"waiting\"", "s \"elapsed\"", "SubState"),
            ("s \"loaded\"", "s \"masked\"", "LoadState"),
            ("/etc/systemd", "/run/systemd", "FragmentPath"),
            ("as 0", "as 1 \"/etc/x.conf\"", "DropInPaths"),
            ("b false", "b true", "NeedDaemonReload"),
            (
                "a(sbbsi) 0",
                "a(sbbsi) 1 \"x\" false false \"\" 0",
                "Conditions",
            ),
            ("a(stt) 0", "a(stt) 1 \"OnBootUSec\" 1 1", "TimersMonotonic"),
            ("\nt 0", "\nt 1", "RandomizedDelayUSec"),
            ("\"poweroff\"", "\"reboot\"", "ExecStart"),
            ("t 1767240000000000", "t 1767326400000000", "NextElapse"),
            ("t 1767240000000000", "t 18446744073709551615", "NextElapse"),
            ("04:00:00 UTC", "04:00:01 UTC", "TimersCalendar"),
            ("s \"active\"", "unreadable", "ActiveState"),
        ] {
            let text = said(&[AT]).replace(from, to);
            let why = end(&text).expect_err(to);
            assert!(why.contains(says), "{from} is {to}: {why}");
        }
    }

    #[test]
    fn a_missing_a_second_and_a_cut_answer_are_none() {
        assert!(end(&said(&[])).expect_err("none").contains("no timer"));
        let two = said(&[AT, AT + 3600]);
        assert!(end(&two).expect_err("two").contains("2 timers"));
        let look = Look::read(&two).expect("read");
        assert!(look.is_halfway());
        assert_eq!(look.first(), Some(AT));
        // Of a broken and a whole one, the whole one holds.
        let broken = two.replacen("s \"active\"", "s \"inactive\"", 1);
        assert_eq!(Look::read(&broken).expect("read").first(), Some(AT + 3600));
        let whole = said(&[AT]);
        for (at, _) in whole.char_indices().filter(|(_, c)| *c == '\n') {
            if at + 1 < whole.len() {
                assert_eq!(Look::read(&whole[..at]), None, "cut at {at}");
            }
        }
        assert_eq!(Look::read(&format!("{whole}more\n")), None);
        assert_eq!(Look::read(""), None);
    }

    #[test]
    fn a_clock_that_is_off_is_none() {
        for clock in ["1767225539", "1767225661", "1767312000"] {
            let text = said(&[AT]).replace("1767225600", clock);
            assert!(end(&text).expect_err(clock).contains("its clock says"));
        }
        for clock in ["1767225541", "1767225659"] {
            assert_eq!(end(&said(&[AT]).replace("1767225600", clock)), Ok(AT));
        }
    }
}
