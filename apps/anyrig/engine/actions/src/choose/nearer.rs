//! Where else a job would fit, when nothing here does.

use anyrig_caps::cost_of;
use anyrig_catalog::{
    choosing::{Allowed, Job, NoneFits, Out},
    lists::known_price,
};
use anyrig_store::catalog::OfferRow;
use anyrig_types::{
    cause::{Cause, Refusal},
    server::Capacity,
    words::{plain, price},
};

use super::{Wish, told::quoted};
use crate::{
    lists::{Around, Named},
    regions::nearest_with,
    types,
};

/// The nearest region that has what is missing here, as a sentence with its command.
#[derive(Default)]
pub(super) struct Nearer(Option<String>);

impl Nearer {
    /// The refusal, with this as its fix when only another machine is missing. An account that is closed has a fix
    /// of its own.
    pub(super) fn or(self, refusal: Refusal, none: &NoneFits) -> Refusal {
        let out = none.closest.as_ref().map(|one| &one.out);
        let is_missing = matches!(out, None | Some(Out::DoesNotFit));
        match self.0 {
            Some(fix) if is_missing && refusal.cause == Cause::WrongRegion => {
                Refusal { fix, ..refusal }
            }
            _ => refusal,
        }
    }
}

/// Where the nearest one is that would fit, from what the kept lists say of other regions.
pub(super) fn nearer(
    around: &Around<'_>,
    wish: &Wish,
    job: &Job,
    accounts: &[Named],
) -> Result<Nearer, Refusal> {
    let is_meant = |name: &String| job.account.as_ref().is_none_or(|its| its.account == *name);
    let fits = |one: &OfferRow| {
        types::fits(&job.need, one)
            && job.capacity.takes(one.capacity)
            && job.server_type.as_ref().is_none_or(|name| *name == one.server_type)
            // One that nobody can pay for longer than a moment helps nobody.
            && known_price(one).is_some_and(|price| cost_of(price, job.start, job.end).is_ok())
    };
    let mut best: Option<(u32, String)> = None;
    for named in accounts.iter().filter(|(name, _)| is_meant(name)) {
        let from = wish.region.as_ref().or(named.1.region.as_ref());
        let Some(from) = from else { continue };
        let found = nearest_with(around, named, from, fits)?;
        let Some((region, km, offer)) = found else {
            continue;
        };
        let far = km.map_or_else(String::new, |km| format!(", {km} km away"));
        let what = match (&wish.need, &wish.server_type) {
            (Some(need), _) => format!("--need {}", quoted(&need.written())),
            (None, name) => format!("--type {}", quoted(name.as_deref().unwrap_or_default())),
        };
        let paid = match wish.capacity {
            Allowed::Only(Capacity::OnDemand) => "",
            Allowed::Only(Capacity::Spot) => " --capacity spot",
            Allowed::Any => " --capacity any",
        };
        let text = format!(
            "The nearest region that had one is {}{far}, with {} at {}. Look there: anyrig choose {what} \
             --account {} --region {}{paid}",
            plain(&region),
            plain(&offer.server_type),
            price(offer.now.unwrap_or(offer.price)),
            quoted(&named.0),
            quoted(&region)
        );
        let km = km.unwrap_or(u32::MAX);
        if best.as_ref().is_none_or(|(least, _)| km < *least) {
            best = Some((km, text));
        }
    }
    Ok(Nearer(best.map(|(_, text)| text)))
}
