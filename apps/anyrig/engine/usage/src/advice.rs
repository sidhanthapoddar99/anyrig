//! Which machine would have done for a run, and what it would have saved. It is a sentence and nothing more: it
//! changes no default, no project file and no running server.

use anyrig_actions::need::Need;
use anyrig_provider_contract::Offer;
use anyrig_types::{money::Usd, specs::Specs, used::RunUse, words::price};
use jiff::Timestamp;
use schemars::JsonSchema;
use serde::Serialize;

use crate::fit::{Fit, Needs, Verdict, fit};

mod words;

use words::seconds;
pub(crate) use words::{cost_text, memory, tenths};

/// How many runs of one kind count. A single light one says little.
pub const RUNS: usize = 5;
/// A machine that saves less than this many hundredths is not worth another try.
const WORTH: u64 = 10;
const GIB: u64 = 1024;

/// What to take next time.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Advice {
    pub verdict: Verdict,
    /// All of it in words.
    pub text: String,
    /// What would be enough, as `anyrig types --need` and `anyrig up --need` take it. Nothing when nobody can
    /// tell, and nothing when the machine was right.
    pub need: Option<String>,
    /// The cheapest type that has it, in the same region and bought the same way. Nothing without a price list.
    pub offer: Option<Better>,
    /// What this run would have cost less, if it takes as long. Nothing for a larger machine, because nobody
    /// knows how much faster it is.
    pub saving: Option<Usd>,
    /// How many runs of the same command were taken together.
    pub runs: usize,
    /// When the provider said these prices.
    #[schemars(with = "Option<String>")]
    pub prices_as_of: Option<Timestamp>,
    /// What nobody saw, and why nobody can tell.
    pub not_known: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Better {
    pub server_type: String,
    pub price_per_hour: Usd,
    pub specs: Specs,
}

/// The advice for a run. `others` ran the same command in the same project, the newest first. Without `prices`
/// it says what would be enough and names no type.
pub fn advise(used: &RunUse, others: &[RunUse], prices: Option<&[Offer]>) -> Advice {
    let its = fit(used);
    let Some(mut needs) = its.needs else {
        return Advice {
            text: format!(
                "Nobody can tell which machine would do. {}",
                its.not_known.join(" ")
            ),
            ..Advice::of(&its)
        };
    };
    let others: Vec<_> = others
        .iter()
        .filter(|other| other.run != used.run && is_same_kind(used, other))
        .filter_map(|other| fit(other).needs)
        .take(RUNS - 1)
        .collect();
    for other in &others {
        needs.cpus = needs.cpus.max(other.cpus);
        needs.memory_mib = needs.memory_mib.max(other.memory_mib);
        needs.gpus = needs.gpus.max(other.gpus);
    }
    let mut advice = Advice {
        runs: others.len() + 1,
        ..Advice::of(&its)
    };
    // An earlier run of the same command may have needed all of it.
    if its.verdict == Verdict::Smaller && !is_half_enough(&needs, used) {
        advice.verdict = Verdict::Right;
    }
    let says = Says {
        used,
        its: &its,
        needs: &needs,
    };
    match advice.verdict {
        Verdict::Smaller => says.smaller(advice, prices),
        Verdict::Bigger => says.bigger(advice, prices),
        Verdict::Right | Verdict::CannotTell => {
            advice.text = format!("{} The machine was about right.", says.what_it_used());
            advice
        }
    }
}

/// Runs of the same command in the same project.
pub fn is_same_kind(one: &RunUse, other: &RunUse) -> bool {
    one.project == other.project && one.command == other.command
}

fn is_half_enough(needs: &Needs, used: &RunUse) -> bool {
    let machine = &used.machine;
    let gpus = used.gpus.unwrap_or_default();
    machine.cpus.is_some_and(|has| needs.cpus * 2 <= has)
        || machine
            .memory_mib
            .is_some_and(|has| needs.memory_mib * 2 <= has)
        || (gpus > 0 && needs.gpus * 2 <= gpus)
}

impl Advice {
    fn of(fit: &Fit) -> Self {
        Self {
            verdict: fit.verdict,
            text: String::new(),
            need: None,
            offer: None,
            saving: None,
            runs: 1,
            prices_as_of: None,
            not_known: fit.not_known.clone(),
        }
    }
}

/// What the sentence is made of.
struct Says<'a> {
    used: &'a RunUse,
    its: &'a Fit,
    needs: &'a Needs,
}

/// What the price list says.
enum Found {
    Type(Better),
    /// The run's own type is not in it, so nobody can say for which processor its program was built.
    OwnIsMissing,
    /// None has it, or none is worth it.
    None,
}

