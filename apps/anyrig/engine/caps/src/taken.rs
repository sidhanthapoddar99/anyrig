//! How much of each cap is taken, and whether something more fits under all of them.

use anyrig_config::Config;
use anyrig_types::{
    cause::{Cause, Refusal},
    money::Usd,
    record::Record,
    words::count,
};
use jiff::{SignedDuration, Timestamp};

use crate::{Ahead, Book, Cost, doubt::Doubt, sum};

/// A day of a cap is the last 24 hours and no calendar day. With a new start at midnight, somebody could
/// spend two days' money within ten minutes.
pub(crate) const DAY: SignedDuration = SignedDuration::from_hours(24);

/// The person's own file, as every refusal calls it.
const CONFIG: &str = "config.toml";

/// The time a cap counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Span {
    /// The last 24 hours, so not since midnight.
    Day,
    /// Since the first of this month.
    Month,
}

/// How much of one cap is taken.
#[derive(Clone, Debug)]
pub struct Taken {
    /// The account's name in the config, or nothing for all accounts together.
    pub account: Option<String>,
    /// The project whose own file sets this cap. It counts the project's servers in all accounts.
    pub project: Option<String>,
    pub span: Span,
    /// Nothing when none is set.
    pub cap: Option<Usd>,
    /// What the servers cost. A spot server that is gone counts with its price on demand, because its own price
    /// may have risen while it ran.
    pub used: Usd,
    /// Set aside for the open servers and not spent yet. It counts whole, also the part that falls after
    /// the month, because a start has to find room for all of it.
    pub reserved: Usd,
    /// The part of `reserved` for what is kept without a server. It counts a day ahead in a cap of a day, and
    /// until the month's end in the other, because it bills on and nothing ends it by itself.
    pub kept: Usd,
    /// Why more may be taken than the two sums say.
    pub doubt: Option<Doubt>,
}

/// What is left of one cap that covers a server, once the server's money is set aside.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Room {
    /// The account's name in the config, or nothing for all accounts together.
    pub account: Option<String>,
    /// The project whose own file sets this cap.
    pub project: Option<String>,
    pub span: Span,
    pub cap: Usd,
    pub left: Usd,
}

impl Taken {
    /// What may still be set aside under it. Nothing without a cap, and nothing when it cannot be told.
    pub fn left(&self) -> Option<Usd> {
        self.cap
            .filter(|_| self.doubt.is_none())
            .map(|cap| cap.less(self.used).less(self.reserved))
    }

    /// Such as "the cap of $40.00 for the last 24 hours, over all accounts together".
    fn named(&self, cap: Usd) -> String {
        let span = match self.span {
            Span::Day => "the last 24 hours",
            Span::Month => "this month",
        };
        let whose = match (&self.project, &self.account) {
            (Some(name), _) => format!("for project {name}"),
            (None, Some(name)) => format!("on account {name}"),
            (None, None) => "over all accounts together".to_owned(),
        };
        format!("the cap of {cap} for {span}, {whose}")
    }

    /// Its name in the file that sets it.
    fn key(&self) -> String {
        let word = match self.span {
            Span::Day => "day",
            Span::Month => "month",
        };
        self.account.as_ref().map_or_else(
            || format!("caps.{word}"),
            |name| format!("accounts.{name}.{word}"),
        )
    }
}

impl Taken {
    /// Refuses when nobody can tell what is left of this cap.
    pub(crate) fn sure(&self, cap: Usd) -> Result<(), Refusal> {
        let Some(Doubt { cause, why, fix }) = &self.doubt else {
            return Ok(());
        };
        let message = format!("Nobody can tell what is left of {}: {why}", self.named(cap));
        Err(Refusal::new(*cause, message, fix))
    }

    /// The refusal for something that costs more than is left.
    fn passed(&self, file: &str, (cap, left): (Usd, Usd), adds: Usd, is_for_kept: bool) -> Refusal {
        let (named, key) = (self.named(cap), self.key());
        let (used, reserved) = (self.used, self.reserved);
        let others = match self.kept {
            Usd::ZERO => "for other servers".to_owned(),
            kept => format!("already, {kept} of it for what is kept"),
        };
        let less = if is_for_kept {
            "Name an earlier date or a smaller size"
        } else {
            "Ask for a shorter time or a cheaper type"
        };
        let end = match self.kept {
            Usd::ZERO => "end a server",
            _ => "end a server or delete a kept thing",
        };
        Refusal::new(
            Cause::CapReached,
            format!(
                "It could cost {adds}, and {left} is left of {named}: {used} is spent and {reserved} is set \
                 aside {others}"
            ),
            format!("{less}, {end} you no longer need, or raise {key} in {file}"),
        )
    }
}

