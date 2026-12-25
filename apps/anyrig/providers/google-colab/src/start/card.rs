//! Whether a session has the machine that was asked for: by Google's words, and by the card's own program. Both are
//! asked before a start counts as finished, because another machine has another price.

use std::sync::Arc;

use anyrig_provider_contract::{Failure, FailureKind, link::Outcome};

use crate::{
    Colab,
    google::refused::{Refused, What, short},
    google::runtime::Spec,
    jupyter,
    units::offers::name_of,
    units::uses::{Card, Use},
};

/// It prints one line for each card, such as `Tesla T4, 15360 MiB`.
const ASK: &str = "import subprocess\n\
                   print(subprocess.run(['nvidia-smi', '--query-gpu=name,memory.total', '--format=csv,noheader'], \
                   capture_output=True, text=True, timeout=60).stdout, flush=True)\n";
/// More than any answer needs. The rest is thrown away, because the session decides how much it sends.
const MOST: usize = 4096;

/// Whether a session has the machine that was asked for, by what Google says of it.
pub(crate) enum Fit {
    Right,
    /// Google does not say it, and the card can.
    AskTheCard,
    /// Another one, or one that nobody can tell from a dearer one.
    Another(String),
}

impl Fit {
    pub(crate) fn of(asked: &Spec, one: &Use, came: Option<&Spec>) -> Self {
        let another =
            |came: &str| Self::Another(format!("Google gave {came} and not {}", one.name));
        let Some(came) = came else {
            return match one.card {
                Some(_) => Self::AskTheCard,
                None => another("a machine that it does not name"),
            };
        };
        if asked.is_another(came) {
            let name = name_of(came);
            return another(&short(
                name.as_deref()
                    .unwrap_or("a machine that anyrig does not know"),
            ));
        }
        match one.card {
            Some(_) => Self::AskTheCard,
            // A machine without a card cannot be asked, and only its shape tells the two sizes apart.
            None if asked.shape != came.shape => {
                another("a machine of a size that it does not name")
            }
            None => Self::Right,
        }
    }
}

impl Colab {
    /// Takes the pending mark off once the machine is the one that was asked for. A session can come here without
    /// the answer to its start, so Google is asked again what it is, and after that the card itself. The text of the
    /// refusal says what is in the session, and whoever started it ends it then.
    pub(crate) async fn finish_start(&self, id: &str) -> Result<(), Failure> {
        let Some(started) = self.caller.notes.start(id)? else {
            // It was finished before.
            return Ok(());
        };
        let asked = Use::named(&started.server_type).ok_or_else(|| {
            let why = format!(
                "Session {id} was started as {}, which anyrig does not know",
                short(&started.server_type)
            );
            Failure::new(FailureKind::Unsupported, why)
        })?;
        let runtime = self.caller.runtime(id).await?.ok_or_else(|| {
            let why = format!("Google does not show session {id}, so nobody knows its machine");
            Failure::new(FailureKind::NoAnswer, why)
        })?;
        let checked = match (
            Fit::of(&started.spec, asked, runtime.spec.as_ref()),
            asked.card,
        ) {
            (Fit::Another(why), _) => Err(not_it(why)),
            (Fit::AskTheCard, Some(card)) => self.has_card(id, asked, card).await,
            _ => Ok(()),
        };
        match checked {
            Ok(()) => self.caller.notes.forget_start(id),
            Err(failure) if failure.kind == FailureKind::NoCapacity => {
                // It counts as a refusal of this card, so that the next start does not follow at once.
                let refused = Refused {
                    failure,
                    what: What::NotNow,
                };
                Err(match self.caller.owner().await {
                    Ok(owner) => self.caller.learn(&owner, asked.name, refused).await,
                    Err(_) => refused.failure,
                })
            }
            Err(failure) => Err(failure),
        }
    }

    async fn has_card(&self, id: &str, asked: &Use, card: Card) -> Result<(), Failure> {
        let mut said = Vec::new();
        let link = jupyter::link(self.doors(), id.to_owned(), self.place);
        let outcome = link
            .code(ASK, &mut |bytes| {
                let room = MOST.saturating_sub(said.len()).min(bytes.len());
                said.extend_from_slice(&bytes[..room]);
            })
            .await?;
        let no = |why: String| Err(not_it(why));
        match outcome {
            Outcome::Done => {}
            Outcome::Raised { name, text } => {
                return no(format!(
                    "The session could not say which card it has: {}: {}",
                    short(&name),
                    short(&text)
                ));
            }
            Outcome::Died => {
                return no("The session's Python ended while it was asked for its card".to_owned());
            }
        }
        let said = String::from_utf8_lossy(&said);
        if is_card(&said, asked, card) {
            return Ok(());
        }
        no(format!(
            "The session was asked for with {}, and its card says {:?}",
            asked.name,
            short(&said)
        ))
    }

