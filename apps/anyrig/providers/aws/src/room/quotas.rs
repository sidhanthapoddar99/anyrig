//! How many CPUs the account may have at once, for each class of types, and how many run now. The quotas count the
//! whole account, so whatever runs there is counted, whoever started it.

use std::collections::BTreeMap;

use anyrig_provider_contract::Quota;
use anyrig_types::{server::Capacity, specs::Specs};
use roxmltree::Node;
use serde_json::{Value, json};

use crate::{
    call::{Caller, filters, known},
    refused::{Refused, unreadable},
    server::servers,
    xml,
};

const TARGET: &str = "ServiceQuotasV20190624.ListServiceQuotas";
const RIGHT: &str = "servicequotas:ListServiceQuotas";
const PAGES: usize = 50;

/// How the names of all quotas for running servers begin.
const ON_DEMAND: &str = "Running On-Demand ";
const SPOT: &str = "All ";

/// A class of types that share a quota: how the names of its quotas begin, on demand and as Spot, and the families in
/// it. The quotas are found by their names, because AWS writes the codes of only a few of them down.
struct Class {
    on_demand: &'static str,
    spot: Option<&'static str>,
    families: &'static [&'static str],
}

const CLASSES: [Class; 9] = [
    Class {
        on_demand: "Running On-Demand Standard (",
        spot: Some("All Standard ("),
        families: &["a", "c", "d", "h", "i", "m", "r", "t", "z"],
    },
    Class {
        on_demand: "Running On-Demand G and VT",
        spot: Some("All G and VT Spot"),
        families: &["g", "vt"],
    },
    Class {
        on_demand: "Running On-Demand P ",
        // Spot has several, each for some generations: "All P5 Spot…" and "All P4, P3 and P2 Spot…".
        spot: Some("All P"),
        families: &["p"],
    },
    Class {
        on_demand: "Running On-Demand DL ",
        spot: Some("All DL Spot"),
        families: &["dl"],
    },
    Class {
        on_demand: "Running On-Demand F ",
        spot: Some("All F Spot"),
        families: &["f"],
    },
    Class {
        on_demand: "Running On-Demand HPC ",
        spot: None,
        families: &["hpc"],
    },
    Class {
        on_demand: "Running On-Demand Inf ",
        spot: Some("All Inf Spot"),
        families: &["inf"],
    },
    Class {
        on_demand: "Running On-Demand Trn ",
        spot: Some("All Trn Spot"),
        families: &["trn"],
    },
    Class {
        on_demand: "Running On-Demand X ",
        spot: Some("All X Spot"),
        families: &["x"],
    },
];

/// The class of a type, by the letters before its first digit. `None` for a family of which nobody checked where it
/// counts, such as `mac` or `im`.
fn class_of(server_type: &str) -> Option<usize> {
    let end = server_type.find(|c: char| c.is_ascii_digit())?;
    let family = &server_type[..end];
    CLASSES
        .iter()
        .position(|class| class.families.contains(&family))
}

/// The family and the first number of a type, such as `p4` of `p4d.24xlarge`.
fn generation(server_type: &str) -> &str {
    let letters = server_type.find(|c: char| c.is_ascii_digit());
    let number = &server_type[letters.unwrap_or(server_type.len())..];
    let rest = number.trim_start_matches(|c: char| c.is_ascii_digit());
    &server_type[..server_type.len() - rest.len()]
}

/// What a quota with a certain name counts.
#[derive(Debug, PartialEq, Eq)]
struct Counted {
    capacity: Capacity,
    /// `None` for one that nobody here knows. It is shown all the same, because a limit that is left out looks like none.
    class: Option<usize>,
    /// Only these of the class, such as `p4`. Empty when it counts all of them.
    generations: Vec<String>,
}

impl Counted {
    /// `None` for a quota of something else than running servers, such as addresses.
    fn by(name: &str) -> Option<Self> {
        let spot = name.split_once(" Spot ").map(|(types, _)| types);
        let capacity = if name.starts_with(ON_DEMAND) {
            Capacity::OnDemand
        } else if name.starts_with(SPOT) && spot.is_some() {
            Capacity::Spot
        } else {
            return None;
        };
        let class = CLASSES.iter().position(|class| match capacity {
            Capacity::OnDemand => name.starts_with(class.on_demand),
            Capacity::Spot => class.spot.is_some_and(|spot| name.starts_with(spot)),
        });
        let words = spot.unwrap_or_default().split([' ', ',']);
        let generations = words.filter(|word| word.contains(|c: char| c.is_ascii_digit()));
        Some(Self {
            capacity,
            class,
            generations: generations.map(str::to_ascii_lowercase).collect(),
        })
    }

