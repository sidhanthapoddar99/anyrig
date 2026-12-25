//! Looking first: before anything changes, the records are compared with what the providers say, and what a
//! stopped program left halfway is cleaned up.
//!
//! An end never waits for this. Where the provider gives no answer, ending goes on by itself, and nothing that
//! costs money begins.

use std::collections::{BTreeMap, BTreeSet};

use anyrig_base::{
    home::Home,
    lock::Lock,
    pace::Pace,
    proof::{Found, Proof},
    together::together,
};
use anyrig_lifecycle::{AtWork, Look, Outcome, Recovered};
use anyrig_provider_contract::{Provider, names::without_names};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    server::{Server, ServerState},
};
use jiff::Timestamp;
use schemars::JsonSchema;
use serde::Serialize;
use tokio::time::timeout;

use crate::Engine;

/// A server or a kept thing that did not stand as its record said, and what was done about it before anything else.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Settled {
    pub id: String,
    /// What it is, when it is no server: a bucket, a snapshot, an image, or something kept that nobody can read.
    pub kept: Option<&'static str>,
    pub outcome: Settling,
    /// Why it could not be settled, or why it never became something that can be used.
    pub problem: Option<Refusal>,
}

impl Settled {
    /// The same as it may be written down: what a provider refused can name an account, a person or a bucket.
    #[must_use]
    pub fn to_keep(&self) -> Self {
        Self {
            problem: self.problem.as_ref().map(without_names),
            ..self.clone()
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Settling {
    /// Its start or its end had stopped halfway, or its own end did not come. It was ended and is gone. The same of
    /// something kept, also when somebody had deleted it elsewhere.
    Ended,
    /// It had ended by itself, and its record is closed now.
    HadEnded,
    /// It was gone before its planned end, and nobody here had ended it. Its record is closed now.
    WentEarly,
    /// Its provider had taken it back, and its record is closed now.
    TakenBack,
    /// Its provider does not show that it runs, so its own end would not come, and its disk may bill on. It is
    /// left alone until that end, because files lie on it.
    NotRunning,
    /// The date of something that is kept had passed, and it is deleted.
    PastItsDate,
    /// It may still cost money. The background service and the next start try again.
    Unsettled,
    /// It stands as its record says, and there is something about it that a person has to know.
    Noted,
    /// Its provider said nothing about it, so its record stays as it is.
    NoAnswer,
    /// It is gone and costs nothing. Its key could not be deleted here, and that is tried again.
    KeyLeft,
}

/// Something that the background service watches.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Open {
    pub id: String,
    /// When it ends by itself, once that is proved.
    pub end: Option<Timestamp>,
    /// The latest end that money is set aside for. Nothing when nobody can read it.
    pub until: Option<Timestamp>,
    /// A start or an end stopped halfway, unless a program is at work on it right now. After an extension that
    /// stopped halfway the server still has a proved end, so that is no hurry.
    pub is_halfway: bool,
    /// The job that ends it once its work is done.
    pub job: Option<RecordId>,
}

impl Open {
    fn of(id: &str, server: &Server) -> Self {
        Self {
            id: id.to_owned(),
            end: server.proved_end,
            until: Some(server.reserved_end),
            is_halfway: server.state != ServerState::Proved,
            job: server.job.clone(),
        }
    }

    const fn unknown(id: String) -> Self {
        Self {
            id,
            end: None,
            until: None,
            is_halfway: false,
            job: None,
        }
    }

    /// Whether nobody goes on with what was begun: a start or an end that stopped halfway, or a job whose program
    /// died. That is asked anew each time, because a program that dies writes nothing down.
    pub fn is_left(&self, home: &Home) -> bool {
        let is_begun = self.is_halfway || self.has_lost_its_job(home);
        is_begun && Lock::is_held(&home.lock(&self.id)).is_ok_and(|is_held| !is_held)
    }

    fn has_lost_its_job(&self, home: &Home) -> bool {
        let is_left = |job| AtWork::is_left(home, job).unwrap_or(false);
        self.job.as_ref().is_some_and(is_left)
    }
}

/// The servers of one login at one provider.
#[derive(Clone, Copy, Debug)]
pub struct Login<'a> {
    pub provider: &'a str,
    pub profile: &'a str,
}

impl Engine {
    /// The login that pays for what this account of the config starts.
    pub fn login(&self, account: &str) -> Login<'_> {
        let its = &self.config.accounts[account];
        Login {
            provider: &its.provider,
            profile: &its.profile,
        }
    }