    pub(crate) fn doors(&self) -> Arc<dyn jupyter::Doors> {
        self.entrances.clone()
    }
}

/// The refusal of a machine that is not the one that was asked for.
fn not_it(why: String) -> Failure {
    Failure::new(FailureKind::NoCapacity, why).with_fix(
        "Try again in 10 minutes, or choose another card yourself. anyrig takes no other one by itself",
    )
}

/// Whether this is the one line of the right card. Only the two sizes of the A100 are told apart by their
/// memory, because a card shows a little less than its maker says.
fn is_card(said: &str, asked: &Use, card: Card) -> bool {
    let mut lines = said.lines().filter(|line| !line.trim().is_empty());
    let (Some(line), None) = (lines.next(), lines.next()) else {
        return false;
    };
    let Some((name, memory)) = line.rsplit_once(',') else {
        return false;
    };
    if !has_word(name, card.model) {
        return false;
    }
    if !asked.name.starts_with("a100") {
        return true;
    }
    let memory = memory.trim().strip_suffix("MiB");
    let memory = memory.and_then(|memory| memory.trim().parse::<u64>().ok());
    let whole = card.memory_mib();
    memory.is_some_and(|memory| memory.abs_diff(whole) <= whole / 10)
}

/// Whether the name holds this model as a word of its own, so that an `L40` is no `L4`.
fn has_word(name: &str, model: &str) -> bool {
    name.match_indices(model).any(|(at, _)| {
        let is_edge = |next: Option<char>| next.is_none_or(|next| !next.is_ascii_alphanumeric());
        is_edge(name[..at].chars().next_back()) && is_edge(name[at + model.len()..].chars().next())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(variant: &str, card: Option<&str>, shape: Option<&str>) -> Spec {
        Spec {
            variant: variant.to_owned(),
            accelerator: card.map(str::to_owned),
            shape: shape.map(str::to_owned),
        }
    }

    #[test]
    fn a_machine_that_nobody_can_name_is_not_the_right_one() {
        let one = |name: &str| Use::named(name).expect("a type");
        let cpu = spec("VARIANT_CPU", Some("NONE"), Some("SHAPE_STANDARD"));
        let is_right = |came: Option<&Spec>| matches!(Fit::of(&cpu, one("cpu"), came), Fit::Right);
        assert!(is_right(Some(&cpu)));
        assert!(!is_right(None));
        assert!(!is_right(Some(&spec(
            "VARIANT_CPU",
            Some("NONE"),
            Some("SHAPE_HIGHMEM")
        ))));
        assert!(!is_right(Some(&spec("VARIANT_CPU", None, None))));
        assert!(!is_right(Some(&spec("VARIANT_GPU", Some("T4"), None))));
    }

    #[test]
    fn a_card_that_google_does_not_name_is_asked_itself() {
        let l4 = spec("VARIANT_GPU", Some("L4"), Some("SHAPE_STANDARD"));
        let one = Use::named("l4").expect("a type");
        let fit = |came: Option<&Spec>| Fit::of(&l4, one, came);
        assert!(matches!(fit(None), Fit::AskTheCard));
        assert!(matches!(fit(Some(&l4)), Fit::AskTheCard));
        let t4 = spec("VARIANT_GPU", Some("T4"), Some("SHAPE_STANDARD"));
        assert!(matches!(fit(Some(&t4)), Fit::Another(_)));
    }

    #[test]
    fn a_card_is_known_by_its_own_name() {
        let fits = |name: &str, said: &str| {
            let one = Use::named(name).expect("a type");
            is_card(said, one, one.card.expect("a card"))
        };
        assert!(fits("t4", "Tesla T4, 15360 MiB\n\n"));
        assert!(fits("l4", "NVIDIA L4, 23034 MiB\n"));
        assert!(fits(
            "g4",
            "NVIDIA RTX PRO 6000 Blackwell Server Edition, 97887 MiB"
        ));
        assert!(fits("a100", "NVIDIA A100-SXM4-40GB, 40960 MiB"));
        assert!(fits("a100-highmem", "NVIDIA A100-SXM4-80GB, 81920 MiB"));
        assert!(!fits("a100-highmem", "NVIDIA A100-SXM4-40GB, 40960 MiB"));
        assert!(!fits("l4", "Tesla T4, 15360 MiB"));
        assert!(!fits("l4", "NVIDIA L40S, 46068 MiB"));
        assert!(!fits("t4", ""));
        assert!(!fits("t4", "Tesla T4, 15360 MiB\nTesla T4, 15360 MiB"));
    }
}
