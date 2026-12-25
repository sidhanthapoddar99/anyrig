//! How an own server is: whether it answers, what it has, and what is free right now. It changes nothing there
//! and needs no root.

use anyrig_types::{
    cause::{Cause, Refusal},
    own::{Asked, Checked, Reach},
    specs::{Arch, Gpus, Specs},
    words::plain,
};
use jiff::Timestamp;

use crate::{Host, connection::GATE_FAILS, script};

const SCRIPT: &str = include_str!("check.sh");
/// A line that is longer says nothing that is asked here.
const LONGEST: usize = 200;
/// The most of an answer that is looked at. A whole one has some dozen lines.
const MOST: usize = 64 * 1024;
/// The tools that a copy and a run need. A Mac has no `setsid`, and there nothing needs it.
const TOOLS: [&str; 3] = ["tar", "git", "setsid"];

/// What came of a check.
#[derive(Clone, Debug)]
pub struct Checkup {
    pub asked: Asked,
    pub checked: Option<Checked>,
    /// Why it could not be asked.
    pub problem: Option<Refusal>,
}

impl Host<'_> {
    /// Asks an own server how it is. A server that does not answer is an answer too. Only what keeps anybody from
    /// asking, such as an entry that is wrong, is a refusal.
    pub async fn check(&self) -> Result<Checkup, Refusal> {
        self.end()?;
        let work = self.work_folder().unwrap_or_else(|| "~".to_owned());
        let place = script::place(work.as_ref());
        let body = format!("w={}\n{SCRIPT}", String::from_utf8_lossy(&place));
        let said = self.access().await?.step(&body).await;
        let at = self.clock.now();
        let checkup = |reach, checked, problem| Checkup {
            asked: Asked { at, reach },
            checked,
            problem,
        };
        Ok(match said {
            Ok(said) => checkup(Reach::Reachable, Some(read(&said.out, at)), None),
            Err(why) => {
                let reach = match why.cause {
                    // The one in between failed, so nobody has seen this one, its host key or its login.
                    _ if why.message.starts_with(GATE_FAILS) => Reach::NotReachable,
                    Cause::HostKey => Reach::AnotherHostKey,
                    // Nothing was asked, so nothing is known about the server.
                    Cause::NoSsh | Cause::Config | Cause::NotConfirmed | Cause::Home => {
                        return Err(why);
                    }
                    _ if why.message.contains("refused the login") => Reach::LoginRefused,
                    _ => Reach::NotReachable,
                };
                checkup(reach, None, Some(why))
            }
        })
    }
}

/// The facts of an answer, by their names.
struct Facts<'a>(Vec<(&'a str, &'a str)>);

impl<'a> Facts<'a> {
    fn of(said: &'a str) -> Self {
        let lines = said.lines().filter(|line| line.len() <= LONGEST);
        Self(lines.filter_map(|line| line.split_once('=')).collect())
    }

    fn all(&self, name: &str) -> impl Iterator<Item = &'a str> {
        self.0
            .iter()
            .filter(move |(its, _)| *its == name)
            .map(|(_, fact)| fact.trim())
    }

    /// The one fact with this name. One that stands there twice is not known, because nobody can tell which of
    /// them is right.
    fn one(&self, name: &str) -> Option<&'a str> {
        let mut all = self.all(name);
        let first = all.next().filter(|fact| !fact.is_empty());
        first.filter(|_| all.next().is_none())
    }

    fn number(&self, name: &str) -> Option<u64> {
        self.one(name)?.parse().ok()
    }
}

/// Reads what the script printed. What it does not say stays unknown, and is never a zero.
fn read(said: &[u8], at: Timestamp) -> Checked {
    let text = String::from_utf8_lossy(&said[..said.len().min(MOST)]).into_owned();
    let facts = Facts::of(&text);
    let is_mac = facts.one("kernel") == Some("Darwin");
    let memory = facts.number("memory_kib").map(|kib| kib / 1024);
    let memory = memory.or_else(|| {
        facts
            .number("memory_bytes")
            .map(|bytes| bytes / 1024 / 1024)
    });
    let system = facts.one("system").or_else(|| facts.one("kernel"));
    let system = system.map(plain).filter(|system| !system.trim().is_empty());
    // Only an answer that came to its end says that a tool is not there.
    let tools_missing = facts.one("end").map(|_| {
        let there: Vec<_> = facts.all("tool").collect();
        TOOLS
            .iter()
            .filter(|tool| !there.contains(tool) && !(is_mac && **tool == "setsid"))
            .map(|tool| (*tool).to_owned())
            .collect()
    });
    let clock = facts
        .one("clock")
        .and_then(|clock| clock.parse::<i64>().ok());
    Checked {
        at,
        system,
        specs: Specs {
            cpus: facts
                .number("cpus")
                .and_then(|cpus| u32::try_from(cpus).ok())
                .filter(|cpus| *cpus > 0),
            memory_mib: memory.filter(|mib| *mib > 0),
            gpus: if is_mac { None } else { gpus(&facts) },
            arch: facts.one("arch").and_then(Arch::named),
        },
        free_memory_mib: facts.number("free_memory_kib").map(|kib| kib / 1024),
        free_disk_mib: facts.number("free_disk_kib").map(|kib| kib / 1024),
        load_percent: facts.one("load").and_then(hundredths),
        tools_missing,
        clock_off_seconds: clock.and_then(|clock| clock.checked_sub(at.as_second())),
    }
}