    /// Compares the records with what the providers say, before money is spent at this login. It refuses when
    /// that provider does not say how a server there stands, because then nobody knows what still costs money.
    /// Another provider without an answer is only named: what its servers may cost stays set aside.
    pub async fn look_first(&self, pays: Login<'_>) -> Result<Vec<Settled>, Refusal> {
        // Before the first record, so that somebody cleans up when this program is killed.
        (self.providers.wake)(&self.home);
        let mut settled = Vec::new();
        for ((provider, profile), its) in self.settle_each(&[], false).await? {
            let is_here = provider == pays.provider && profile == pays.profile;
            // What is kept there and gave no answer is only named: the caps go on counting all that it can cost.
            let mut silent = its.iter().filter(|one| one.outcome == Settling::NoAnswer);
            if let Some(why) = silent.next().and_then(|one| one.problem.as_ref())
                && is_here
            {
                let title = (self.providers.title)(&provider);
                return Err(Refusal::new(
                    why.cause,
                    format!(
                        "{title} does not say how your servers there stand, so nothing was changed. {}",
                        why.message
                    ),
                    &why.fix,
                ));
            }
            settled.extend(its);
        }
        Ok(once(settled))
    }

    /// The same for all of them, without a refusal, and not for the servers that somebody is ending. Where the
    /// provider has just asked to slow down it only finishes what has to end, so that a look never takes a call
    /// that an end needs.
    pub async fn settle(&self, without: &[RecordId]) -> Result<Vec<Settled>, Refusal> {
        let all = self.settle_each(without, true).await?;
        Ok(once(all.into_iter().flat_map(|(_, its)| its).collect()))
    }

    /// Wakes the background service when something is open. For the end of a piece of work.
    pub fn watch(&self) {
        if self.still_open().is_ok_and(|open| !open.is_empty()) {
            (self.providers.wake)(&self.home);
        }
    }

    /// Everything of this computer that may still cost money or that is not cleaned up. It asks no provider.
    pub fn still_open(&self) -> Result<Vec<Open>, Refusal> {
        let records = self.store.list(true)?;
        let mut open: Vec<_> = records
            .sound
            .iter()
            .filter(|record| record.owner == self.node)
            .filter_map(|record| Some(Open::of(record.id.as_str(), record.server()?)))
            .collect();
        let unreadable = records.damaged.into_iter();
        let unreadable = unreadable.filter(|one| one.open && one.may_be_a_server());
        open.extend(unreadable.map(|one| Open::unknown(one.id)));
        for id in self.home.proofs()? {
            if !open.iter().any(|one| one.id == id.as_str()) {
                open.push(Open {
                    // Its server is gone, and the key was not deleted yet.
                    is_halfway: self.store.get(&id)?.is_some(),
                    ..Open::unknown(id.to_string())
                });
            }
        }
        Ok(open)
    }

    /// The same refusal, and when a cap is the reason, the servers that were left halfway beside it. Money is still set
    /// aside for those, so without a word about them nobody would know where it went.
    pub fn with_leftovers(&self, why: Refusal) -> Refusal {
        if why.cause != Cause::CapReached {
            return why;
        }
        let open = self.still_open().unwrap_or_default();
        let left = open.iter().filter(|one| one.is_left(&self.home));
        let left: Vec<_> = left.map(|one| one.id.as_str()).collect();
        if left.is_empty() {
            return why;
        }
        Refusal {
            fix: format!(
                "Money is still set aside for what was left halfway, so end that first: anyrig down {}. {}",
                left.join(" "),
                why.fix
            ),
            ..why
        }
    }