    fn has(&self, server_type: &str) -> bool {
        let is_in = |own: &String| own == generation(server_type);
        self.class.is_some()
            && self.class == class_of(server_type)
            && (self.generations.is_empty() || self.generations.iter().any(is_in))
    }

    /// `None` when nobody knows what it counts.
    fn sum(&self, used: &BTreeMap<(String, bool), u64>) -> Option<u64> {
        self.class?;
        let is_spot = self.capacity == Capacity::Spot;
        let own = used
            .iter()
            .filter(|((name, its), _)| *its == is_spot && self.has(name));
        own.map(|(_, cpus)| *cpus).try_fold(0, u64::checked_add)
    }
}

struct Limit {
    name: String,
    code: String,
    most: u64,
}

/// The CPUs in use by type, on demand and as Spot. `None` when something runs that nobody can place, because a sum
/// would be too small then.
type Used = Option<BTreeMap<(String, bool), u64>>;

impl Caller {
    pub(crate) async fn quotas(&self, region: &str) -> Result<Vec<Quota>, Refused> {
        let region = known(region)?;
        let (limits, types) = tokio::try_join!(self.limits(region), self.types(region, None))?;
        let used = self.used(region, &types).await?;
        let mut quotas = Vec::new();
        for limit in limits {
            let Some(counted) = Counted::by(&limit.name) else {
                continue;
            };
            let own = types.keys().filter(|name| counted.has(name));
            let more = format!(
                "https://{region}.console.aws.amazon.com/servicequotas/home/services/ec2/quotas/{}",
                limit.code
            );
            quotas.push(Quota {
                name: limit.name,
                region: region.to_owned(),
                capacity: Some(counted.capacity),
                server_types: own.cloned().collect(),
                measure: "CPUs".to_owned(),
                most: limit.most,
                used: used.as_ref().and_then(|used| counted.sum(used)),
                more: Some(more),
            });
        }
        Ok(quotas)
    }

    async fn limits(&self, region: &str) -> Result<Vec<Limit>, Refused> {
        let mut asked = json!({ "ServiceCode": "ec2", "MaxResults": 100 });
        let mut all = Vec::new();
        for _ in 0..PAGES {
            let answer = self.json((region, "servicequotas"), TARGET, &asked).await?;
            let page = answer.get("Quotas").and_then(Value::as_array);
            for one in page.ok_or_else(|| unreadable(RIGHT, "it has no Quotas"))? {
                let limit =
                    limit(one).ok_or_else(|| unreadable(RIGHT, "a quota in it is broken"))?;
                all.push(limit);
            }
            let next = answer.get("NextToken").and_then(Value::as_str);
            let Some(next) = next.filter(|next| !next.is_empty()) else {
                return Ok(all);
            };
            asked["NextToken"] = json!(next);
        }
        Err(unreadable(RIGHT, "it never ends"))
    }

    /// Servers that begin or run, and places that the account holds and does not use, because AWS counts those too.
    async fn used(&self, region: &str, types: &BTreeMap<String, Specs>) -> Result<Used, Refused> {
        let running = filters(&[("instance-state-name", &["pending", "running"])]);
        let (running, held) = tokio::try_join!(
            self.all(region, "DescribeInstances", running, servers),
            self.free_places(region),
        )?;
        let mut used = BTreeMap::new();
        let mut add = |name: Option<&str>, is_spot: bool, cpus: Option<u64>| {
            let name = name.filter(|name| class_of(name).is_some())?;
            let sum = used.entry((name.to_owned(), is_spot)).or_insert(0_u64);
            *sum = sum.checked_add(cpus?)?;
            Some(())
        };
        let mut is_whole = true;
        for server in running {
            let name = server.server_type.as_deref();
            // A server in a place that the account holds counts once, and the free places alone are counted below.
            is_whole &= add(name, server.is_spot, server.cpus).is_some();
        }
        for (name, count) in held {
            let cpus = types.get(&name).and_then(|specs| specs.cpus);
            let cpus = cpus.and_then(|cpus| u64::from(cpus).checked_mul(count));
            is_whole &= add(Some(&name), false, cpus).is_some();
        }
        Ok(is_whole.then_some(used))
    }

