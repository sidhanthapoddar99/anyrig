//! Making a bucket, a snapshot or an image.
//!
//! The order is that of a start: the record with its money, the proof, the provider, the ID into the proof, the ID
//! into the record. A program that dies between any two of them leaves a record that the next run settles.

mod plan;

use std::collections::BTreeMap;

use anyrig_base::{kept_proof::KeptProof, kept_proof::MadeKept, steps};
use anyrig_caps::{Ahead, Room, ahead_of, per_month};
use anyrig_provider_contract::Label;
use anyrig_types::{
    cause::{Cause, Refusal},
    kept::{Built, KeptState, UseFor, What},
    money::Usd,
    record::Record,
    server::{LATE, ServerState},
    words::clean,
};
use jiff::Timestamp;

use self::plan::made_up;
use crate::{Keeping, PAUSE, delete::Files, kept_of, not_kept, thing::Shown};

/// How often it is looked for after the answer was lost.
const SEARCHES: u32 = 6;

/// What a person or a program asks to keep.
#[derive(Clone, Debug)]
pub struct Ask<'a> {
    pub what: What,
    pub name: String,
    pub project: Option<String>,
    pub labels: BTreeMap<String, String>,
    pub profile: String,
    pub region: String,
    /// The server whose disk is kept. A bucket has none.
    pub server: Option<&'a Record>,
    pub use_for: Option<UseFor>,
    pub delete_on: Timestamp,
    /// What it counts as until its size is known.
    pub most_bytes: u64,
    pub arch: Option<String>,
    pub built: Option<Built>,
}

/// What a making would do, before anybody agrees to it.
#[derive(Clone, Debug)]
pub struct Quote {
    pub record: Record,
    /// What it costs in a month, at the most that it counts as.
    pub per_month: Usd,
    /// What would be set aside for it now.
    pub ahead: Ahead,
    /// What it costs until its date, at that size.
    pub until_its_date: Usd,
    pub rooms: Vec<Room>,
}

/// Refuses a server whose disk no provider can copy. The record alone says it, so nobody is asked for that.
pub fn can_keep_disk(server: &Record) -> Result<(), Refusal> {
    let refused = |why: &str| {
        Err(Refusal::new(
            Cause::Unsupported,
            format!("{} {why}", clean(&server.name)),
            "Copy the files that you want to keep: anyrig pull, or anyrig bucket copy",
        ))
    };
    if server.own_server().is_some() {
        return refused(
            "is your own server. No provider holds its disk, so anyrig makes no snapshot and no image of it",
        );
    }
    match server.server() {
        Some(its) if its.is_linked => refused(
            "is a session at Colab. Google keeps no snapshot and no image of one, and its disk goes with it",
        ),
        Some(_) => Ok(()),
        None => Err(not_kept(&server.id)),
    }
}