    /// What came of each login, all of them at once. What has to end is settled at every login first. Only then is
    /// anything looked at, so an end that is due never stands behind the look at another login.
    async fn settle_each(
        &self,
        without: &[RecordId],
        gives_way: bool,
    ) -> Result<Vec<((String, String), Vec<Settled>)>, Refusal> {
        let look = Look {
            answer: self.providers.answer,
            without,
        };
        let logins = self.logins()?.into_iter().map(|(login, ids)| {
            let provider = self.provider(&login.0, &login.1);
            (login, ids, provider)
        });
        let logins: Vec<_> = logins.collect();
        let ends = logins.iter().map(|(_, ids, provider)| async move {
            match provider {
                Ok(provider) => {
                    let (ended, rest) = self.life(&**provider).recover_ends(look).await?;
                    Ok((ended, Some(rest)))
                }
                Err(why) => Ok((ids.iter().map(|id| no_answer(id, why)).collect(), None)),
            }
        });
        let ends: Vec<_> = together(ends.collect()).await;
        let ends: Vec<(Vec<_>, _)> = ends.into_iter().collect::<Result<_, Refusal>>()?;
        let all = logins.iter().zip(ends);
        let all = all.map(
            |((login, ids, provider), (mut recovered, rest))| async move {
                let mut kept = Vec::new();
                if let (Ok(provider), Some(rest)) = (provider, rest) {
                    let too_many = self.too_many(login).filter(|_| gives_way);
                    let is_calm = too_many.is_none();
                    recovered.extend(match too_many {
                        Some(why) => {
                            let is_open = |id: &&String| {
                                recovered.iter().all(|one| one.id != **id)
                                    && without.iter().all(|one| one.as_str() != id.as_str())
                            };
                            let left = ids.iter().filter(is_open);
                            left.map(|id| no_answer(id, &why)).collect()
                        }
                        None => self.life(&**provider).recover_rest(rest, look).await?,
                    });
                    if is_calm {
                        kept = self.settle_kept_at(&**provider, gives_way).await?;
                    }
                }
                let settled = recovered.into_iter().filter_map(told);
                Ok((login.clone(), settled.chain(kept).collect()))
            },
        );
        let all = together(all.collect()).await;
        all.into_iter().collect()
    }

    /// The same for what is kept without a server. With `only_due` nothing is asked about one that is well by its
    /// record. It has a time limit too: what is not done by then stays open in its record, goes on counting, and the
    /// next look goes on from there.
    async fn settle_kept_at(
        &self,
        provider: &dyn Provider,
        only_due: bool,
    ) -> Result<Vec<Settled>, Refusal> {
        let keeping = self.keeping(provider);
        let Ok(kept) = timeout(self.providers.answer, keeping.recover(only_due)).await else {
            return Ok(Vec::new());
        };
        Ok(kept?.into_iter().filter_map(crate::kept::settled).collect())
    }

    /// Why nobody looks around at this login right now.
    fn too_many(&self, login: &(String, String)) -> Option<Refusal> {
        let rest = Pace::of(&self.home, &login.0, &login.1).rest();
        (!rest.is_zero()).then(|| {
            let title = (self.providers.title)(&login.0);
            Refusal::new(
                Cause::RateLimited,
                format!("{title} asked anyrig to slow down"),
                "Nothing needs to be done. It is looked at again soon",
            )
        })
    }

    /// Every login that an open server or something kept was made with, and those servers. A provider that this
    /// version can use and that has none still gets one login, for what nobody can read.
    fn logins(&self) -> Result<BTreeMap<(String, String), BTreeSet<String>>, Refusal> {
        let is_built = |name: &str| (self.providers.is_built)(name);
        let mut logins: BTreeMap<_, BTreeSet<_>> = BTreeMap::new();
        let mut add = |provider: String, profile: String, id: &RecordId| {
            if is_built(&provider) {
                let ids = logins.entry((provider, profile)).or_default();
                ids.insert(id.to_string());
            }
        };
        for record in self.store.list(true)?.sound {
            if record.server().is_some() {
                add(record.account.provider, record.account.profile, &record.id);
            }
        }
        for id in self.home.proofs()? {
            if let Found::Whole(proof) = Proof::read(&self.home, &id)? {
                add(proof.provider, proof.profile, &id);
            }
        }
        for (provider, profile) in crate::kept::dates::logins(self)? {
            if is_built(&provider) {
                logins.entry((provider, profile)).or_default();
            }
        }
        for name in self.providers.names.iter().filter(|name| is_built(name)) {
            if !logins.keys().any(|(provider, _)| provider == name) {
                logins.insert(((*name).to_owned(), String::new()), BTreeSet::new());
            }
        }
        Ok(logins)
    }
}