    /// The type and the number of free places of each reservation.
    async fn free_places(&self, region: &str) -> Result<Vec<(String, u64)>, Refused> {
        let params = filters(&[("state", &["active"])]);
        let read = |root: Node<'_, '_>| {
            let mut all = Vec::new();
            for item in xml::items(root, "capacityReservationSet")? {
                let free = xml::needed(item, "availableInstanceCount")?;
                let free: u64 = free.parse().map_err(|_| format!("its count is {free}"))?;
                if free > 0 {
                    all.push((xml::needed(item, "instanceType")?.to_owned(), free));
                }
            }
            Ok(all)
        };
        let action = "DescribeCapacityReservations";
        self.all(region, action, params, read).await
    }
}

/// AWS writes a limit as a number with a part. Only its whole CPUs count.
fn limit(one: &Value) -> Option<Limit> {
    let word = |name: &str| one.get(name).and_then(Value::as_str).map(str::to_owned);
    let most = one.get("Value")?.as_f64()?;
    let is_number = most.is_finite() && (0.0..1e15).contains(&most);
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "it was checked just before, and a part of a CPU is none"
    )]
    let most = is_number.then_some(most as u64)?;
    Some(Limit {
        name: word("QuotaName")?,
        code: word("QuotaCode")?,
        most,
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn a_type_counts_only_where_it_is_known_to() {
        let place = |name| class_of(name).map(|class| CLASSES[class].on_demand);
        let standard = Some("Running On-Demand Standard (");
        for (name, class) in [
            ("t3.micro", standard),
            ("c7gn.large", standard),
            ("g5.xlarge", Some("Running On-Demand G and VT")),
            ("vt1.3xlarge", Some("Running On-Demand G and VT")),
            ("p5.48xlarge", Some("Running On-Demand P ")),
            ("inf2.xlarge", Some("Running On-Demand Inf ")),
            ("mac2.metal", None),
            ("u-6tb1.metal", None),
            ("im4gn.large", None),
            ("", None),
        ] {
            assert_eq!(place(name), class, "{name}");
        }
        let names: BTreeSet<_> = CLASSES.iter().flat_map(|class| class.families).collect();
        assert_eq!(names.len(), 18);
    }

    #[test]
    fn on_demand_and_spot_have_quotas_apart() {
        let standard = "Running On-Demand Standard (A, C, D, H, I, M, R, T, Z) instances";
        let spot = "All Standard (A, C, D, H, I, M, R, T, Z) Spot Instance Requests";
        for (name, capacity) in [(standard, Capacity::OnDemand), (spot, Capacity::Spot)] {
            let counted = Counted::by(name).expect("a quota for servers");
            assert_eq!((counted.capacity, counted.class), (capacity, Some(0)));
            assert!(counted.has("t3.micro") && !counted.has("p5.48xlarge"));
        }
        assert_eq!(Counted::by("EC2-VPC Elastic IPs"), None);
    }

    #[test]
    fn each_spot_quota_of_the_p_types_counts_its_own_generations() {
        let types = ["p3.2xlarge", "p4d.24xlarge", "p5.48xlarge", "p5en.48xlarge"];
        let used = types.map(|name| ((name.to_owned(), true), 10)).into();
        for (name, has) in [
            (
                "All P4, P3 and P2 Spot Instance Requests",
                [true, true, false, false],
            ),
            ("All P5 Spot Instance Requests", [false, false, true, true]),
            ("Running On-Demand P instances", [true; 4]),
        ] {
            let counted = Counted::by(name).expect("a quota for servers");
            assert_eq!(types.map(|one| counted.has(one)), has, "{name}");
            let is_spot = counted.capacity == Capacity::Spot;
            let sum = if is_spot { 20 } else { 0 };
            assert_eq!(counted.sum(&used), Some(sum), "{name}");
        }
    }

    #[test]
    fn a_quota_of_an_unknown_class_is_shown_without_a_guess() {
        let name = "Running On-Demand High Memory instances";
        let counted = Counted::by(name).expect("a quota for servers");
        assert!(!counted.has("u-6tb1.metal") && !counted.has("t3.micro"));
        assert_eq!(counted.sum(&BTreeMap::new()), None);
    }
}
