//! What a provider lets one account have at once and start in a time. It is counted here before anything is asked for,
//! because a provider may close an account that keeps asking for more.
//!
//! Only what this anyrig's records show is counted. What was started elsewhere counts at the provider too, and
//! then the provider itself refuses.

use anyrig_store::Records;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    record::Record,
    server::{Account, Capacity},
    words::{count, span},
};
use jiff::{SignedDuration, Timestamp};

use crate::Lifecycle;

const HOUR: SignedDuration = SignedDuration::from_hours(1);
const DAY: SignedDuration = SignedDuration::from_hours(24);

impl Lifecycle<'_> {
    /// Refuses a start while a sign stands that the provider may have blocked the account. The provider would refuse it
    /// too. Here it is said before anybody agrees to a price, and before a record counts as one more start.
    pub(crate) async fn check_block(&self, profile: &str) -> Result<(), Refusal> {
        let Some(sign) = self.provider.blocked().await? else {
            return Ok(());
        };
        let name = self.provider.name();
        let account = self.config.account_of(name, profile);
        let account = account.map_or(name, |(account, _)| account);
        Err(sign.refusal(name, account).into())
    }

    /// Refuses a Spot server that nothing would end after its provider took it back, before anybody agrees to it. It is
    /// public, because a choice leaves such a one out for the same reason.
    pub fn is_watched_enough(&self, capacity: Capacity) -> Result<(), Refusal> {
        let needs_it = capacity == Capacity::Spot && self.provider.stands_still_when_taken();
        if !needs_it || self.home.service_runs() {
            return Ok(());
        }
        Err(Refusal::new(
            Cause::Unsupported,
            format!(
                "{} only pauses a spot server when it takes it back: its disk bills on, and its own end never comes. \
                 So one starts only while anyrig's background service runs, which ends it then. It does not run now",
                self.provider.name()
            ),
            "Start it with anyrig service start, and keep this computer on. Or ask for one on demand",
        ))
    }

    /// Refuses what every start with this login would be refused for, whatever type it asks for: a sign of a block, too
    /// many servers or starts, or a time that the provider cannot hold. It lets a choice between accounts leave this
    /// one out, and the start looks again.
    pub async fn takes_a_start(
        &self,
        profile: &str,
        servers: u32,
        time: SignedDuration,
    ) -> Result<(), Refusal> {
        self.check_block(profile).await?;
        self.has_room_for(servers)?;
        self.first_end(self.clock.now(), time)?;
        let account = Account {
            provider: self.provider.name().to_owned(),
            profile: profile.to_owned(),
            // Only a start asks which account the login opens.
            account_id: String::new(),
        };
        self.check_limits(&self.store.list(false)?, &account, None)
    }

    /// Refuses a server that would run longer than the provider lets one run.
    pub(crate) fn check_longest(&self, from: Timestamp, end: Timestamp) -> Result<(), Refusal> {
        let Some(longest) = self.provider.limits().longest else {
            return Ok(());
        };
        let time = end.duration_since(from);
        if time <= longest {
            return Ok(());
        }
        Err(Refusal::new(
            Cause::Unsupported,
            format!(
                "{} lets a server run for {} at most, and this would be {}",
                self.provider.name(),
                span(longest),
                span(time)
            ),
            format!(
                "Ask for {} at most, and start another server for the rest of the work",
                span(longest)
            ),
        ))
    }

    /// Refuses more servers at a time than the provider lets one account have, whatever runs already. It comes before a
    /// person agrees to anything, and a group is not made smaller, because nobody asked for one server.
    pub(crate) fn has_room_for(&self, servers: u32) -> Result<(), Refusal> {
        match self.provider.limits().at_once {
            Some(most) if servers > most => Err(self.full(
                &format!(
                    "{} at once, and this asks for {servers}",
                    count(whole(most), "server")
                ),
                &format!("Ask for {most} at most. One server can take many commands: anyrig exec"),
            )),
            _ => Ok(()),
        }
    }

    /// Refuses a start that the provider's limits have no room for. It runs in the change of the database that sets
    /// the money aside, so two starts at once never both take the last place.
    pub(crate) fn check_limits(
        &self,
        records: &Records,
        account: &Account,
        wanted: Option<&RecordId>,
    ) -> Result<(), Refusal> {
        let limits = self.provider.limits();
        let now = self.clock.now();
        let its = || {
            let is_its = |one: &&Record| {
                one.server().is_some() && is_same(&one.account, account) && Some(&one.id) != wanted
            };
            records.sound.iter().filter(is_its)
        };
        // One that nobody can read may be a server that runs, so it takes a place.
        let hidden = || {
            let damaged = records.damaged.iter();
            damaged.filter(|one| is_same(&one.account, account))
        };
        let open =
            its().filter(|one| one.is_open()).count() + hidden().filter(|one| one.open).count();
        if let Some(most) = limits.at_once.filter(|most| is_full(open, *most)) {
            return Err(self.full(
                &format!(
                    "{} at once, and {open} run or may run",
                    count(whole(most), "server")
                ),
                "End one that you no longer need: anyrig ps",
            ));
        }
        // A start that the provider refused was asked for too, so it counts.
        for (most, time, name) in [
            (limits.starts_an_hour, HOUR, "an hour"),
            (limits.starts_a_day, DAY, "in 24 hours"),
        ] {
            let Some(most) = most else { continue };
            let mut starts: Vec<_> = its().map(|one| one.created_at).collect();
            starts.extend(hidden().map(|one| one.changed_at));
            starts.retain(|at| now.duration_since(*at) < time);
            starts.sort_unstable();
            if !is_full(starts.len(), most) {
                continue;
            }
            // Once this one is too old to count, there is one place again.
            let last = starts.len() - whole(most).min(starts.len());
            let wait = starts
                .get(last)
                .map_or(time, |at| time - now.duration_since(*at));
            return Err(self.full(
                &format!(
                    "{} {name}, and there were {}",
                    count(whole(most), "start"),
                    starts.len()
                ),
                &format!(
                    "Wait {}, or use a server that runs already: anyrig ps",
                    span(wait)
                ),
            ));
        }
        Ok(())
    }

    fn full(&self, what: &str, fix: &str) -> Refusal {
        let name = self.provider.name();
        let message = format!("{name} allows {what}. Nothing was started");
        Refusal::new(Cause::QuotaFull, message, fix)
    }
}

/// The limits hold for an account and not for a login, and two logins can open the same one.
fn is_same(one: &Account, other: &Account) -> bool {
    one.provider == other.provider
        && (one.account_id == other.account_id || one.profile == other.profile)
}

fn whole(number: u32) -> usize {
    usize::try_from(number).unwrap_or(usize::MAX)
}

fn is_full(taken: usize, most: u32) -> bool {
    taken >= whole(most)
}
