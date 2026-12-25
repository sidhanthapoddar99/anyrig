//! What a price was before. A point is written only when a price changes, because a daily copy of a whole price
//! list would be most of the database.

use std::collections::BTreeMap;

use anyrig_provider_contract::PricePoint;
use anyrig_store::{
    Change, Store,
    catalog::{OfferRow, PointRow, Series, Source},
};
use anyrig_types::{cause::Refusal, money::Usd, server::Capacity};
use jiff::{SignedDuration, Timestamp};

use crate::lists::known_price;

/// How many days a person sees.
pub const DAYS: u32 = 30;
/// A year and a month, so that a month can be held against the same one a year ago.
const KEPT: SignedDuration = SignedDuration::from_hours(400 * 24);
/// How long the past that a provider told is not asked for again.
pub const PAST_STAYS: SignedDuration = SignedDuration::from_hours(6);
const DAY: SignedDuration = SignedDuration::from_hours(24);
/// The most moments of one price that a provider may tell at once.
const MOST_POINTS: usize = 20_000;
/// The most models of GPUs that one look at a market writes down for each region together.
const MOST_FAMILIES: usize = 2000;
const HOUR_MS: i64 = 3_600_000;

/// What stays the same on a market while single offers come and go, such as `1 × RTX 4090`. An offer is one of
/// a market when it stands on somebody's own host or ends at a time. A host without a known GPU has no such
/// name, because no two of them are alike.
pub fn family(offer: &OfferRow) -> Option<String> {
    let gpus = offer.specs.gpus.as_ref().filter(|its| its.count > 0)?;
    let model = gpus.model.as_ref()?;
    is_single(offer).then(|| format!("{} × {model}", gpus.count))
}

/// Whether nobody can rent the same thing again later.
pub fn is_single(offer: &OfferRow) -> bool {
    offer.host.is_some() || offer.until.is_some()
}

/// The price that a person pays at this moment. Nothing when nobody knows it.
pub fn price_now(offer: &OfferRow) -> Option<Usd> {
    known_price(offer).map(|price| offer.now.unwrap_or(price))
}

/// Writes down what a new list says of the prices.
pub(crate) fn see(
    change: &Change<'_>,
    provider: &str,
    offers: &[OfferRow],
    now: Timestamp,
) -> Result<(), Refusal> {
    let mut families: BTreeMap<Series, PointRow> = BTreeMap::new();
    let hour = now.as_millisecond().div_euclid(HOUR_MS) * HOUR_MS;
    let hour = Timestamp::from_millisecond(hour).unwrap_or(now);
    for offer in offers {
        // What an account pays in units has no past in dollars, because each rate would draw another line.
        let known = price_now(offer).filter(|_| offer.own_price.is_none());
        let Some(price) = known else { continue };
        let series = |what: &str| Series {
            provider: provider.to_owned(),
            region: offer.region.clone(),
            what: what.to_owned(),
            is_spot: offer.capacity == Capacity::Spot,
        };
        if is_single(offer) {
            let Some(what) = family(offer) else { continue };
            let series = series(&what);
            if families.len() >= MOST_FAMILIES && !families.contains_key(&series) {
                continue;
            }
            let point = families.entry(series).or_insert(PointRow {
                at: hour,
                lowest: price,
                highest: price,
                offers: Some(0),
            });
            point.lowest = point.lowest.min(price);
            point.highest = point.highest.max(price);
            point.offers = point.offers.map(|count| count.saturating_add(1));
            continue;
        }
        let series = series(&offer.server_type);
        let last = change.last_point(&series, Source::Seen)?;
        if last.is_none_or(|last| last.highest != price) {
            let point = PointRow {
                at: now,
                lowest: price,
                highest: price,
                offers: None,
            };
            change.put_point(&series, Source::Seen, &point)?;
        }
    }
    for (series, mut point) in families {
        // One point an hour. The lowest and the highest of all lists in it stay.
        let last = change.last_point(&series, Source::Seen)?;
        if let Some(last) = last.filter(|last| last.at == point.at) {
            point.lowest = point.lowest.min(last.lowest);
            point.highest = point.highest.max(last.highest);
            point.offers = point.offers.max(last.offers);
        }
        change.put_point(&series, Source::Seen, &point)?;
    }
    change.forget_points(provider, now - KEPT)
}

/// Keeps what the provider told of the past of one type, and that it was asked, also when it said nothing.
pub fn keep(
    store: &Store,
    of: &Series,
    points: &[PricePoint],
    now: Timestamp,
) -> Result<(), Refusal> {
    // The newest ones, and none from a time that has not come.
    let is_real = |one: &&PricePoint| {
        one.at <= now && one.at >= now - KEPT && one.lowest.min(one.highest) > Usd::ZERO
    };
    let mut points: Vec<_> = points.iter().filter(is_real).collect();
    points.sort_by_key(|one| std::cmp::Reverse(one.at));
    points.truncate(MOST_POINTS);
    store.write(|change| {
        for one in points {
            let point = PointRow {
                at: one.at,
                lowest: one.lowest.min(one.highest),
                highest: one.highest.max(one.lowest),
                offers: None,
            };
            change.put_point(of, Source::Provider, &point)?;
        }
        change.asked_for_past(of, now)
    })
}

/// The price of one type, or of one model and count of GPUs, over the last days.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Past {
    pub of: Series,
    pub source: Source,
    /// The last price that is known to hold now. Nothing when nobody looked for a day.
    pub now: Option<Usd>,
    pub lowest: Option<Usd>,
    pub highest: Option<Usd>,
    /// The highest price of each of the last [`DAYS`] days, the oldest first. A day that nobody saw is empty and
    /// never a zero. The highest one stands there, because who plans by it is never surprised upwards.
    pub line: Vec<Option<Usd>>,
    /// Since when a price is known at all.
    pub since: Option<Timestamp>,
}

