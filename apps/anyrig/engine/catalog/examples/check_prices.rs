//! Holds the prices that anyrig read against those of a public price site. It is for whoever works on anyrig, it
//! never ships, and it asks nobody: both lists are files.
//!
//! `cargo run -p anyrig-catalog --example check_prices -- <listing.json> <instances.json>`
//!
//! The first file comes from `anyrig types --all --json`, the second one from the site.

use std::{collections::BTreeMap, env, fs, process::ExitCode};

use serde_json::Value;

/// How far a price may be off, in thousandths of the site's price.
const MAY_BE_OFF: i128 = 10;

/// What one of the two says of a type in a region.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Said {
    /// In millionths of a dollar for an hour.
    pub price: i128,
    pub cpus: Option<u64>,
    pub memory_mib: Option<u64>,
    pub gpus: Option<u64>,
    /// Every one that the type can be. Empty when nobody says it.
    pub archs: Vec<String>,
}

/// The type and the region.
type Key = (String, String);
type All = BTreeMap<Key, Said>;

/// A price as the site writes it, as text or as a number, without a detour that rounds.
fn micros(value: &Value) -> Option<i128> {
    let text = match value {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        _ => return None,
    };
    let (whole, part) = text.split_once('.').unwrap_or((&text, ""));
    let digits = |text: &str| text.chars().all(|c| c.is_ascii_digit());
    if whole.is_empty() || !digits(whole) || !digits(part) {
        return None;
    }
    let part: String = part.chars().chain("000000".chars()).take(6).collect();
    let whole = whole.parse::<i128>().ok()?.checked_mul(1_000_000)?;
    whole.checked_add(part.parse().ok()?)
}

/// What anyrig read, of the types that are paid on demand.
pub(crate) fn ours(listing: &Value) -> All {
    let types = listing["result"]["types"].as_array();
    let types = types.into_iter().flatten();
    let on_demand = types.filter(|one| one["capacity"] == "on-demand" && one["provider"] == "aws");
    let said = on_demand.filter_map(|one| {
        let word = |name: &str| one[name].as_str().map(str::to_owned);
        let specs = &one["specs"];
        let said = Said {
            price: one["price_per_hour"].as_u64()?.into(),
            cpus: specs["cpus"].as_u64(),
            memory_mib: specs["memory_mib"].as_u64(),
            gpus: specs["gpus"]["count"].as_u64(),
            archs: specs["arch"]
                .as_str()
                .map(str::to_owned)
                .into_iter()
                .collect(),
        };
        Some(((word("server_type")?, word("region")?), said))
    });
    said.collect()
}

/// What the site says, of Linux on demand in every region.
pub(crate) fn theirs(instances: &Value) -> All {
    let mut all = All::new();
    for one in instances.as_array().into_iter().flatten() {
        let Some(name) = one["instance_type"].as_str() else {
            continue;
        };
        let archs = match &one["arch"] {
            Value::String(arch) => vec![arch.clone()],
            Value::Array(archs) => {
                let archs = archs.iter().filter_map(Value::as_str);
                archs.map(str::to_owned).collect()
            }
            _ => Vec::new(),
        };
        for (region, prices) in one["pricing"].as_object().into_iter().flatten() {
            let Some(price) = micros(&prices["linux"]["ondemand"]) else {
                continue;
            };
            let said = Said {
                price,
                cpus: one["vCPU"].as_u64(),
                // In GiB, and some types have a part of one.
                memory_mib: micros(&one["memory"])
                    .and_then(|its| u64::try_from(its * 1024 / 1_000_000).ok()),
                gpus: one["GPU"].as_u64(),
                archs: archs.clone(),
            };
            all.insert((name.to_owned(), region.clone()), said);
        }
    }
    all
}

/// The middle one, which a few wrong prices do not move.
fn middle(mut all: Vec<i128>) -> i128 {
    all.sort_unstable();
    all.get(all.len() / 2).copied().unwrap_or(0)
}

fn dollars(micros: i128) -> String {
    let sign = if micros < 0 { "-" } else { "" };
    let micros = micros.unsigned_abs();
    format!("{sign}${}.{:06}", micros / 1_000_000, micros % 1_000_000)
}

/// Every difference as a line, after one line for each region that says what anyrig adds there. Its price holds the
/// disk and the address too, and both cost the same for every type of a region.
pub(crate) fn compare(ours: &All, theirs: &All) -> (Vec<String>, Vec<String>) {
    let both = || {
        ours.iter()
            .filter_map(|(key, our)| Some((key, our, theirs.get(key)?)))
    };
    let mut added: BTreeMap<&str, Vec<i128>> = BTreeMap::new();
    for ((_, region), our, their) in both() {
        added
            .entry(region)
            .or_default()
            .push(our.price - their.price);
    }
    let added: BTreeMap<_, _> = added
        .into_iter()
        .map(|(region, all)| (region, middle(all)))
        .collect();
    let mut off = Vec::new();
    for ((name, region), our, their) in both() {
        let price = our.price - added[region.as_str()];
        if (price - their.price).abs() * 1000 > their.price * MAY_BE_OFF {
            let (our, their) = (dollars(price), dollars(their.price));
            off.push(format!(
                "{name}, {region}: the price is {our} here and {their} there"
            ));
        }
        // What one of the two does not say is no difference.
        let facts = [
            ("CPUs", our.cpus, their.cpus),
            ("MiB of memory", our.memory_mib, their.memory_mib),
            ("GPUs", our.gpus, their.gpus),
        ];
        for (what, our, their) in facts {
            if let (Some(our), Some(their)) = (our, their)
                && our != their
            {
                off.push(format!(
                    "{name}, {region}: {our} {what} here and {their} there"
                ));
            }
        }
        if let Some(arch) = our.archs.first()
            && !their.archs.is_empty()
            && !their.archs.contains(arch)
        {
            let their = their.archs.join(" or ");
            off.push(format!(
                "{name}, {region}: built as {arch} here and {their} there"
            ));
        }
    }
    let added = added.into_iter().map(|(region, its)| {
        format!(
            "{region}: anyrig adds {} for the disk and the address",
            dollars(its)
        )
    });
    (added.collect(), off)
}

fn read(path: &str) -> Result<Value, String> {
    let bytes = fs::read(path).map_err(|e| format!("{path} cannot be read: {e}"))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("{path} is no JSON: {e}"))
}

fn run() -> Result<usize, String> {
    let paths: Vec<_> = env::args().skip(1).collect();
    let [listing, instances] = paths.as_slice() else {
        return Err("Give two files: <listing.json> <instances.json>".to_owned());
    };
    let (ours, theirs) = (ours(&read(listing)?), theirs(&read(instances)?));
    let shared = ours.keys().filter(|key| theirs.contains_key(*key)).count();
    if shared == 0 {
        return Err(
            "The two files have no type in the same region, so nothing was compared".to_owned(),
        );
    }
    let (added, off) = compare(&ours, &theirs);
    for line in added.iter().chain(&off) {
        println!("{line}");
    }
    println!(
        "{shared} types were compared, and {} lines differ",
        off.len()
    );
    Ok(off.len())
}

#[allow(
    dead_code,
    reason = "the test takes in this file for its comparison and never calls this"
)]
fn main() -> ExitCode {
    match run() {
        Ok(0) => ExitCode::SUCCESS,
        Ok(_) => ExitCode::FAILURE,
        Err(why) => {
            eprintln!("{why}");
            ExitCode::FAILURE
        }
    }
}