impl Says<'_> {
    fn smaller(&self, mut advice: Advice, prices: Option<&[Offer]>) -> Advice {
        let used = self.used;
        advice.need = Some(self.needs.words());
        let began = format!("{}{}", self.what_it_used(), self.of_how_many(advice.runs));
        let Some(prices) = prices else {
            advice.text = format!("{began} {} would do.", self.enough());
            return advice;
        };
        advice.prices_as_of = prices.iter().map(|offer| offer.as_of).min();
        let is_worth = |hour: Usd| {
            let less = used.price_per_hour.less(hour).micros();
            u128::from(less) * 100 >= u128::from(used.price_per_hour.micros()) * u128::from(WORTH)
                && less > 0
        };
        let end = match self.cheapest(prices, is_worth) {
            Found::Type(better) => {
                let less = used.price_per_hour.less(better.price_per_hour);
                advice.saving = less.per_hour_for(seconds(used.seconds));
                let saved = advice.saving.map_or_else(String::new, |saving| {
                    format!(
                        " This run would have cost {} less, if it takes as long.",
                        anyrig_types::words::left(saving)
                    )
                });
                let end = format!(
                    "A {} at {} would do, instead of {}.{saved}",
                    better.server_type,
                    price(better.price_per_hour),
                    price(used.price_per_hour)
                );
                advice.offer = Some(better);
                end
            }
            Found::OwnIsMissing => format!(
                "{} would do. The price list has no {} any more, so no type can be named for certain.",
                self.enough(),
                used.server_type
            ),
            Found::None => format!(
                "{} would do, and no type in {} that is certain to have it costs a tenth less.",
                self.enough(),
                used.region
            ),
        };
        advice.text = format!("{began} {end}");
        advice
    }

    fn bigger(&self, mut advice: Advice, prices: Option<&[Offer]>) -> Advice {
        let used = self.used;
        advice.need = Some(self.needs.words());
        let mut text = Vec::new();
        if self.its.cpu_full {
            let full = used.cpu_full_seconds.unwrap_or_default();
            let share = full * 100 / used.seconds_seen.max(1);
            text.push(format!(
                "The CPU was full for {} percent of the time. A bigger machine may be faster.",
                share.min(100)
            ));
        }
        if self.its.memory_full {
            text.push(format!(
                "It used {} of {}. A little more, and it would have run out of memory.",
                memory(used.memory_peak_mib),
                memory(used.machine.memory_mib)
            ));
        }
        if let Some(prices) = prices {
            advice.prices_as_of = prices.iter().map(|offer| offer.as_of).min();
            if let Found::Type(better) = self.cheapest(prices, |_| true) {
                text.push(format!(
                    "The cheapest with {} is a {} at {}, instead of {}.",
                    self.enough(),
                    better.server_type,
                    price(better.price_per_hour),
                    price(used.price_per_hour)
                ));
                advice.offer = Some(better);
            }
        }
        advice.text = text.join(" ");
        advice
    }

    /// Among those in the same region, bought the same way, with the same kind of processor and the same GPUs.
    /// What nobody knows of a type never fits.
    fn cheapest(&self, prices: &[Offer], is_worth: impl Fn(Usd) -> bool) -> Found {
        let used = self.used;
        let is_there =
            |offer: &&Offer| offer.region == used.region && offer.capacity == used.capacity;
        let own = prices
            .iter()
            .filter(is_there)
            .find(|offer| offer.server_type == used.server_type);
        let Some(arch) = own.and_then(|own| own.specs.arch) else {
            return Found::OwnIsMissing;
        };
        let model = own
            .and_then(|own| own.specs.gpus.as_ref())
            .and_then(|gpus| gpus.model.clone());
        if self.needs.gpus > 0 && model.is_none() {
            return Found::OwnIsMissing;
        }
        let each = used.machine.gpus.as_ref().and_then(|gpus| gpus.memory_mib);
        let need = Need {
            cpus: Some(self.needs.cpus),
            memory_mib: Some(self.needs.memory_mib),
            gpus: (self.needs.gpus > 0).then_some(self.needs.gpus),
            gpu_model: model.filter(|_| self.needs.gpus > 0),
            // The driver shows a little less than the provider names, so what was seen is never too much to ask.
            gpu_memory_mib: each.filter(|_| self.needs.gpus > 0),
            arch: Some(arch),
            price: None,
        };
        prices
            .iter()
            .filter(is_there)
            .filter(|offer| offer.server_type != used.server_type)
            .filter(|offer| need.fits(&offer.specs, offer.price_per_hour))
            .filter(|offer| is_worth(offer.price_per_hour))
            .min_by(|a, b| {
                let by_price = a.price_per_hour.cmp(&b.price_per_hour);
                by_price.then_with(|| a.server_type.cmp(&b.server_type))
            })
            .map_or(Found::None, |offer| {
                Found::Type(Better {
                    server_type: offer.server_type.clone(),
                    price_per_hour: offer.price_per_hour,
                    specs: offer.specs.clone(),
                })
            })
    }
}

#[cfg(test)]
mod tests;
