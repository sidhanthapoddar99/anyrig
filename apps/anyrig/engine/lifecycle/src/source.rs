//! A start from an image or a snapshot of this computer's own list, instead of the provider's plain system.

use anyrig_base::kept_proof::{FoundKept, KeptProof};
use anyrig_store::{Row, Store};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::{NodeId, RecordId},
    kept::{Kept, KeptState, What},
    record::Record,
    specs::Arch,
};

use crate::{Lifecycle, Request, not_a_server};

/// What a server starts from, by the provider's own ID.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Source {
    pub(crate) id: String,
    pub(crate) disk_gib: Option<u32>,
}

impl Lifecycle<'_> {
    /// Refuses an image or a snapshot where the provider keeps none, before anything is asked there.
    pub(crate) fn takes_a_source(&self, request: &Request) -> Result<(), Refusal> {
        if request.from.is_none() || self.provider.images().is_some() {
            return Ok(());
        }
        Err(Refusal::new(
            Cause::Unsupported,
            format!(
                "{} starts no server from an image or a snapshot with anyrig",
                self.provider.name()
            ),
            "Leave the image out, or name an account of another provider",
        ))
    }

    /// Refuses what no server could start from, before money is set aside: a server from the wrong region or for
    /// another processor never answers, and it costs money until that shows. `wanted` is the first server of the
    /// request.
    pub(crate) async fn check_source(
        &self,
        wanted: &Record,
        arch: Option<Arch>,
    ) -> Result<(), Refusal> {
        self.can_start_from(wanted, arch)?;
        self.source(wanted)?;
        self.is_still_ours(wanted).await
    }

    /// The same by the records alone.
    ///
    /// `arch` is the processor of the offer. An offer that does not say it is let through, because the start itself
    /// finds out and ends the server.
    pub(crate) fn can_start_from(
        &self,
        wanted: &Record,
        arch: Option<Arch>,
    ) -> Result<(), Refusal> {
        let server = wanted.server().ok_or_else(|| not_a_server(&wanted.id))?;
        let (Some(from), region) = (&server.from, &server.region) else {
            return Ok(());
        };
        let (record, kept) = self.kept(from)?;
        let word = kept.what.word();
        if kept.region != *region {
            return Err(Refusal::new(
                Cause::WrongRegion,
                format!(
                    "{word} {} lies in {}, and this asks for {region}",
                    record.name, kept.region
                ),
                format!("Ask for a server in {}", kept.region),
            ));
        }
        if let (Some(needs), Some(arch)) = (&kept.arch, arch)
            && needs != arch.word()
        {
            return Err(Refusal::new(
                Cause::NoImage,
                format!(
                    "{word} {} starts on {needs}, and this type has {}",
                    record.name,
                    arch.word()
                ),
                "Ask for a type with the same processor, or build the image on this one",
            ));
        }
        Ok(())
    }

    /// What this server starts from. It has to lie in the account that pays for the server.
    pub(crate) fn source(&self, record: &Record) -> Result<Option<Source>, Refusal> {
        let server = record.server().ok_or_else(|| not_a_server(&record.id))?;
        let Some(from) = &server.from else {
            return Ok(None);
        };
        let (its, kept) = self.kept(from)?;
        let is_same = its.account.provider == record.account.provider
            && its.account.account_id == record.account.account_id;
        if !is_same {
            return Err(Refusal::new(
                Cause::NoImage,
                format!(
                    "{} {} lies in another account: {}, {}",
                    kept.what.word(),
                    its.name,
                    its.account.provider,
                    its.account.account_id
                ),
                "Start the server with the account that the image was made with",
            ));
        }
        let id = kept
            .provider_id
            .clone()
            .ok_or_else(|| not_ready(&its, &kept))?;
        Ok(Some(Source {
            id,
            disk_gib: kept.disk_gib,
        }))
    }

    /// Refuses an image or a snapshot that the provider does not show as the one that this computer made. Its record
    /// can be older than what somebody did in the provider's console, and a server from another one would run
    /// what somebody else put there.
    pub(crate) async fn is_still_ours(&self, record: &Record) -> Result<(), Refusal> {
        let server = record.server().ok_or_else(|| not_a_server(&record.id))?;
        let Some(from) = &server.from else {
            return Ok(());
        };
        let (its, kept) = self.kept(from)?;
        let called = format!("{} {}", kept.what.word(), its.name);
        let refused = |cause, message: String| {
            let word = kept.what.word();
            let fix = format!("Make another one, and delete this one: anyrig {word} rm {from}");
            Err(Refusal::new(cause, message, fix))
        };
        let made = match KeptProof::read(self.home, from)? {
            FoundKept::Whole(proof) => proof.made,
            FoundKept::Missing | FoundKept::Unreadable => None,
        };
        let Some(made) = made.filter(|made| Some(&made.id) == kept.provider_id.as_ref()) else {
            return refused(
                Cause::NotOurs,
                format!("Nothing on this computer proves that it made {called}"),
            );
        };
        let images = self
            .provider
            .images()
            .ok_or_else(|| not_ready(&its, &kept))?;
        let all = images.kept(&kept.region).await?;
        match all.iter().find(|one| one.id == made.id) {
            None => refused(
                Cause::NoImage,
                format!("The provider does not show {called} any more"),
            ),
            Some(shown) if shown.tag.as_ref() != Some(from) => refused(
                Cause::NotOurs,
                format!("The provider shows {called} without the tag that anyrig gave it"),
            ),
            Some(shown) if shown.has_failed || !shown.is_ready => refused(
                Cause::NoImage,
                format!("The provider says that {called} is not ready"),
            ),
            Some(shown) if shown.is_public == Some(true) => refused(
                Cause::NotPrivate,
                format!(
                    "The provider shows that everybody can use {called}, with all that is on its disk"
                ),
            ),
            Some(_) => Ok(()),
        }
    }

    fn kept(&self, id: &RecordId) -> Result<(Record, Kept), Refusal> {
        to_use(self.store, self.node, id)
    }

    /// The disk that a server needs for what it starts from, so that its price is the one of that disk. Whether it
    /// can be used at all is for [`Self::check_source`] to say.
    pub(crate) fn disk_for(&self, request: &Request) -> Result<Option<u32>, Refusal> {
        let Some(from) = &request.from else {
            return Ok(None);
        };
        Ok(match self.store.get(from)? {
            Some(Row::Sound(record)) => record.kept().and_then(|kept| kept.disk_gib),
            _ => None,
        })
    }
}

/// The image or snapshot of this computer with this ID, when a server can start from it.
pub fn to_use(store: &Store, node: &NodeId, id: &RecordId) -> Result<(Record, Kept), Refusal> {
    let none = || {
        Refusal::new(
            Cause::NoImage,
            format!("{id} is no image and no snapshot of this computer"),
            "See them with: anyrig image ls, anyrig snapshot ls",
        )
    };
    let Some(Row::Sound(record)) = store.get(id)? else {
        return Err(none());
    };
    let kept = record.kept().cloned().ok_or_else(none)?;
    if kept.what == What::Bucket || record.owner != *node {
        return Err(none());
    }
    if kept.state != KeptState::Ready {
        return Err(not_ready(&record, &kept));
    }
    Ok((*record, kept))
}

fn not_ready(record: &Record, kept: &Kept) -> Refusal {
    Refusal::new(
        Cause::NoImage,
        format!(
            "{} {} is {}",
            kept.what.word(),
            record.name,
            kept.state.word()
        ),
        format!("See how it stands: anyrig {} ls", kept.what.word()),
    )
}
