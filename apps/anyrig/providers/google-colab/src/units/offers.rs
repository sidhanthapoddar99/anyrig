//! The types that this account may ask for. Google says which ones, and neither their price nor whether one is
//! free right now.

use anyrig_provider_contract::{Failure, FailureKind, More, Offer};
use anyrig_types::{server::Capacity, specs::Specs};
use serde_json::Value;

use crate::{
    google::call::Caller,
    google::refused::{Refused, unreadable},
    google::runtime::Spec,
    units::uses::Use,
};

/// Colab lets nobody choose a place, so all of it is one.
const REGION: &str = "colab";

pub(crate) fn in_colab(region: &str) -> Result<(), Failure> {
    if region == REGION {
        return Ok(());
    }
    let why = format!("Google Colab has no region {region:?}");
    Err(Failure::new(FailureKind::WrongRegion, why)
        .with_fix(format!("Name the region {REGION}, which is all of Colab")))
}

/// The plan of the account, by Google.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Tier {
    Free,
    Pro,
    ProPlus,
    /// A word that Google did not have when this was written.
    Other(String),
}

impl Tier {
    fn read(word: &str) -> Self {
        match word {
            "SUBSCRIPTION_TIER_FREE" => Self::Free,
            "SUBSCRIPTION_TIER_PRO" => Self::Pro,
            "SUBSCRIPTION_TIER_PRO_PLUS" => Self::ProPlus,
            other => Self::Other(other.to_owned()),
        }
    }

    pub(crate) fn word(&self) -> &str {
        match self {
            Self::Free => "free",
            Self::Pro => "Pro",
            Self::ProPlus => "Pro+",
            Self::Other(word) => word,
        }
    }
}

/// One entry of Google's list.
pub(crate) struct Entry {
    pub(crate) spec: Spec,
    pub(crate) is_eligible: bool,
}

/// Something that the account may ask for, by its name in anyrig.
#[derive(Clone, Debug)]
pub(crate) struct Choice {
    pub(crate) name: String,
    pub(crate) spec: Spec,
}

impl Caller {
    pub(crate) async fn tier(&self) -> Result<Tier, Refused> {
        let call = "getSubscription";
        let said = self.read(call, "/v1beta/subscription").await?;
        let tier = said.get("tier").and_then(Value::as_str);
        let tier = tier.ok_or_else(|| unreadable(call, "it names no plan"))?;
        Ok(Tier::read(tier))
    }

    /// Google's whole list, also what this account may not ask for.
    pub(crate) async fn specs(&self) -> Result<Vec<Entry>, Refused> {
        let call = "runtimespecs.list";
        let all = self
            .all(call, "/v1beta/runtimespecs", "runtimeSpecs")
            .await?;
        let entry = |said: &Value| {
            let spec = said.get("key").and_then(Spec::read);
            Ok(Entry {
                spec: spec.ok_or_else(|| unreadable(call, "it has an entry without a machine"))?,
                // Google leaves a no out.
                is_eligible: said.get("eligible").and_then(Value::as_bool) == Some(true),
            })
        };
        all.iter().map(entry).collect()
    }

    pub(crate) async fn offers(&self) -> Result<Vec<Offer>, Refused> {
        let entries = self.specs().await?;
        let now = self.clock.now();
        let offer = |choice: Choice| {
            // Without a known use nobody could set aside enough for it, so it is no offer.
            let one = Use::named(&choice.name)?;
            Some(Offer {
                server_type: choice.name,
                region: REGION.to_owned(),
                capacity: Capacity::OnDemand,
                price_per_hour: one.price_per_hour()?,
                specs: Specs {
                    // Google does not say what else the machine has.
                    gpus: Some(one.gpus()),
                    ..Specs::default()
                },
                as_of: now,
                more: More {
                    own_price: Some(one.units_per_hour()),
                    ..More::default()
                },
            })
        };
        Ok(choices(&entries).into_iter().filter_map(offer).collect())
    }
}

/// What the account may ask for, by the names that people type. A TPU is left out, because code for a GPU does
/// not run on one and anyrig cannot describe it yet.
pub(crate) fn choices(entries: &[Entry]) -> Vec<Choice> {
    let eligible = || entries.iter().filter(|entry| entry.is_eligible);
    let mut all = Vec::new();
    for entry in eligible() {
        let Some(card) = base(&entry.spec) else {
            continue;
        };
        let has_usual_size = |card: &str| {
            eligible().any(|one| !is_large(&one.spec) && base(&one.spec).as_deref() == Some(card))
        };
        let name = match is_large(&entry.spec) {
            false => card,
            // Some cards come only in a machine with more memory. That one is the usual size then.
            true if !has_usual_size(&card) && Use::named(&format!("{card}-highmem")).is_none() => {
                card
            }
            true => format!("{card}-highmem"),
        };
        all.push(Choice {
            name,
            spec: entry.spec.clone(),
        });
    }
    all
}