/// The last days of a price. What the provider told goes before what anyrig saw, because it has no gaps.
/// `seen_until` is when the list with this price was last read.
pub fn past(
    store: &Store,
    of: &Series,
    seen_until: Option<Timestamp>,
    now: Timestamp,
) -> Result<Past, Refusal> {
    let told = store.points(of, Source::Provider)?;
    let (source, points, until) = if told.is_empty() {
        (Source::Seen, store.points(of, Source::Seen)?, seen_until)
    } else {
        (Source::Provider, told, store.past_asked_at(of)?)
    };
    Ok(work_out(of.clone(), source, &points, until, now))
}

fn work_out(
    of: Series,
    source: Source,
    points: &[PointRow],
    until: Option<Timestamp>,
    now: Timestamp,
) -> Past {
    let days = i32::try_from(DAYS).unwrap_or_default();
    let begin = |day: i32| now - DAY * (days - day);
    let mut line = Vec::new();
    let (mut lowest, mut highest): (Option<Usd>, Option<Usd>) = (None, None);
    for day in 0..days {
        let (from, to) = (begin(day), begin(day + 1));
        // A price holds until the next one, as long as somebody went on looking. A market has another price at
        // each look, so there nothing is carried over.
        let before = points.iter().rev().find(|one| one.at < from);
        let before =
            before.filter(|one| one.offers.is_none() && until.is_some_and(|its| its >= from));
        let within = points.iter().filter(|one| one.at >= from && one.at < to);
        let mut most = None;
        for one in before.into_iter().chain(within) {
            most = most.max(Some(one.highest));
            lowest = Some(lowest.map_or(one.lowest, |its| its.min(one.lowest)));
            highest = highest.max(Some(one.highest));
        }
        line.push(most);
    }
    // A point of this very moment belongs to the last day.
    if let Some(one) = points.last().filter(|one| one.at >= now) {
        if let Some(last) = line.last_mut() {
            *last = (*last).max(Some(one.highest));
        }
        lowest = Some(lowest.map_or(one.lowest, |its| its.min(one.lowest)));
        highest = highest.max(Some(one.highest));
    }
    let is_new = until.is_some_and(|at| now.duration_since(at) <= DAY);
    // On a market the cheapest offer is what a person can have now.
    let last = points.last().filter(|_| is_new);
    Past {
        now: last.map(|one| {
            if one.offers.is_some() {
                one.lowest
            } else {
                one.highest
            }
        }),
        since: points.first().map(|one| one.at),
        of,
        source,
        lowest,
        highest,
        line,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: &str = "2027-01-10T12:00:00Z";

    fn at(days: i32) -> Timestamp {
        NOW.parse::<Timestamp>().expect("a time") - DAY * days
    }

    fn point(days: i32, cents: u64, offers: Option<u32>) -> PointRow {
        let price = Usd::from_micros(cents * 10_000);
        PointRow {
            at: at(days),
            lowest: price,
            highest: price,
            offers,
        }
    }

    fn of() -> Series {
        Series {
            provider: "one".to_owned(),
            region: "here".to_owned(),
            what: "a".to_owned(),
            is_spot: true,
        }
    }

    fn known(line: &[Option<Usd>]) -> usize {
        line.iter().flatten().count()
    }

    #[test]
    fn a_day_that_nobody_saw_is_empty_and_never_a_zero() {
        let points = [point(3, 30, None), point(1, 20, None)];
        let past = work_out(of(), Source::Seen, &points, Some(at(0)), at(0));
        assert_eq!((past.line.len(), known(&past.line)), (30, 3));
        assert!(past.line[..27].iter().all(Option::is_none));
        assert_eq!(past.line[27], Some(Usd::from_micros(300_000)));
        assert_eq!(past.now, Some(Usd::from_micros(200_000)));
        // Nobody looked again after the second day, so the price of today is not known.
        let past = work_out(of(), Source::Seen, &points[..1], Some(at(2)), at(0));
        assert_eq!((known(&past.line), past.now), (2, None));
    }

    #[test]
    fn a_market_is_known_only_on_the_days_that_somebody_looked() {
        let points = [point(20, 30, Some(2)), point(3, 50, Some(4))];
        let past = work_out(of(), Source::Seen, &points, Some(at(0)), at(0));
        assert_eq!(known(&past.line), 2);
        let price = |cents: u64| Some(Usd::from_micros(cents * 10_000));
        assert_eq!((past.lowest, past.highest), (price(30), price(50)));
    }

    /// What a provider tells of the past is from somebody else too.
    #[test]
    fn a_past_from_the_future_or_for_nothing_is_not_kept() {
        let folder = tempfile::tempdir().expect("a folder");
        let home = anyrig_base::home::Home::at(&folder.path().join("home")).expect("a home");
        let store = Store::open(&home).expect("a store");
        let told = |days: i32, cents: u64| PricePoint {
            at: at(days),
            lowest: Usd::from_micros(cents * 10_000),
            highest: Usd::from_micros(cents * 10_000),
        };
        let points = [told(2, 30), told(-9, 1), told(1, 0), told(500, 5)];
        keep(&store, &of(), &points, at(0)).expect("kept");
        let past = past(&store, &of(), None, at(0)).expect("a past");
        assert_eq!(
            (past.lowest, past.since),
            (Some(Usd::from_micros(300_000)), Some(at(2)))
        );
    }
}
