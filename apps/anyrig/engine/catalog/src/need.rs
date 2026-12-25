//! What somebody needs of a server, and which types have it.

use std::str::FromStr;

use anyrig_types::{
    gpu,
    money::Usd,
    specs::{Arch, Specs},
    words::{count, is_unseen, price},
};

/// At least this much of everything that is named, for at most this price.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Need {
    pub cpus: Option<u32>,
    pub memory_mib: Option<u64>,
    pub gpus: Option<u32>,
    /// The name of a GPU, in any provider's way of writing it, or a part of a name that anyrig does not know.
    pub gpu_model: Option<String>,
    /// Of each GPU.
    pub gpu_memory_mib: Option<u64>,
    pub arch: Option<Arch>,
    /// The most that an hour may cost.
    pub price: Option<Usd>,
}

/// A need as most people write it.
pub const SHORT: &str = "cpus=8,mem=32G";
/// Everything that can stand in one, for a help text and for a refusal.
pub const HOW: &str = "cpus=32,mem=64G,gpu=1,gpu-model=A10G,gpu-mem=24G,arch=arm64,usd=2";

impl FromStr for Need {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let mut need = Self::default();
        for part in text
            .split(',')
            .map(str::trim)
            .filter(|part| !part.is_empty())
        {
            let (name, value) = part
                .split_once('=')
                .ok_or_else(|| format!("write it as {HOW}, or a part of that"))?;
            let (name, value) = (name.trim().to_ascii_lowercase(), value.trim());
            let is_new = match name.as_str() {
                "cpus" | "cpu" => need.cpus.replace(number(&name, value)?).is_none(),
                "mem" | "memory" => need.memory_mib.replace(memory(&name, value)?).is_none(),
                "gpu" | "gpus" => need.gpus.replace(number(&name, value)?).is_none(),
                "gpu-model" => need.gpu_model.replace(model(value)?).is_none(),
                "gpu-mem" => need.gpu_memory_mib.replace(memory(&name, value)?).is_none(),
                "arch" => {
                    let arch = Arch::named(value);
                    let arch = arch.ok_or("arch is x86_64 or arm64")?;
                    need.arch.replace(arch).is_none()
                }
                "usd" => {
                    let most = Usd::parse(value);
                    let most =
                        most.ok_or("usd is an amount of US dollars for an hour, such as 0.75")?;
                    need.price.replace(most).is_none()
                }
                _ => {
                    return Err(format!(
                        "there is no {name} to ask for. Write it as {HOW}, or a part of that"
                    ));
                }
            };
            if !is_new {
                return Err(format!("it names {name} twice"));
            }
        }
        if need == Self::default() {
            return Err(format!("it is empty. Write it as {HOW}, or a part of that"));
        }
        Ok(need)
    }
}

fn number(name: &str, value: &str) -> Result<u32, String> {
    let number = value.parse().ok().filter(|number| *number > 0);
    number.ok_or_else(|| format!("{name} is a whole number from 1"))
}

/// `64G`, `64GB` and `64GiB` are the same here, because providers mean the same with them.
fn memory(name: &str, value: &str) -> Result<u64, String> {
    let how = || format!("{name} is an amount of memory with its unit, such as 64G or 512M");
    let digits = value.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    let mib = match value[digits.len()..].to_ascii_lowercase().as_str() {
        "m" | "mb" | "mib" => 1,
        "g" | "gb" | "gib" => 1024,
        "t" | "tb" | "tib" => 1024 * 1024,
        _ => return Err(how()),
    };
    let amount = digits.trim_end().parse::<u64>().ok();
    let amount = amount.and_then(|amount| amount.checked_mul(mib));
    amount.filter(|mib| *mib > 0).ok_or_else(how)
}

/// Such as `2` or `0.75`, as [`Usd::parse`] reads it.
fn dollars(amount: Usd) -> String {
    let text = amount.to_string();
    let text = text.trim_start_matches('$').replace(',', "");
    text.strip_suffix(".00").unwrap_or(&text).to_owned()
}

/// Such as `64G`, or `1536M` where it is no whole number of them.
fn size(mib: u64) -> String {
    if mib.is_multiple_of(1024) {
        format!("{}G", mib / 1024)
    } else {
        format!("{mib}M")
    }
}

fn model(value: &str) -> Result<String, String> {
    if value.is_empty() || value.len() > 100 || value.chars().any(is_unseen) {
        return Err("gpu-model is the name of a GPU, such as A10G".to_owned());
    }
    Ok(gpu::name(value))
}

impl Need {
    /// The need in the words of a search. Words without a `=` are no need, but a part of a name.
    pub fn typed(text: &str) -> Option<Result<Self, String>> {
        text.contains('=').then(|| text.parse())
    }

    /// Whether a type with this price certainly has it all. What nobody knows of a type never fits a need, and that
    /// is also so of its price.
    pub fn fits(&self, specs: &Specs, hour: impl Into<Option<Usd>>) -> bool {
        fn has<T: PartialOrd>(need: Option<T>, its: Option<T>) -> bool {
            need.is_none_or(|need| its.is_some_and(|its| its >= need))
        }
        let gpus = specs.gpus.as_ref();
        // A model or a memory only means something with at least one GPU.
        let wants_gpu = self.gpu_model.is_some() || self.gpu_memory_mib.is_some();
        let count = self.gpus.or(wants_gpu.then_some(1));
        let has_model = self.gpu_model.as_ref().is_none_or(|need| {
            let its = gpus.and_then(|gpus| gpus.model.as_ref());
            its.is_some_and(|its| gpu::is_meant(need, its))
        });
        has(self.cpus, specs.cpus)
            && has(self.memory_mib, specs.memory_mib)
            && has(count, gpus.map(|gpus| gpus.count))
            && has(self.gpu_memory_mib, gpus.and_then(|gpus| gpus.memory_mib))
            && has_model
            && self.arch.is_none_or(|need| specs.arch == Some(need))
            && self
                .price
                .is_none_or(|most| hour.into().is_some_and(|hour| hour <= most))
    }