/// Such as `0.35` in hundredths. A Mac may write a comma.
fn hundredths(text: &str) -> Option<u64> {
    let text = text.replace(',', ".");
    let (whole, part) = text.split_once('.').unwrap_or((&text, "0"));
    if part.is_empty() || !part.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let part: u64 = format!("{part:0<2}").get(..2)?.parse().ok()?;
    let whole: u64 = whole.parse().ok()?;
    whole.checked_mul(100)?.checked_add(part)
}

/// The cards. A machine that holds one and does not say which has cards that nobody knows.
fn gpus(facts: &Facts<'_>) -> Option<Gpus> {
    let lines: Vec<_> = facts.all("gpu").collect();
    match facts.one("gpus")? {
        "none" if lines.is_empty() => return Some(Gpus::NONE),
        "asked" if !lines.is_empty() => {}
        // The program is there and names no card, as when its driver does not run.
        _ => return None,
    }
    let read = |line: &&str| {
        let (model, memory) = line.rsplit_once(',')?;
        // Without a driver the program prints a sentence, and that is no card.
        let memory = match memory.trim() {
            "[N/A]" | "[Not Supported]" => None,
            number => Some(number.parse::<u64>().ok()?),
        };
        Some((plain(model.trim()), memory))
    };
    let cards: Option<Vec<_>> = lines.iter().map(read).collect();
    let cards = cards?;
    let (first, _) = cards.first()?;
    // `nvidia-smi` prints the memory in MiB. Of several cards the smallest one counts, because work that fits it
    // fits all.
    let memory: Option<Vec<_>> = cards.iter().map(|(_, memory)| *memory).collect();
    Some(Gpus {
        count: u32::try_from(cards.len()).ok()?,
        model: Some(first.clone())
            .filter(|first| !first.is_empty() && cards.iter().all(|(model, _)| model == first)),
        memory_mib: memory.and_then(|all| all.into_iter().min()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(said: &str) -> Checked {
        read(said.as_bytes(), Timestamp::UNIX_EPOCH)
    }

    #[test]
    fn what_a_server_does_not_say_for_sure_is_not_known() {
        let all = "kernel=Linux\nsystem=Ubuntu 24.04\narch=x86_64\ncpus=8\nmemory_kib=33554432\ngpus=none\nload=0.35\ntool=tar\nend=yes\n";
        let checked = of(all);
        assert_eq!(checked.specs.text(), "8 CPUs, 32 GiB, no GPU, x86_64");
        assert_eq!(checked.load_percent, Some(35));
        assert_eq!(
            checked.tools_missing,
            Some(vec!["git".to_owned(), "setsid".to_owned()])
        );
        assert_eq!(checked.free_disk_mib, None);
        let twice = of(&format!("{all}cpus=9\n"));
        assert_eq!(twice.specs.cpus, None, "nobody can tell which is right");
        let long = of(&format!("cpus=8\nsystem={}\n", "x".repeat(10_000_000)));
        assert_eq!((long.specs.cpus, long.system), (Some(8), None));
        assert_eq!(
            of("system=\u{1b}[2Jx\n")
                .system
                .map(|its| its.contains('\u{1b}')),
            Some(false)
        );
    }

    #[test]
    fn a_card_is_counted_and_never_guessed() {
        let gpus = |said: &str| of(&format!("kernel=Linux\n{said}")).specs.gpus;
        let two = "gpu=NVIDIA A10G, 24564\ngpu=NVIDIA A10G, 23028\ngpus=asked\n";
        let known = gpus(two).expect("two cards");
        assert_eq!((known.count, known.memory_mib), (2, Some(23028)));
        assert_eq!(known.model.as_deref(), Some("NVIDIA A10G"));
        let mixed = gpus("gpu=A, 1\ngpu=B, [N/A]\ngpus=asked\n").expect("two cards");
        assert_eq!((mixed.model, mixed.memory_mib), (None, None));
        for unknown in [
            "",
            "gpus=asked\n",
            "gpu=A, 1\ngpus=none\n",
            "gpu=x\ngpus=asked\n",
        ] {
            assert_eq!(gpus(unknown), None, "{unknown:?}");
        }
    }
}
