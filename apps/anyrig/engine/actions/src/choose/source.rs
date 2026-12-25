//! A job that starts from an image or a snapshot. It lies in one region of one account, runs on one processor and
//! needs a disk that is large enough, so it decides a part of the choice, and its disk is in every price.

use anyrig_catalog::{
    choosing::{Closed, Out, Source},
    lists,
};
use anyrig_lifecycle::{offers_with_disk, to_use};
use anyrig_provider_contract::Provider;
use anyrig_store::catalog::OfferRow;
use anyrig_types::{
    cause::{Cause, Refusal},
    record::Record,
    specs::Arch,
    words::clean,
};

use super::{Wish, gather::closed};
use crate::{ANY, Engine, lists::Named, run};

/// What the servers of a job start from.
pub(super) struct Origin {
    pub(super) source: Source,
    /// As an option behind a command. The ID, because the name can mean a newer one tomorrow.
    pub(super) option: String,
    record: Record,
    /// The name of its account in config.toml, when it still stands there.
    account: Option<String>,
}

impl Origin {
    /// Refuses one that no server can start from, and a request that asks for a server where it does not lie.
    pub(super) fn of(engine: &Engine, wish: &Wish) -> Result<Option<Self>, Refusal> {
        let Some(id) = &wish.from else {
            return Ok(None);
        };
        let (record, kept) = to_use(&engine.store, &engine.node, id)?;
        let word = kept.what.word();
        let called = format!("{word} {}", clean(&record.name));
        let paid = &record.account;
        let account = engine.config.account_of(&paid.provider, &paid.profile);
        let account = account.map(|(name, _)| name.to_owned());
        let arch = kept.arch.as_deref().and_then(Arch::named);
        let region = wish.region.as_ref().filter(|region| *region != ANY);
        if let Some(region) = region.filter(|region| **region != kept.region) {
            return Err(Refusal::new(
                Cause::WrongRegion,
                format!(
                    "{called} lies in {}, and this asks for {region}",
                    kept.region
                ),
                format!("Ask for a server in {}", kept.region),
            ));
        }
        let asked = wish.need.as_ref().and_then(|need| need.arch);
        if let (Some(needs), Some(asked)) = (arch, asked)
            && needs != asked
        {
            return Err(Refusal::new(
                Cause::NoImage,
                format!(
                    "{called} starts on {}, and this asks for {}",
                    needs.word(),
                    asked.word()
                ),
                "Ask for the same processor, or build the image on this one",
            ));
        }
        Ok(Some(Self {
            source: Source {
                called,
                owner: match &account {
                    Some(name) => format!("account {name}"),
                    None => format!(
                        "login {} of {}, which is no account in config.toml",
                        clean(&paid.profile),
                        paid.provider
                    ),
                },
                region: kept.region.clone(),
                arch,
                disk_gib: kept.disk_gib,
            },
            option: format!(" --{} {id}", if word == "image" { "image" } else { "from" }),
            record,
            account,
        }))
    }

    /// The same wish in the one region that is left.
    pub(super) fn limits(&self, wish: &Wish) -> Wish {
        Wish {
            region: Some(self.source.region.clone()),
            near: None,
            ..wish.clone()
        }
    }

    /// Whether this login is of the same provider. Before anything is asked there.
    pub(super) fn may_lie_at(&self, named: &Named) -> Result<(), Closed> {
        if named.1.provider == self.record.account.provider {
            return Ok(());
        }
        Err(self.elsewhere(named))
    }

    /// Whether it lies in the account behind this login. Two logins can open the same one.
    pub(super) fn lies_at(&self, named: &Named, provider: &dyn Provider) -> Result<(), Closed> {
        let its = &self.record.account;
        if named.1.profile == its.profile {
            return Ok(());
        }
        let id = run(async { provider.account_id().await.map_err(Refusal::from) });
        match id {
            Ok(id) if id == its.account_id => Ok(()),
            Ok(_) => Err(self.elsewhere(named)),
            Err(why) => Err(closed(named, Out::NoAnswer, &why)),
        }
    }

    fn elsewhere(&self, named: &Named) -> Closed {
        let Source { called, owner, .. } = &self.source;
        let why = Refusal::new(
            Cause::NoImage,
            format!(
                "{called} lies in {owner}, so nothing at account {} starts from it",
                named.0
            ),
            match &self.account {
                Some(name) => format!("Name its account: --account {name}. Or start without it"),
                None => {
                    "Add its login to config.toml as an account, or start without it".to_owned()
                }
            },
        );
        closed(named, Out::ImageElsewhere, &why)
    }

    /// The same offers at their price with the disk that it needs. One that is not sold with such a disk has the
    /// reason beside it.
    pub(super) fn with_disk(
        &self,
        engine: &Engine,
        named: &Named,
        offers: Vec<OfferRow>,
    ) -> Result<Vec<(OfferRow, Option<Out>)>, Refusal> {
        let Some(gib) = self.source.disk_gib.filter(|_| !offers.is_empty()) else {
            return Ok(offers.into_iter().map(|row| (row, None)).collect());
        };
        let provider = engine.providers.of(&named.1, &engine.home)?;
        let larger = offers_with_disk(&*provider, &self.source.region, gib, &engine.config);
        let larger = run(async { larger.await.map_err(Refusal::from) })?;
        let larger: Vec<_> = larger.into_iter().map(lists::row).collect();
        let same = |row: &OfferRow| {
            let mut all = larger.iter();
            all.find(|its| its.server_type == row.server_type && its.capacity == row.capacity)
        };
        let priced = offers.into_iter().map(|row| match same(&row).cloned() {
            Some(its) => (its, None),
            None => (row, Some(Out::NoSuchDisk(gib))),
        });
        Ok(priced.collect())
    }
}