/// The name of the card, or `cpu`. `None` for what is neither.
fn base(spec: &Spec) -> Option<String> {
    match (spec.variant.as_str(), spec.card()) {
        ("VARIANT_GPU", Some(card)) => Some(card.to_ascii_lowercase()),
        ("VARIANT_CPU", None) => Some("cpu".to_owned()),
        _ => None,
    }
}

/// What of this type Colab can be out of: the card, or `cpu`. Both sizes of a machine hold the same one.
pub(crate) fn card_of(name: &str) -> &str {
    name.strip_suffix("-highmem").unwrap_or(name)
}

/// Whether it is the machine with more memory.
fn is_large(spec: &Spec) -> bool {
    let shape = spec.shape.as_deref().unwrap_or_default();
    // Google's exact word for it is sent back as it came, so only its sense has to be known here.
    shape.contains("HIGH") && shape.contains("MEM")
}

/// The name of a machine that is there already, as far as Google says what it is.
pub(crate) fn name_of(spec: &Spec) -> Option<String> {
    let card = base(spec)?;
    let large = format!("{card}-highmem");
    Some(if is_large(spec) && Use::named(&large).is_some() {
        large
    } else {
        card
    })
}

/// The refusal for a name that this account cannot start.
pub(crate) fn not_offered(name: &str, choices: &[Choice]) -> Failure {
    let known = choices.iter().any(|choice| choice.name == name);
    let why = if known {
        format!(
            "Nobody has said how many units an hour of {name} uses, so anyrig cannot set enough aside and does \
             not start it"
        )
    } else {
        format!("Google does not let this account ask for {name}")
    };
    let kind = if known {
        FailureKind::Unsupported
    } else {
        FailureKind::WrongRegion
    };
    let names: Vec<_> = choices
        .iter()
        .filter(|choice| Use::named(&choice.name).is_some())
        .map(|choice| choice.name.as_str())
        .collect();
    let fix = if names.is_empty() {
        "Look at your plan on https://colab.research.google.com/signup".to_owned()
    } else {
        format!("Choose one of {}", names.join(", "))
    };
    Failure::new(kind, why).with_fix(fix)
}

/// What else has another card with at least as much memory, the cheapest first. The other size of the same card is
/// none of them, because Colab is out of both. anyrig takes none by itself, because each try counts against the
/// account and has another price.
pub(crate) fn others(name: &str, choices: &[Choice]) -> Vec<&'static str> {
    let needed = Use::named(name).and_then(|one| one.card);
    let Some(needed) = needed else {
        return Vec::new();
    };
    let mut others: Vec<_> = choices
        .iter()
        .filter(|choice| card_of(&choice.name) != card_of(name))
        .filter_map(|choice| Use::named(&choice.name))
        .filter(|one| {
            one.card
                .is_some_and(|card| card.memory_gib >= needed.memory_gib)
        })
        .collect();
    others.sort_by_key(|one| one.thousandths_per_hour);
    others.into_iter().map(|one| one.name).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(variant: &str, card: Option<&str>, shape: &str, is_eligible: bool) -> Entry {
        Entry {
            spec: Spec {
                variant: variant.to_owned(),
                accelerator: card.map(str::to_owned),
                shape: Some(shape.to_owned()),
            },
            is_eligible,
        }
    }

    #[test]
    fn only_what_the_account_may_ask_for_has_a_name() {
        let gpu = "VARIANT_GPU";
        let entries = [
            entry("VARIANT_CPU", Some("NONE"), "SHAPE_STANDARD", true),
            entry(gpu, Some("T4"), "SHAPE_STANDARD", true),
            entry(gpu, Some("T4"), "SHAPE_HIGHMEM", true),
            // It comes in one size only.
            entry(gpu, Some("L4"), "SHAPE_HIGHMEM", true),
            entry(gpu, Some("A100"), "SHAPE_HIGHMEM", true),
            entry(gpu, Some("H100"), "SHAPE_STANDARD", false),
            entry(gpu, Some("B200"), "SHAPE_STANDARD", true),
            entry("VARIANT_TPU", Some("V6E1"), "SHAPE_STANDARD", true),
        ];
        let choices = choices(&entries);
        let names: Vec<_> = choices.iter().map(|choice| choice.name.as_str()).collect();
        assert_eq!(
            names,
            ["cpu", "t4", "t4-highmem", "l4", "a100-highmem", "b200"]
        );
        assert_eq!(others("t4", &choices), ["l4", "a100-highmem"]);
        assert!(others("a100", &choices).is_empty());
        assert!(others("h100", &choices).contains(&"a100-highmem"));
        assert_eq!(not_offered("b200", &choices).kind, FailureKind::Unsupported);
        assert_eq!(not_offered("h100", &choices).kind, FailureKind::WrongRegion);
    }
}