fn no_answer(id: &str, why: &Refusal) -> Recovered {
    Recovered {
        id: id.to_owned(),
        outcome: Outcome::NoAnswer(why.clone()),
    }
}

/// Every login names what nobody can read, and once is enough.
fn once(mut settled: Vec<Settled>) -> Vec<Settled> {
    let mut seen = BTreeSet::new();
    settled.retain(|one| seen.insert(one.id.clone()));
    settled
}

/// What a person should know of.
fn told(one: Recovered) -> Option<Settled> {
    let (outcome, problem) = match one.outcome {
        Outcome::Fine | Outcome::Busy => return None,
        Outcome::Ended => (Settling::Ended, None),
        Outcome::HadEnded => (Settling::HadEnded, None),
        Outcome::WentEarly => (Settling::WentEarly, None),
        Outcome::TakenBack => (Settling::TakenBack, None),
        Outcome::NotRunning(why) => (Settling::NotRunning, Some(why)),
        Outcome::Unsettled(why) => (Settling::Unsettled, Some(why)),
        Outcome::NoAnswer(why) => (Settling::NoAnswer, Some(why)),
        Outcome::KeyLeft(why) => (Settling::KeyLeft, Some(why)),
    };
    Some(Settled {
        id: one.id,
        kept: None,
        outcome,
        problem,
    })
}

impl Settled {
    /// One line for a person.
    pub fn text(&self) -> String {
        let id = &self.id;
        let word = self.kept.unwrap_or("server");
        let because = |why: &Refusal| {
            let message = why.message.trim_end_matches('.');
            format!("{message}. To fix it: {}", why.fix)
        };
        match (&self.problem, self.outcome) {
            (Some(why), Settling::KeyLeft | Settling::Ended) => {
                format!("{}. {}", why.message.trim_end_matches('.'), why.fix)
            }
            // It says itself what it is about.
            (Some(why), Settling::NotRunning | Settling::Noted) => because(why),
            (Some(why), Settling::NoAnswer) => format!(
                "nobody could say how server {id} stands, so its record stays as it is. {}",
                because(why)
            ),
            (Some(why), _) => format!(
                "{word} {id} was left halfway, and it may still cost money. {}",
                because(why)
            ),
            (None, Settling::PastItsDate) => {
                format!("{word} {id} was past its date, and is deleted now")
            }
            (None, _) if self.kept.is_some() => {
                format!("{word} {id} is gone, and costs nothing any more")
            }
            (None, Settling::HadEnded) => format!("server {id} had ended by itself"),
            (None, Settling::TakenBack) => format!(
                "server {id} was taken back by its provider, so what it was doing may not be finished"
            ),
            (None, Settling::WentEarly) => format!(
                "server {id} was gone before its planned end, and no anyrig here had ended it. What it was doing may \
                 not be finished"
            ),
            (None, _) => format!(
                "server {id} was left halfway, or its own end did not come, and it is ended now"
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The service writes what it settled into a file and shows it on a page.
    #[test]
    fn what_is_written_down_of_a_bucket_names_no_bucket_and_keeps_its_cause() {
        let settled = Settled {
            id: "rec_a".to_owned(),
            kept: Some("bucket"),
            outcome: Settling::NoAnswer,
            problem: Some(Refusal::new(
                Cause::InTheWay,
                "The bucket ada-films is not empty, so it stays",
                "Look at s3://ada-films/one",
            )),
        };
        let kept = settled.to_keep();
        assert!(settled.text().contains("ada-films"));
        assert!(!kept.text().contains("ada-films"), "{}", kept.text());
        let why = kept.problem.expect("still there");
        assert_eq!(why.cause, Cause::InTheWay);
        assert!(!why.fix.contains("ada-films"), "{}", why.fix);
    }
}
