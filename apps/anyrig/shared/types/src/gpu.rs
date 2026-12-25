//! One name for each model of a graphics processor, because every provider writes the same one differently.

/// The models by the name that anyrig gives them. Two that differ in speed or in memory type are two names here,
/// such as `RTX 3090` and `RTX 3090 TI`.
const MODELS: &[&str] = &[
    "A10",
    "A10G",
    "A16",
    "A30",
    "A40",
    "A100",
    "A800",
    "B200",
    "B300",
    "GH200",
    "GB200",
    "H20",
    "H100",
    "H200",
    "H800",
    "K80",
    "L4",
    "L40",
    "L40S",
    "M4000",
    "M60",
    "P4",
    "P40",
    "P100",
    "T4",
    "T4G",
    "V100",
    "V520",
    "MI25",
    "MI100",
    "MI210",
    "MI250",
    "MI250X",
    "MI300X",
    "MI325X",
    "MI350X",
    "MI355X",
    "H100 NVL",
    "H200 NVL",
    "GTX 1050 TI",
    "GTX 1060",
    "GTX 1070",
    "GTX 1070 TI",
    "GTX 1080",
    "GTX 1080 TI",
    "GTX 1650",
    "GTX 1660",
    "GTX 1660 SUPER",
    "GTX 1660 TI",
    "RTX 2060",
    "RTX 2060 SUPER",
    "RTX 2070",
    "RTX 2070 SUPER",
    "RTX 2080",
    "RTX 2080 SUPER",
    "RTX 2080 TI",
    "RTX 3050",
    "RTX 3060",
    "RTX 3060 TI",
    "RTX 3070",
    "RTX 3070 TI",
    "RTX 3080",
    "RTX 3080 TI",
    "RTX 3090",
    "RTX 3090 TI",
    "RTX 4060",
    "RTX 4060 TI",
    "RTX 4070",
    "RTX 4070 SUPER",
    "RTX 4070 TI",
    "RTX 4070 TI SUPER",
    "RTX 4080",
    "RTX 4080 SUPER",
    "RTX 4090",
    "RTX 4090 D",
    "RTX 5060",
    "RTX 5060 TI",
    "RTX 5070",
    "RTX 5070 TI",
    "RTX 5080",
    "RTX 5090",
    "RTX 4000",
    "RTX 5000",
    "RTX 6000",
    "RTX 8000",
    "RTX A2000",
    "RTX A4000",
    "RTX A4500",
    "RTX A5000",
    "RTX A6000",
    "RTX 2000 ADA",
    "RTX 4000 ADA",
    "RTX 4500 ADA",
    "RTX 5000 ADA",
    "RTX 5880 ADA",
    "RTX 6000 ADA",
    "RTX PRO 4000",
    "RTX PRO 4500",
    "RTX PRO 5000",
    "RTX PRO 6000",
    "TITAN RTX",
    "TITAN V",
    "TITAN XP",
];

/// Says who made it or how it is plugged in, and nothing about which model it is.
fn is_noise(token: &str) -> bool {
    matches!(
        token,
        "NVIDIA"
            | "AMD"
            | "TESLA"
            | "GEFORCE"
            | "RADEON"
            | "INSTINCT"
            | "GPU"
            | "PCI"
            | "PCIE"
            | "GEN"
            | "TENSOR"
            | "CORE"
    ) || ["SXM", "OAM", "PCIE"].iter().any(|form| {
        let rest = token.strip_prefix(form);
        rest.is_some_and(|rest| rest.chars().all(|c| c.is_ascii_digit()))
    }) || is_memory(token)
}

/// Such as `80GB`. The memory is a fact of its own beside the name.
fn is_memory(token: &str) -> bool {
    ["GIB", "GB", "G"].iter().any(|unit| {
        let amount = token.strip_suffix(unit);
        amount.is_some_and(|its| !its.is_empty() && its.chars().all(|c| c.is_ascii_digit()))
    })
}

/// The one name of this model, or nothing when nobody here knows it. It never picks the nearest one, because a
/// wrong name rents the wrong machine.
pub fn known(word: &str) -> Option<&'static str> {
    let word = word.to_ascii_uppercase();
    let tokens = word.split(|c: char| !c.is_ascii_alphanumeric());
    let mut parts: Vec<String> = Vec::new();
    for token in tokens.filter(|token| !token.is_empty() && !is_noise(token)) {
        // Some write `RTX4090`, `6000Ada` or `3090Ti` without a space.
        let (series, rest) = ["RTX", "GTX", "TITAN"]
            .iter()
            .find_map(|series| Some((Some(*series), token.strip_prefix(series)?)))
            .unwrap_or((None, token));
        parts.extend(series.map(ToOwned::to_owned));
        let digits = rest.trim_start_matches(|c: char| c.is_ascii_digit());
        let is_split = !digits.is_empty() && digits.len() < rest.len();
        if is_split && ["TI", "ADA", "SUPER", "D"].contains(&digits) {
            parts.push(rest[..rest.len() - digits.len()].to_owned());
            parts.push(digits.to_owned());
        } else if !rest.is_empty() {
            parts.push(rest.to_owned());
        }
    }
    let name = parts.join(" ");
    MODELS.iter().copied().find(|model| *model == name)
}

/// The one name of this model. A word that nobody here knows stays as it is.
pub fn name(word: &str) -> String {
    known(word).map_or_else(|| word.trim().to_owned(), ToOwned::to_owned)
}

/// Whether a type with this model has what somebody asks for. A name that is known means exactly that model, so
/// `A10` is no `A100`. Any other word has to stand in the model's name.
pub fn is_meant(asked: &str, its: &str) -> bool {
    match (known(asked), known(its)) {
        (Some(asked), Some(its)) => asked == its,
        _ => its.to_lowercase().contains(&asked.trim().to_lowercase()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_provider_means_the_same_model_with_its_own_word() {
        for (word, model) in [
            ("NVIDIA A100-SXM4-80GB", "A100"),
            ("a100", "A100"),
            ("nvidia-tesla-t4", "T4"),
            ("Tesla V100-SXM2-16GB", "V100"),
            ("rtx4090", "RTX 4090"),
            ("GeForce RTX 3090Ti", "RTX 3090 TI"),
            ("RTX 6000Ada", "RTX 6000 ADA"),
            ("H100 NVL", "H100 NVL"),
        ] {
            assert_eq!(name(word), model, "{word}");
        }
        // Nobody knows them, so nothing is made of them.
        for word in ["A100X", "Quantum 9", "RTX 4090 Laptop"] {
            assert_eq!(name(word), word);
        }
    }

    #[test]
    fn a_model_never_stands_for_another_one_that_begins_alike() {
        assert!(is_meant("a100", "NVIDIA A100-PCIE-40GB"));
        assert!(!is_meant("A10", "A100") && !is_meant("A10", "A10G"));
        assert!(!is_meant("RTX 3090", "RTX 3090 TI"));
        assert!(is_meant("laptop", "RTX 4090 Laptop"));
    }
}
