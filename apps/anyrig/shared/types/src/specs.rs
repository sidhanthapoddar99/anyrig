//! What a type of server has, as its provider says it. What the provider did not say is nothing here, and
//! never a zero, because a search would take that for an answer.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const NOT_KNOWN: &str = "not known";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
pub enum Arch {
    #[serde(rename = "x86_64")]
    X86,
    #[serde(rename = "arm64")]
    Arm,
}

impl Arch {
    pub const fn word(self) -> &'static str {
        match self {
            Self::X86 => "x86_64",
            Self::Arm => "arm64",
        }
    }

    /// By any of its usual names.
    pub fn named(text: &str) -> Option<Self> {
        match text.to_ascii_lowercase().as_str() {
            "x86_64" | "x86-64" | "amd64" | "x86" => Some(Self::X86),
            "arm64" | "aarch64" | "arm" => Some(Self::Arm),
            _ => None,
        }
    }
}

/// The graphics processors of a type.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
pub struct Gpus {
    /// 0 when the provider says that it has none.
    pub count: u32,
    /// Such as `A10G`.
    pub model: Option<String>,
    /// The memory of each one.
    pub memory_mib: Option<u64>,
}

impl Gpus {
    pub const NONE: Self = Self {
        count: 0,
        model: None,
        memory_mib: None,
    };
}

/// Every field is nothing while nobody knows it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
pub struct Specs {
    pub cpus: Option<u32>,
    pub memory_mib: Option<u64>,
    pub gpus: Option<Gpus>,
    pub arch: Option<Arch>,
}

impl Specs {
    pub fn cpus_text(&self) -> String {
        known(self.cpus.map(|cpus| cpus.to_string()))
    }

    pub fn memory_text(&self) -> String {
        known(self.memory_mib.map(memory))
    }

    /// Such as `4 × A10G, 24 GiB each`.
    pub fn gpus_text(&self) -> String {
        known(self.gpus.as_ref().map(|gpus| {
            if gpus.count == 0 {
                return "none".to_owned();
            }
            let model = gpus.model.as_deref().unwrap_or("a model that is not known");
            let each = match gpus.memory_mib {
                Some(mib) if gpus.count > 1 => format!(", {} each", memory(mib)),
                Some(mib) => format!(", {}", memory(mib)),
                None => String::new(),
            };
            format!("{} × {}{each}", gpus.count, crate::words::clean(model))
        }))
    }

    pub fn arch_text(&self) -> String {
        known(self.arch.map(|arch| arch.word().to_owned()))
    }

    /// All of it in one line, such as `32 CPUs, 64 GiB, no GPU, x86_64`.
    pub fn text(&self) -> String {
        let gpus = match &self.gpus {
            Some(gpus) if gpus.count == 0 => "no GPU".to_owned(),
            Some(_) => self.gpus_text(),
            None => "GPU not known".to_owned(),
        };
        let word = |word: Option<String>, what: &str| match word {
            Some(word) => word,
            None => format!("{what} not known"),
        };
        [
            word(self.cpus.map(|cpus| format!("{cpus} CPUs")), "CPUs"),
            word(self.memory_mib.map(memory), "memory"),
            gpus,
            word(self.arch.map(|arch| arch.word().to_owned()), "architecture"),
        ]
        .join(", ")
    }
}

fn known(text: Option<String>) -> String {
    text.unwrap_or_else(|| NOT_KNOWN.to_owned())
}

/// Such as `64 GiB` or `0.5 GiB`. Providers sell memory in these, and call them GB as often as not.
fn memory(mib: u64) -> String {
    let hundredths = u128::from(mib) * 100 / 1024;
    let (whole, part) = (hundredths / 100, hundredths % 100);
    match part {
        0 => format!("{whole} GiB"),
        _ => format!("{} GiB", format!("{whole}.{part:02}").trim_end_matches('0')),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_not_known_is_said_and_never_a_zero() {
        let nothing = Specs::default();
        assert_eq!(nothing.gpus_text(), NOT_KNOWN);
        assert_eq!(
            nothing.text(),
            "CPUs not known, memory not known, GPU not known, architecture not known"
        );
        let specs = Specs {
            cpus: Some(4),
            memory_mib: Some(512),
            gpus: Some(Gpus::NONE),
            arch: Some(Arch::Arm),
        };
        assert_eq!(specs.text(), "4 CPUs, 0.5 GiB, no GPU, arm64");
        let gpus = |count, memory_mib| Specs {
            gpus: Some(Gpus {
                count,
                model: Some("A10G".to_owned()),
                memory_mib,
            }),
            ..Specs::default()
        };
        assert_eq!(gpus(4, Some(24_576)).gpus_text(), "4 × A10G, 24 GiB each");
        assert_eq!(gpus(1, None).gpus_text(), "1 × A10G");
    }
}