/// Whose servers a cap counts.
#[derive(Clone, Copy)]
enum Whose<'a> {
    /// Those of this account, or of all of them.
    Account(Option<&'a str>),
    Project(&'a str),
    /// Those whose request key begins so, such as the servers of one fleet.
    Keys(&'a str),
}

impl Whose<'_> {
    fn has(self, account: Option<&str>, record: &Record) -> bool {
        match self {
            Self::Account(None) => true,
            Self::Account(its) => account == its,
            Self::Project(name) => record.project.as_deref() == Some(name),
            Self::Keys(keys) => has_keys(record, keys),
        }
    }
}

/// Whether this is a server whose request key begins so.
pub(crate) fn has_keys(record: &Record, keys: &str) -> bool {
    let request = record.server().and_then(|server| server.request.as_ref());
    request.is_some_and(|its| its.key.starts_with(keys))
}

/// What is taken of a limit since one moment. Every limit is added up by this one sum.
pub(crate) struct Tally {
    pub(crate) used: Usd,
    pub(crate) reserved: Usd,
    pub(crate) kept: Usd,
    pub(crate) doubt: Option<Doubt>,
}

impl Book<'_> {
    /// Two rows for all accounts together, then two for each account, also where no cap is set. Last comes the
    /// one of the project file in force, when it sets a cap.
    pub fn taken(&self) -> Result<Vec<Taken>, Refusal> {
        let caps = &self.config.caps;
        let accounts = self.config.accounts.iter();
        let accounts = accounts.map(|(name, its)| (Some(name.as_str()), its.day, its.month));
        let mut out = Vec::new();
        for (account, day, month) in std::iter::once((None, caps.day, caps.month)).chain(accounts) {
            let whose = Whose::Account(account);
            out.push(self.taken_of(whose, Span::Day, day)?);
            out.push(self.taken_of(whose, Span::Month, month)?);
        }
        if let Some(project) = &self.config.project
            && project.day.is_some()
        {
            let whose = Whose::Project(&project.name);
            out.push(self.taken_of(whose, Span::Day, project.day)?);
        }
        Ok(out)
    }

    fn taken_of(&self, whose: Whose<'_>, span: Span, cap: Option<Usd>) -> Result<Taken, Refusal> {
        let from = match span {
            Span::Day => self.now - DAY,
            Span::Month => self.month,
        };
        let (account, project) = match whose {
            Whose::Account(account) => (account, None),
            Whose::Project(name) => (None, Some(name)),
            Whose::Keys(_) => (None, None),
        };
        let Tally {
            used,
            reserved,
            kept,
            doubt,
        } = self.tally(whose, (from, from), span)?;
        Ok(Taken {
            account: account.map(ToOwned::to_owned),
            project: project.map(ToOwned::to_owned),
            span,
            cap,
            used,
            reserved,
            kept,
            doubt,
        })
    }

    /// The same for the servers with these keys. What a person said of a server that nobody can read counts here too,
    /// because it may have been one of them.
    ///
    /// A limit with a beginning of its own counts all that they ever cost. The first of them may have started in that
    /// very moment by the clock of its provider, and a part of its first hour would be left out.
    pub(crate) fn tally_of(&self, keys: &str, since: Option<Timestamp>) -> Result<Tally, Refusal> {
        let from = since.unwrap_or(self.now - DAY);
        let its = since.map_or(from, |_| Timestamp::MIN);
        self.tally(Whose::Keys(keys), (from, its), Span::Day)
    }

    /// `its` is the moment from which the servers themselves count.
    fn tally(
        &self,
        whose: Whose<'_>,
        (from, its_from): (Timestamp, Timestamp),
        span: Span,
    ) -> Result<Tally, Refusal> {
        let its = || {
            let all = self.servers.iter();
            all.filter(|one| whose.has(one.account, one.record))
        };
        let mut open = self
            .damaged
            .iter()
            .filter(|one| one.open && (one.may_be_a_server() || one.is_kept()));
        let mut hidden = self.hidden.iter().filter(|one| one.may_count(from));
        let said = self.stated().filter(|one| match whose {
            Whose::Account(Some(account)) => one.account.is_none_or(|its| its == account),
            _ => true,
        });
        let said = said.map(|one| one.cost);
        let kept = || {
            let all = self.kept.iter();
            all.filter(|one| whose.has(one.account, one.record))
        };
        let kept_cost = kept().map(|one| one.since(from));
        let kept_cost = kept_cost.collect::<Result<Vec<_>, _>>()?;
        let ahead = sum(kept().map(|one| one.ahead().under(span)))?;
        // A month begins at a moment of its own, and the last 24 hours go on with the clock.
        let since = |cost: Cost, from| match span {
            Span::Day => cost.after(from),
            Span::Month => cost.since(from),
        };
        Ok(Tally {
            used: sum(its()
                .filter_map(|one| one.counted)
                .map(|cost| since(cost, its_from))
                .chain(said.map(|cost| since(cost, from)))
                .chain(kept_cost))?,
            reserved: sum(its().filter_map(|one| one.still_reserved).chain([ahead]))?,
            kept: ahead,
            doubt: open
                .next()
                .map(Doubt::by_open)
                .or_else(|| hidden.next().map(Doubt::by_hidden))
                .or_else(|| self.lost.first().map(Doubt::by_proof))
                .or_else(|| self.lost_kept.first().map(Doubt::by_kept_proof))
                .or_else(|| its().find_map(|one| Doubt::by_server(one, from))),
        })
    }

    /// Refuses an end that is later than a server may have. A server that needs longer is extended while it
    /// runs, so that somebody asks for it again and again. The lower of the person's and the project's hours
    /// holds.
    pub fn check_end(&self, record: &Record, end: Timestamp) -> Result<(), Refusal> {
        self.check_end_in(record.project.as_deref(), end)
    }

    /// The same for a server of this project that no record stands for yet.
    pub fn check_end_in(&self, project: Option<&str>, end: Timestamp) -> Result<(), Refusal> {
        let project = self.config.project_of(project);
        let lower = project.and_then(|its| Some((its.hours?, its.file.as_str())));
        let (most, file) = lower
            .filter(|(hours, _)| *hours < self.config.caps.hours)
            .unwrap_or((self.config.caps.hours, CONFIG));
        let time = end.duration_since(self.now);
        if time <= SignedDuration::from_hours(most.into()) {
            return Ok(());
        }
        // In hours as the most is, and up to the next minute, or one second too many would read as no more.
        let minutes = (time.as_secs() + 59) / 60;
        Err(Refusal::new(
            Cause::CapReached,
            format!(
                "It would end in {}h {:02}m, and caps.hours in {file} allows at most {} from now",
                minutes / 60,
                minutes % 60,
                count(most as usize, "hour")
            ),
            format!(
                "Ask for less time, and extend the server while it runs, or raise caps.hours in {file}"
            ),
        ))
    }

    /// What is left of each cap that covers this server once `adds` more is set aside. Refuses when one of
    /// them could be passed, or when nobody can tell. What it finds is true only inside the change that then
    /// sets the money aside.
    pub fn check(&self, record: &Record, adds: Usd) -> Result<Vec<Room>, Refusal> {
        self.check_each(record, |_| adds)
    }

    /// The same for something that is kept. A cap of a day has to hold what it costs in a day, and one of a month
    /// what it costs until the month ends.
    pub fn check_kept(&self, record: &Record, adds: Ahead) -> Result<Vec<Room>, Refusal> {
        self.check_each(record, |span| adds.under(span))
    }

    fn check_each(
        &self,
        record: &Record,
        adds: impl Fn(Span) -> Usd,
    ) -> Result<Vec<Room>, Refusal> {
        let (provider, profile) = (&record.account.provider, &record.account.profile);
        let (name, _) = self
            .config
            .account_of(provider, profile)
            .ok_or_else(|| no_account(provider, profile))?;
        let rows = self.taken()?;
        let caps: Vec<_> = Self::covering(&rows, name, record.project.as_deref())
            .filter_map(|row| Some((row, row.cap?)))
            .collect();
        // The one of a project does not count here, because somebody else may have written its file.
        if caps.iter().all(|(row, _)| row.project.is_some()) {
            return Err(no_cap(name));
        }
        for (row, cap) in &caps {
            row.sure(*cap)?;
        }
        let rooms: Vec<_> = caps
            .iter()
            .filter_map(|(row, cap)| Some((*row, *cap, row.left()?)))
            .collect();
        let passed = rooms.iter().filter(|(row, _, left)| adds(row.span) > *left);
        if let Some((row, cap, left)) = passed.min_by_key(|(_, _, left)| *left) {
            let file = match (&row.project, &self.config.project) {
                (Some(_), Some(project)) => project.file.as_str(),
                _ => CONFIG,
            };
            return Err(row.passed(file, (*cap, *left), adds(row.span), record.kept().is_some()));
        }
        // Nothing that is kept is paid in units.
        if record.kept().is_none() {
            self.check_units(name, record)?;
        }
        let room = |(row, cap, left): (&Taken, Usd, Usd)| Room {
            account: row.account.clone(),
            project: row.project.clone(),
            span: row.span,
            cap,
            left: left.less(adds(row.span)),
        };
        Ok(rooms.into_iter().map(room).collect())
    }
}

fn no_account(provider: &str, profile: &str) -> Refusal {
    Refusal::new(
        Cause::Usage,
        format!("No account in config.toml uses the profile {profile} at {provider}"),
        format!(
            "Add a table [accounts.<a name>] with provider = \"{provider}\" and profile = \"{profile}\", or \
             name another account"
        ),
    )
}

/// Why nothing may start on this account, when no cap that the person has set covers it.
pub fn covered(config: &Config, name: &str) -> Result<(), Refusal> {
    let its = config.accounts.get(name);
    let its = its.is_some_and(|its| its.day.is_some() || its.month.is_some());
    if its || config.caps.day.is_some() || config.caps.month.is_some() {
        Ok(())
    } else {
        Err(no_cap(name))
    }
}

fn no_cap(name: &str) -> Refusal {
    Refusal::new(
        Cause::NoCap,
        format!("No cap covers account {name}, so nothing would stop its cost"),
        format!(
            "Set the most you want to spend first, such as caps.day or accounts.{name}.month in config.toml"
        ),
    )
}