    /// The need as a person writes it, to stand in a command.
    pub fn written(&self) -> String {
        let parts = [
            self.cpus.map(|its| format!("cpus={its}")),
            self.memory_mib.map(|its| format!("mem={}", size(its))),
            self.gpus.map(|its| format!("gpu={its}")),
            self.gpu_model
                .as_ref()
                .map(|its| format!("gpu-model={its}")),
            self.gpu_memory_mib
                .map(|its| format!("gpu-mem={}", size(its))),
            self.arch.map(|its| format!("arch={}", its.word())),
            self.price.map(|its| format!("usd={}", dollars(its))),
        ];
        parts.into_iter().flatten().collect::<Vec<_>>().join(",")
    }

    /// Such as "at least 32 CPUs, 64 GiB, arm64, at most $2.00/h".
    pub fn text(&self) -> String {
        let memory = |mib: Option<u64>| {
            let specs = Specs {
                memory_mib: mib,
                ..Specs::default()
            };
            mib.map(|_| specs.memory_text())
        };
        let least = [
            self.cpus.map(|cpus| format!("{cpus} CPUs")),
            memory(self.memory_mib),
            self.gpus.map(|gpus| count(gpus as usize, "GPU")),
            self.gpu_model
                .as_ref()
                .map(|model| format!("a GPU called {model}")),
            memory(self.gpu_memory_mib).map(|memory| format!("{memory} on each GPU")),
        ];
        let least: Vec<_> = least.into_iter().flatten().collect();
        let mut parts = Vec::new();
        if !least.is_empty() {
            parts.push(format!("at least {}", least.join(", ")));
        }
        parts.extend(self.arch.map(|arch| arch.word().to_owned()));
        parts.extend(self.price.map(|most| format!("at most {}", price(most))));
        parts.join(", ")
    }
}

#[cfg(test)]
mod tests {
    use anyrig_types::specs::Gpus;

    use super::*;

    fn need(text: &str) -> Need {
        text.parse().expect(text)
    }

    fn whole() -> Specs {
        Specs {
            cpus: Some(32),
            memory_mib: Some(64 * 1024),
            gpus: Some(Gpus {
                count: 4,
                model: Some("A10G".to_owned()),
                memory_mib: Some(24 * 1024),
            }),
            arch: Some(Arch::X86),
        }
    }

    const HOUR: Usd = Usd::from_micros(2_000_000);

    #[test]
    fn a_type_fits_when_it_has_at_least_all_of_it() {
        for text in [
            "cpus=32",
            "cpus=32,mem=64G",
            "mem=64GiB, gpu=4",
            "gpu-model=NVIDIA a10g",
            "gpu-mem=24G",
            "arch=amd64",
            "usd=2",
            "CPUS=1,MEM=512M",
        ] {
            assert!(need(text).fits(&whole(), HOUR), "{text}");
        }
        for text in [
            "cpus=33",
            "mem=65G",
            "mem=1T",
            "gpu=5",
            "gpu-model=H100",
            // Another card, although one name begins like the other.
            "gpu-model=A10",
            "gpu-mem=25G",
            "arch=arm64",
            "usd=1.999999",
            "cpus=1,arch=arm64",
        ] {
            assert!(!need(text).fits(&whole(), HOUR), "{text}");
        }
        let none = Specs {
            gpus: Some(Gpus::NONE),
            ..whole()
        };
        for text in ["gpu=1", "gpu-model=A10G", "gpu-mem=1G"] {
            assert!(!need(text).fits(&none, HOUR), "{text}");
        }
    }

    #[test]
    fn what_nobody_knows_of_a_type_never_fits() {
        let unknown = Specs::default();
        for text in [
            "cpus=1",
            "mem=1M",
            "gpu=1",
            "gpu-model=A",
            "gpu-mem=1M",
            "arch=arm64",
        ] {
            assert!(!need(text).fits(&unknown, Usd::ZERO), "{text}");
        }
        let half = Specs {
            gpus: Some(Gpus {
                count: 1,
                model: None,
                memory_mib: None,
            }),
            ..whole()
        };
        assert!(need("gpu=1").fits(&half, HOUR));
        assert!(!need("gpu-model=A10G").fits(&half, HOUR));
        assert!(!need("gpu-mem=1M").fits(&half, HOUR));
        // The price is always known, and it says nothing about the rest.
        assert!(need("usd=1").fits(&unknown, Usd::ZERO));
    }

    #[test]
    fn what_could_be_a_mistake_is_refused() {
        for text in [
            "",
            " , ",
            "32",
            "cpus",
            "cpus=",
            "cpus=0",
            "cpus=-1",
            "cpus=1.5",
            "mem=64",
            "mem=G",
            "mem=0G",
            "mem=99999999999999999999G",
            "mem=18446744073709551615T",
            "gpu=0",
            "gpu-model=",
            "arch=mips",
            "usd=free",
            "disk=100G",
            "cpus=1,cpus=2",
            "cpus=1,cpu=2",
        ] {
            text.parse::<Need>().expect_err(text);
        }
        assert_eq!(need(HOW).written(), HOW);
        assert_eq!(
            need(HOW).text(),
            "at least 32 CPUs, 64 GiB, 1 GPU, a GPU called A10G, 24 GiB on each GPU, arm64, at most $2.00/h"
        );
    }
}
