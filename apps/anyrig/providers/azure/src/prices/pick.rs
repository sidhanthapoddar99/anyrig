//! The rules that pick one line of the price list for each thing. They were tried on every line of a whole region.

use std::collections::{BTreeMap, BTreeSet};

use jiff::Timestamp;

use super::price::DISKS;
use crate::list::{Line, single};

/// The price on demand and as Spot of each size, by its name. A size with two answers has none.
pub(super) fn machines(lines: &[Line], now: Timestamp) -> BTreeMap<(String, bool), u64> {
    let mut all: BTreeMap<(String, bool), BTreeSet<u64>> = BTreeMap::new();
    for line in lines {
        let is_other = ["Windows", "Cloud Services"]
            .iter()
            .any(|word| line.product().contains(word));
        let says = |word: &str| line.meter().contains(word) || line.sku().contains(word);
        // `Low Priority` is the lower price of an older service and not that of Spot.
        if is_other || says("Low Priority") {
            continue;
        }
        if let (Some(name), Some(price)) = (&line.arm_sku_name, line.first_price("1 Hour", now)) {
            let key = (name.clone(), says("Spot"));
            all.entry(key).or_default().insert(price);
        }
    }
    let one = |(key, prices): (_, BTreeSet<u64>)| Some((key, single(prices.into_iter())?));
    all.into_iter().filter_map(one).collect()
}

pub(super) fn disks(lines: &[Line], now: Timestamp) -> BTreeMap<u32, u64> {
    let of = |name: &str| {
        let (sku, meter) = (format!("{name} LRS"), format!("{name} LRS Disk"));
        let fits = lines
            .iter()
            .filter(|line| line.sku() == sku && line.meter() == meter);
        single(fits.filter_map(|line| line.first_price("1/Month", now)))
    };
    DISKS
        .into_iter()
        .filter_map(|(gib, name)| Some((gib, of(name)?)))
        .collect()
}

pub(super) fn address(lines: &[Line], now: Timestamp) -> Option<u64> {
    let fits = lines
        .iter()
        .filter(|line| line.meter() == "Standard IPv4 Static Public IP");
    single(fits.filter_map(|line| line.first_price("1 Hour", now)))
}
