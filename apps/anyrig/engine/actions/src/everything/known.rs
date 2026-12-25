//! Whose a thing on an account is, by the records and the proofs of this computer.

use std::collections::BTreeSet;

use anyrig_base::{
    home::Home,
    kept_proof::{FoundKept, KeptProof},
    proof::{Found, Proof},
};
use anyrig_provider_contract::Seen;
use anyrig_store::{Records, Store};
use anyrig_types::{cause::Refusal, id::RecordId, record::Record};

use super::Whose;

/// What this computer knows of its own servers and of what it keeps.
pub(super) struct Known {
    pub(super) records: Records,
    proofs: Vec<Proof>,
    kept: Vec<KeptProof>,
    /// Proofs that nobody can read.
    broken: Vec<RecordId>,
}

impl Known {
    pub(super) fn read(home: &Home) -> Result<Self, Refusal> {
        // The proofs first: a start writes its record before its proof, so none of them looks unknown then.
        let (mut proofs, mut broken) = (Vec::new(), Vec::new());
        for id in home.proofs()? {
            match Proof::read(home, &id)? {
                Found::Whole(proof) => proofs.push(*proof),
                Found::Unreadable => broken.push(id),
                Found::Missing => {}
            }
        }
        let mut kept = Vec::new();
        for id in home.kept_proofs()? {
            match KeptProof::read(home, &id)? {
                FoundKept::Whole(proof) => kept.push(*proof),
                FoundKept::Unreadable => broken.push(id),
                FoundKept::Missing => {}
            }
        }
        Ok(Self {
            records: Store::open(home)?.list(false)?,
            proofs,
            kept,
            broken,
        })
    }

    /// Whose it is, by the IDs that the provider gave when this computer asked for it. The tag alone never
    /// makes a thing ours.
    pub(super) fn whose(&self, provider: &str, seen: &Seen) -> (Whose, Option<RecordId>) {
        let is_in = |id: Option<&String>, parts: &[String]| {
            id == Some(&seen.id) || parts.contains(&seen.id)
        };
        let made = |record: &&Record| {
            let server = record
                .server()
                .filter(|_| record.account.provider == provider);
            server.is_some_and(|server| is_in(server.provider_id.as_ref(), &server.parts))
        };
        if let Some(record) = self.records.sound.iter().find(made) {
            return (Whose::Ours, Some(record.id.clone()));
        }
        let proved = |proof: &&Proof| {
            let made = proof.made.as_ref().filter(|_| proof.provider == provider);
            made.is_some_and(|made| is_in(Some(&made.id), &made.parts))
        };
        if let Some(proof) = self.proofs.iter().find(proved) {
            return (Whose::Ours, Some(proof.server.clone()));
        }
        if let Some(whose) = self.kept(provider, seen) {
            return (whose, None);
        }
        let Some(tag) = &seen.tag else {
            return (Whose::SomebodyElse, None);
        };
        let mut records = self.records.sound.iter();
        let record = records.find(|record| record.id == *tag);
        let has_id = record
            .and_then(Record::server)
            .is_some_and(|server| server.provider_id.is_some());
        let is_unread = self.broken.contains(tag) || (record.is_none() && self.records.know(tag));
        let whose = if has_id {
            Whose::CopiedTag
        } else if record.is_some() || is_unread || self.proofs.iter().any(|its| its.server == *tag)
        {
            // Its start may be under way, or its answer was lost.
            Whose::CannotTell
        } else {
            return (Whose::OtherAnyrig, None);
        };
        (whose, Some(tag.clone()))
    }

    /// The same for a bucket, a snapshot or an image, by the ID in its record or its proof. Nothing when its tag names
    /// none of them.
    fn kept(&self, provider: &str, seen: &Seen) -> Option<Whose> {
        if self.kept_record(provider, seen).is_some() {
            return Some(Whose::Ours);
        }
        let is_in = |id: &String, parts: &[String]| *id == seen.id || parts.contains(&seen.id);
        let proved = self.kept.iter().any(|proof| {
            let made = proof.made.as_ref().filter(|_| proof.provider == provider);
            made.is_some_and(|made| is_in(&made.id, &made.parts))
        });
        if proved {
            return Some(Whose::Ours);
        }
        let tag = seen.tag.as_ref()?;
        let mut records = self.records.sound.iter();
        let record = records.find_map(|one| one.kept().filter(|_| one.id == *tag));
        match record {
            Some(kept) if kept.provider_id.is_some() => Some(Whose::CopiedTag),
            // Its making may be under way, or its answer was lost.
            Some(_) => Some(Whose::CannotTell),
            None => (self.kept.iter().any(|proof| proof.kept == *tag)).then_some(Whose::CannotTell),
        }
    }

    pub(super) fn kept_record(&self, provider: &str, seen: &Seen) -> Option<&Record> {
        self.records.sound.iter().find(|record| {
            let kept = record
                .kept()
                .filter(|_| record.account.provider == provider);
            kept.is_some_and(|kept| {
                kept.provider_id.as_ref() == Some(&seen.id) || kept.parts.contains(&seen.id)
            })
        })
    }

    /// The account's own region, and each one where this computer has an open server or keeps something with that
    /// login.
    pub(super) fn regions(&self, account: &anyrig_config::Account) -> BTreeSet<String> {
        let mut regions: BTreeSet<_> = account.region.iter().cloned().collect();
        let open = self.records.sound.iter().filter(|record| record.is_open());
        for record in open {
            let its = &record.account;
            if (&its.provider, &its.profile) == (&account.provider, &account.profile) {
                regions.extend(record.server().map(|server| server.region.clone()));
                regions.extend(record.kept().map(|kept| kept.region.clone()));
            }
        }
        let servers = self.proofs.iter();
        let servers = servers.map(|its| (&its.provider, &its.profile, &its.region));
        let kept = self.kept.iter();
        let kept = kept.map(|its| (&its.provider, &its.profile, &its.region));
        for (provider, profile, region) in servers.chain(kept) {
            if (provider, profile) == (&account.provider, &account.profile) {
                regions.insert(region.clone());
            }
        }
        regions
    }
}
