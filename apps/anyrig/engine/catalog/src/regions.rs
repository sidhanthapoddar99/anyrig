//! Where each login can rent, and which region lies nearest.

use anyrig_provider_contract::Region;
use anyrig_store::{Store, catalog::RegionRow};
use anyrig_types::cause::Refusal;
use jiff::{SignedDuration, Timestamp};

use crate::lists::{is_word, shown};

/// How long a list of regions stays true, at every provider. A new region comes a few times in a year.
pub const STAY: SignedDuration = SignedDuration::from_hours(24);

/// The most regions of one login. The largest provider has fewer than a hundred.
const MOST: usize = 1000;

/// The mean radius of the earth.
const RADIUS_KM: f64 = 6371.0;

/// Keeps the regions of a login in the place of the ones before.
pub fn keep(
    store: &Store,
    (provider, profile): (&str, &str),
    regions: Vec<Region>,
    now: Timestamp,
) -> Result<(), Refusal> {
    // A place outside the earth would be the nearest or the furthest of all.
    let is_on_earth = |(north, east): &(i32, i32)| {
        (-90_000..=90_000).contains(north) && (-180_000..=180_000).contains(east)
    };
    let rows: Vec<_> = regions
        .into_iter()
        .filter(|one| is_word(&one.name))
        .take(MOST)
        .map(|one| RegionRow {
            name: one.name,
            place: one.place.as_deref().map(shown),
            country: one
                .country
                .as_deref()
                .map(|its| shown(its).to_ascii_uppercase()),
            at: one.at.filter(is_on_earth),
            is_on: one.is_on,
            as_of: now,
        })
        .collect();
    store.write(|change| change.put_regions(provider, profile, &rows))
}

pub fn is_fresh(rows: &[RegionRow], now: Timestamp) -> bool {
    let oldest = rows.iter().map(|one| one.as_of).min();
    oldest.is_some_and(|at| at <= now && now.duration_since(at) < STAY)
}

/// The way along the ground between two places, in whole kilometres. A delay would say more, and it would need
/// a server in each region.
pub fn distance_km(from: (i32, i32), to: (i32, i32)) -> u32 {
    let radians = |thousandths: i32| (f64::from(thousandths) / 1000.0).to_radians();
    let (north, other_north) = (radians(from.0), radians(to.0));
    let half = |a: f64, b: f64| ((b - a) / 2.0).sin().powi(2);
    let east = half(radians(from.1), radians(to.1));
    let part = half(north, other_north) + north.cos() * other_north.cos() * east;
    let km = 2.0 * RADIUS_KM * part.clamp(0.0, 1.0).sqrt().asin();
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "half the way around the earth is 20,000 km"
    )]
    let km = km.round() as u32;
    km
}

/// The region that lies nearest to `from`, of those that `has` something. One that is off is left out, and one
/// whose place nobody knows comes last. Two at the same distance come by name.
pub fn nearest<'a>(
    regions: &'a [RegionRow],
    from: &str,
    has: impl Fn(&RegionRow) -> bool,
) -> Option<(&'a RegionRow, Option<u32>)> {
    let start = regions.iter().find(|one| one.name == from)?.at;
    let others = regions
        .iter()
        .filter(|one| one.name != from && one.is_on != Some(false) && has(one));
    let far = |one: &RegionRow| Some(distance_km(start?, one.at?));
    others
        .map(|one| (one, far(one)))
        .min_by_key(|(one, km)| (km.is_none(), *km, one.name.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn region(name: &str, at: Option<(i32, i32)>, is_on: Option<bool>) -> RegionRow {
        RegionRow {
            name: name.to_owned(),
            place: None,
            country: None,
            at,
            is_on,
            as_of: Timestamp::UNIX_EPOCH,
        }
    }

    #[test]
    fn the_nearest_region_is_on_and_has_it() {
        let frankfurt = (50_110, 8_682);
        let all = [
            region("frankfurt", Some(frankfurt), Some(true)),
            region("zurich", Some((47_377, 8_542)), Some(false)),
            region("paris", Some((48_857, 2_352)), Some(true)),
            region("dublin", Some((53_350, -6_260)), None),
            region("dublin-2", Some((53_350, -6_260)), None),
            region("somewhere", None, Some(true)),
        ];
        let find = |names: &[&str]| {
            let found = nearest(&all, "frankfurt", |one| names.contains(&one.name.as_str()));
            found.map(|(one, km)| (one.name.clone(), km))
        };
        let (name, km) = find(&["zurich", "paris", "dublin"]).expect("one");
        assert_eq!(name, "paris");
        assert!((470..490).contains(&km.expect("a distance")));
        assert_eq!(find(&["dublin-2", "dublin"]).expect("one").0, "dublin");
        assert_eq!(find(&["somewhere"]), Some(("somewhere".to_owned(), None)));
        assert_eq!(find(&["zurich"]), None);
        // Half around the earth, and nothing at all.
        assert_eq!(distance_km((0, 0), (0, 180_000)), 20_015);
        assert_eq!(distance_km(frankfurt, frankfurt), 0);
    }

    #[test]
    fn a_region_outside_the_earth_has_no_place() {
        let folder = tempfile::tempdir().expect("a folder");
        let home = anyrig_base::home::Home::at(&folder.path().join("home")).expect("a home");
        let store = Store::open(&home).expect("a store");
        let told = |name: &str, at| Region {
            name: name.to_owned(),
            place: Some("Some\u{1b}where".to_owned()),
            country: Some("de".to_owned()),
            at: Some(at),
            is_on: None,
        };
        let all = vec![
            told("far", (i32::MIN, 0)),
            told("here", (50_110, 8_682)),
            told("no\nname", (0, 0)),
        ];
        keep(&store, ("one", "p"), all, Timestamp::UNIX_EPOCH).expect("kept");
        let rows = store.regions("one", "p").expect("read");
        let its: Vec<_> = rows.iter().map(|one| (one.name.as_str(), one.at)).collect();
        assert_eq!(its, [("far", None), ("here", Some((50_110, 8_682)))]);
        assert!(!rows[0].place.as_ref().expect("a place").contains('\u{1b}'));
    }
}
