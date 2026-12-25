//! Which regions of which account a question looks in, and how far each one is.

use std::collections::BTreeMap;

use anyrig_catalog::regions::{distance_km, nearest};
use anyrig_config::Config;
use anyrig_store::catalog::RegionRow;
use anyrig_types::cause::{Cause, Refusal};

use crate::{
    lists::{ANY, Around, Named, is_unsupported},
    types::Asked,
};

/// The accounts with the regions to look in, and those that are not asked at all.
pub(crate) struct Looking {
    pub(crate) wanted: Vec<(Named, Vec<String>)>,
    pub(crate) not_asked: Vec<Asked>,
    /// The accounts that name no regions, so a search near one looks at all that they have.
    pub(crate) anywhere: Vec<String>,
}

/// What a person should know of an account in [`Looking::anywhere`].
pub(crate) fn is_anywhere(account: &str) -> String {
    format!(
        "{account} does not say where its machines are, so all of them count and not only near ones"
    )
}

fn not_asked((name, account): &Named, region: Option<&str>, why: Refusal) -> Asked {
    Asked {
        account: name.clone(),
        provider: account.provider.clone(),
        region: region.map(ToOwned::to_owned),
        types: 0,
        as_of: None,
        age: None,
        is_fresh: false,
        old: None,
        problem: Some(why),
        note: None,
    }
}

/// Why a region that is off is not asked. anyrig never turns one on, because that changes the account.
fn off(name: &str, region: &str) -> Refusal {
    Refusal::new(
        Cause::WrongRegion,
        format!("Region {region} is not turned on for account {name}"),
        "Turn it on at the provider, or look in another one",
    )
}

impl Looking {
    /// Without a word each account's own region. The word `any` means every region that is on, and never one that
    /// the project's file does not allow. With `near` it means the ones in that region's country, or else the
    /// nearest one.
    pub(crate) fn of(
        around: &Around<'_>,
        config: &Config,
        accounts: Vec<Named>,
        regions: &[String],
        near: Option<&str>,
    ) -> Result<Self, Refusal> {
        let project = config.project.as_ref();
        let only = project.and_then(|project| project.region.as_ref());
        let is_any = regions.iter().any(|one| one == ANY);
        let mut looking = Self {
            wanted: Vec::new(),
            not_asked: Vec::new(),
            anywhere: Vec::new(),
        };
        if !regions.is_empty() && !is_any {
            for named in accounts {
                let login = (named.1.provider.as_str(), named.1.profile.as_str());
                let known = around.store.regions(login.0, login.1)?;
                let is_off = |name: &String| {
                    let mut known = known.iter();
                    known.any(|one| one.name == *name && one.is_on == Some(false))
                };
                let (not, on): (Vec<_>, Vec<_>) = regions.iter().cloned().partition(is_off);
                for region in not {
                    let why = off(&named.0, &region);
                    looking
                        .not_asked
                        .push(not_asked(&named, Some(&region), why));
                }
                if !on.is_empty() {
                    looking.wanted.push((named, on));
                }
            }
            return Ok(looking);
        }
        if !is_any && near.is_none() {
            for named in accounts {
                let region = only.or(named.1.region.as_ref()).cloned();
                looking.wanted.push((named, region.into_iter().collect()));
            }
            return Ok(looking);
        }
        let all = around.regions(&accounts)?;
        let centre = near.map(|name| centre(around, name)).transpose()?;
        for (named, rows) in accounts.into_iter().zip(all) {
            let rows = match rows {
                Ok(rows) => rows,
                // It has no regions of its own to name, so it takes the word as it is, or the one region that the
                // project allows.
                Err(why) if is_unsupported(&why) => {
                    if near.is_some() {
                        looking.anywhere.push(named.0.clone());
                    }
                    let region = only.cloned().unwrap_or_else(|| ANY.to_owned());
                    looking.wanted.push((named, vec![region]));
                    continue;
                }
                Err(why) => {
                    looking.not_asked.push(not_asked(&named, None, why));
                    continue;
                }
            };
            let is_allowed = |one: &&RegionRow| only.is_none_or(|only| *only == one.name);
            let (on, not): (Vec<_>, Vec<_>) = rows
                .iter()
                .filter(is_allowed)
                .partition(|one| one.is_on != Some(false));
            for one in not {
                let why = off(&named.0, &one.name);
                looking
                    .not_asked
                    .push(not_asked(&named, Some(&one.name), why));
            }
            let names = match &centre {
                None => on.iter().map(|one| one.name.clone()).collect(),
                Some(centre) => around_it(&on, centre),
            };
            looking.wanted.push((named, names));
        }
        Ok(looking)
    }
}

/// The regions in the same country, or else the one that lies nearest.
fn around_it(on: &[&RegionRow], centre: &RegionRow) -> Vec<String> {
    let same = on.iter().filter(|one| {
        one.name == centre.name || one.country.is_some() && one.country == centre.country
    });
    let names: Vec<_> = same.map(|one| one.name.clone()).collect();
    if !names.is_empty() {
        return names;
    }
    let mut all: Vec<_> = on.iter().map(|one| (*one).clone()).collect();
    all.push(centre.clone());
    let found = nearest(&all, &centre.name, |_| true);
    found.map(|(one, _)| one.name.clone()).into_iter().collect()
}

/// The region with this name, at whichever provider it is known.
fn centre(around: &Around<'_>, name: &str) -> Result<RegionRow, Refusal> {
    known(around)?
        .into_values()
        .flatten()
        .find(|one| one.name == name && (one.at.is_some() || one.country.is_some()))
        .ok_or_else(|| {
            Refusal::new(
                Cause::Usage,
                format!("Nobody knows where the region {name} lies"),
                "Name a region that one of your accounts has: anyrig regions",
            )
        })
}

/// Every kept region, by its provider.
fn known(around: &Around<'_>) -> Result<BTreeMap<String, Vec<RegionRow>>, Refusal> {
    let mut all: BTreeMap<String, Vec<RegionRow>> = BTreeMap::new();
    for row in around.store.region_logins()? {
        let rows = around.store.regions(&row.0, &row.1)?;
        all.entry(row.0).or_default().extend(rows);
    }
    Ok(all)
}

/// How far each region is from the one that somebody named.
pub(crate) struct Far {
    from: Option<(i32, i32)>,
    known: BTreeMap<String, Vec<RegionRow>>,
}

impl Far {
    pub(crate) fn of(around: &Around<'_>, near: Option<&str>) -> Result<Self, Refusal> {
        Ok(match near {
            None => Self {
                from: None,
                known: BTreeMap::new(),
            },
            Some(near) => Self {
                from: centre(around, near)?.at,
                known: known(around)?,
            },
        })
    }

    pub(crate) fn km(&self, provider: &str, region: &str) -> Option<u32> {
        let mut rows = self.known.get(provider)?.iter();
        let its = rows.find(|one| one.name == region)?.at?;
        Some(distance_km(self.from?, its))
    }
}