impl Keeping<'_> {
    /// Says what a making would do and refuses what it would refuse. It writes nothing.
    pub async fn quote(&self, ask: &Ask<'_>) -> Result<Quote, Refusal> {
        ask.server.map_or(Ok(()), can_keep_disk)?;
        let price = self.price(ask.what, &ask.region).await?;
        let record = self.plan(ask, String::new(), price)?;
        let records = self.store.list(false)?;
        self.is_new_name(&records, &record)?;
        let rooms = self.room(&records, &record)?;
        let kept = kept_of(&record)?;
        let now = self.clock.now();
        Ok(Quote {
            per_month: per_month(price, kept.most_bytes)?,
            ahead: ahead_of(kept, now, self.zone)?,
            until_its_date: anyrig_caps::cost_of_keeping(
                price,
                kept.most_bytes,
                kept.delete_on.duration_since(now),
            )?,
            rooms,
            record,
        })
    }

    /// Makes it. A bucket comes back only when nobody but this account can read it. A snapshot or an image may
    /// still be under way, because the provider can take hours, and its record says so.
    ///
    /// `most_per_month` is what the person agreed to, so a price that rose since then is refused.
    pub async fn make(
        &self,
        ask: &Ask<'_>,
        most_per_month: Option<Usd>,
    ) -> Result<Record, Refusal> {
        ask.server.map_or(Ok(()), can_keep_disk)?;
        let price = self.price(ask.what, &ask.region).await?;
        let account_id = self.provider.account_id().await?;
        let mut record = self.plan(ask, account_id, price)?;
        let costs = per_month(price, ask.most_bytes)?;
        if most_per_month.is_some_and(|most| costs > most) {
            return Err(Refusal::new(
                Cause::CapReached,
                format!("It costs {costs} a month now, which is more than you agreed to"),
                "Ask again to see the price of now",
            ));
        }
        let server = ask
            .server
            .map(|server| self.its_server(server))
            .transpose()?;
        let _lock = self.lock(&record.id)?;
        // Its end moves for a moment, so nobody may move or end the server meanwhile.
        let _server_lock = ask.server.map(|server| self.lock(&server.id)).transpose()?;
        self.store.write(|write| {
            let records = write.list(false)?;
            self.is_new_name(&records, &record)?;
            self.room(&records, &record)?;
            write.put(&record)
        })?;
        steps::reached("keep.recorded");
        let now = self.clock.now();
        let written = KeptProof::before(&record, now)
            .ok_or_else(|| not_kept(&record.id))
            .and_then(|proof| proof.write(self.home).map(|()| proof));
        let mut proof = match written {
            Ok(proof) => proof,
            Err(why) => {
                // The provider was not asked, so there is nothing.
                self.close(&mut record)?;
                return Err(why);
            }
        };
        steps::reached("keep.proof-written");
        let asks = self.ask(&record, &proof, server.as_deref());
        let asked = match ask.server {
            Some(host) => self.without_its_timer(host, asks).await?,
            None => asks.await?,
        };
        let shown = match asked {
            Ok(shown) => shown,
            Err(why) => {
                // Only now, when the timer of the server is back in its place. While the record is open, each run
                // looks after that timer.
                self.close(&mut record)?;
                return Err(why);
            }
        };
        self.claim(&mut record, &mut proof, &shown)?;
        self.settle_making(&mut record, Some(&shown)).await?;
        Ok(record)
    }

    /// The provider's ID of a server that this computer may take a copy of: one of its own that is in use.
    fn its_server(&self, record: &Record) -> Result<String, Refusal> {
        let server = record.server().ok_or_else(|| not_kept(&record.id))?;
        let id = server.provider_id.clone();
        id.filter(|_| server.state == ServerState::Proved && record.owner == *self.node)
            .filter(|_| self.home.proof(&record.id).exists())
            .ok_or_else(|| {
                Refusal::new(
                    Cause::NotHealthy,
                    format!(
                        "{} is not in use as a server of this computer, so nothing of it is kept",
                        record.name
                    ),
                    "Name a server that anyrig ps shows as running",
                )
            })
    }

    /// Asks the provider. When the answer is lost, it looks for the thing by its tag. The inner refusal is one after
    /// which there is certainly nothing.
    async fn ask(
        &self,
        record: &Record,
        proof: &KeptProof,
        server: Option<&str>,
    ) -> Result<Result<Shown, Refusal>, Refusal> {
        let kept = kept_of(record)?;
        let (what, region) = (kept.what, kept.region.clone());
        let label = Label {
            tag: record.id.clone(),
            name: made_up()?,
            project: record.project.clone(),
            until: Some(kept.delete_on),
        };
        let asked = self.ask_for(what, &region, server, &label).await;
        let failure = match asked {
            Ok(Ok(shown)) => return Ok(Ok(shown)),
            Ok(Err(failure)) if failure.may_have_happened() => failure,
            Ok(Err(failure)) => return Ok(Err(failure.into())),
            Err(why) => return Ok(Err(why)),
        };
        for _ in 0..SEARCHES {
            if let Ok(Some(shown)) = self.by_tag(proof).await {
                return Ok(Ok(shown));
            }
            self.clock.sleep(PAUSE).await;
        }
        Err(Refusal::new(
            Cause::CannotTell,
            format!(
                "The provider did not say whether it made {} {}: {failure}",
                what.word(),
                record.id
            ),
            "Its cost stays set aside. anyrig looks for it again on its next run",
        ))
    }

    /// The one thing that fits this proof. `None` when the provider shows none yet. More than one, or one of
    /// another time, means that somebody copied the tag, and then none of them is certain.
    pub(crate) async fn by_tag(&self, proof: &KeptProof) -> Result<Option<Shown>, Refusal> {
        let mut all = self.shown(proof.what, &proof.region).await?;
        all.retain(|one| one.tag.as_ref() == Some(&proof.kept));
        let fits = |one: &Shown| {
            let made = one.made_at;
            made.is_some_and(|at| at.duration_since(proof.asked_at).abs() <= LATE)
        };
        match all.as_slice() {
            [] => Ok(None),
            [one] if fits(one) => Ok(Some(one.clone())),
            _ => Err(not_certain(proof)),
        }
    }

    /// Writes down which thing it is: into the proof first, because that alone allows to delete it.
    pub(crate) fn claim(
        &self,
        record: &mut Record,
        proof: &mut KeptProof,
        shown: &Shown,
    ) -> Result<(), Refusal> {
        steps::reached("keep.asked");
        let made = MadeKept {
            id: shown.id.clone(),
            parts: shown.parts.clone(),
            made_at: shown.made_at.unwrap_or(proof.asked_at),
        };
        proof.made = Some(made.clone());
        proof.write(self.home)?;
        steps::reached("keep.id-written");
        self.keep(record, |kept| {
            kept.state = KeptState::Making;
            kept.provider_id = Some(made.id);
            kept.parts = made.parts;
            kept.made_at = Some(made.made_at);
        })
    }

    /// A bucket that somebody else can read is deleted at once, while it is empty.
    pub(crate) async fn refuse_open_bucket(&self, record: &mut Record) -> Refusal {
        let name = record.name.clone();
        let deleted = self.finish(record, Files::Stay).await;
        let (left, fix) = match deleted {
            Ok(()) => (
                "It was deleted again, and nothing was in it".to_owned(),
                "Look at the account's own settings for public access, then try again".to_owned(),
            ),
            Err(why) => (
                format!("Deleting it failed too: {}", why.message),
                format!("Delete it now: anyrig bucket rm {}", record.id),
            ),
        };
        let message =
            format!("The provider does not show that bucket {name} is closed to others. {left}");
        Refusal::new(Cause::NotPrivate, message, fix)
    }

    fn is_new_name(&self, records: &anyrig_store::Records, record: &Record) -> Result<(), Refusal> {
        let what = kept_of(record)?.what;
        // An image that is built anew has the name of the one that it replaces.
        if what == What::Image {
            return Ok(());
        }
        let same = records.sound.iter().find(|one| {
            one.name == record.name
                && one.is_open()
                && one.kept().is_some_and(|kept| kept.what == what)
        });
        same.map_or(Ok(()), |one| {
            Err(Refusal::new(
                Cause::Usage,
                format!(
                    "There is a {} called {} already: {}",
                    what.word(),
                    one.name,
                    one.id
                ),
                "Give another name",
            ))
        })
    }

    /// Closes the record of something that never was. It cost nothing.
    pub(crate) fn close(&self, record: &mut Record) -> Result<(), Refusal> {
        let now = self.clock.now();
        self.keep(record, |kept| {
            kept.state = KeptState::Gone;
            kept.gone_at = Some(now);
        })?;
        steps::reached("keep.closed");
        anyrig_base::files::remove(&self.home.kept_proof(&record.id))
    }
}

/// The refusal when what the provider shows does not fit the proof.
pub(crate) fn not_certain(proof: &KeptProof) -> Refusal {
    Refusal::new(
        Cause::NotOurs,
        format!(
            "anyrig cannot prove which {} is {}: what the provider shows does not fit its proof",
            proof.what.word(),
            proof.kept
        ),
        format!(
            "Look at the provider's own console, and delete the right one there: {}",
            proof.place()
        ),
    )
}
