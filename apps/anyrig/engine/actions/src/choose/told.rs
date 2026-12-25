//! A choice as every face shows it.

use std::collections::BTreeMap;

use anyrig_catalog::choosing::{self, Candidate, Choice, Costs, Pick, Place};
use anyrig_types::{
    money::Usd,
    server::Capacity,
    words::{cost, plain, price},
};
use jiff::SignedDuration;
use schemars::JsonSchema;
use serde::Serialize;

use anyrig_config::Config;

use super::{Wish, gather::Found};
use crate::form::paid;

/// How many of those that were left out are named.
const NAMED: usize = 10;
/// Why nothing new is chosen.
const REQUEST_KEY: &str = "request-key";

/// The machine that a job should run on, and why.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Chosen {
    pub machine: Machine,
    /// What it should cost. Nothing when that cannot be told, such as for traffic without a known price.
    pub expected: Option<Usd>,
    /// The most that it can cost.
    pub most: Option<Usd>,
    /// All of it in one sentence.
    pub reason: String,
    /// `paid-already`, `credit-expires-first`, `credit`, `cheapest`, `only-one`, `named` or `request-key`.
    pub why: String,
    /// The provider's own ID of the credit that pays.
    pub paid_by: Option<String>,
    /// What the account pays for already and this gets, by the provider's own ID.
    pub paid_already: Option<String>,
    /// Whether the same machine on demand takes its place when it is a Spot server that is gone by the start.
    pub falls_back: bool,
    /// How to start it. Nothing for a server that the request key has already.
    pub command: Option<String>,
    pub next: Option<Alternative>,
    pub left_out: LeftOut,
    /// The person's own servers, which stand beside every choice. Nobody looked whether they are busy, and anyrig
    /// starts none of them.
    pub own_servers: Vec<OwnServer>,
    /// What is not in the numbers, or could not be found out.
    pub notes: Vec<String>,
    /// The time that it was chosen for.
    #[schemars(with = "String")]
    pub time: SignedDuration,
    /// What a start sets aside for it.
    #[serde(skip)]
    pub(crate) sets_aside: Option<Usd>,
}

/// One of the person's own servers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct OwnServer {
    /// Its name in the config.
    pub name: String,
    /// What the person says that an hour of it costs them.
    pub price_per_hour: Option<Usd>,
    /// The same in words, such as `$0.10/h` or `no price`.
    pub price: String,
}

/// A type at an account.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Machine {
    /// What a person calls it, such as `b8 in birch`.
    pub name: String,
    /// The account's name in the config.
    pub account: Option<String>,
    pub provider: Option<String>,
    pub region: Option<String>,
    pub server_type: Option<String>,
    pub capacity: Option<Capacity>,
    /// What the provider says of a stranger's machine. Its owner can read every file and every command on it.
    pub host: Option<String>,
    /// What an hour still costs after its own end, until anyrig deletes it. It is in no other number here.
    pub after_end_per_hour: Option<Usd>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Alternative {
    pub machine: Machine,
    pub expected: Option<Usd>,
    pub most: Usd,
    /// Such as `b8 in birch for $1.20`.
    pub says: String,
    /// How to start it.
    pub command: Option<String>,
}

/// What could not run the job.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, JsonSchema)]
pub struct LeftOut {
    /// How many there are for each reason.
    pub counts: BTreeMap<String, usize>,
    /// The cheapest of them.
    pub cheapest: Vec<Skipped>,
    /// The accounts that nobody could be asked about.
    pub accounts: Vec<Account>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Skipped {
    pub machine: Machine,
    pub expected: Option<Usd>,
    /// The first reason that stopped it.
    pub why: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Account {
    pub account: String,
    pub why: String,
    pub says: String,
    /// What helps, such as how to allow it.
    pub fix: String,
}

impl From<&Candidate> for Machine {
    fn from(one: &Candidate) -> Self {
        let Place {
            account,
            provider,
            region,
            server_type,
            capacity,
        } = one.place.clone();
        Self {
            name: format!("{} in {}", plain(&server_type), plain(&account)),
            account: Some(account),
            provider: Some(provider),
            region: Some(region),
            server_type: Some(server_type),
            capacity: Some(capacity),
            host: one.host.as_deref().map(plain),
            after_end_per_hour: one.after_end_per_hour,
        }
    }
}

/// A word as a shell takes it. A provider's own word may hold anything.
pub(crate) fn quoted(word: &str) -> String {
    let is_plain = |c: char| c.is_ascii_alphanumeric() || "._:/=,-+".contains(c);
    if !word.is_empty() && word.chars().all(is_plain) {
        word.to_owned()
    } else {
        format!("'{}'", plain(word).replace('\'', "'\\''"))
    }
}

impl Machine {
    /// The command that starts it for this time.
    pub fn command(&self, time: SignedDuration) -> Option<String> {
        let mut command = format!(
            "anyrig up --type {} --account {} --region {}",
            quoted(self.server_type.as_ref()?),
            quoted(self.account.as_ref()?),
            quoted(self.region.as_ref()?)
        );
        if self.capacity == Some(Capacity::Spot) {
            command += " --capacity spot";
        }
        let minutes = (time.as_secs() + 59) / 60;
        command += &match (minutes / 60, minutes % 60) {
            (hours, 0) => format!(" --for {hours}h"),
            (hours, rest) => format!(" --for {hours}h{rest}m"),
        };
        Some(command)
    }
}

fn amount(costs: &Costs) -> String {
    costs
        .expected
        .map_or_else(|| "a cost that is not known".to_owned(), cost)
}

impl Wish {
    /// What was asked for beside the machine, as options behind its command. Without them a copied command would
    /// start something else, such as without the limit.
    fn options(&self) -> String {
        let traffic = self.traffic_out_gib;
        let traffic = traffic.map(|gib| format!(" --traffic-out {gib}G"));
        let most = self.max_usd.map(|most| {
            let most = most.to_string();
            format!(" --max-usd {}", most.trim_start_matches('$'))
        });
        traffic.into_iter().chain(most).collect::<String>() + &self.more
    }
}

fn alternative(pick: &Pick, command: impl Fn(&Machine) -> Option<String>) -> Alternative {
    let machine = Machine::from(&pick.candidate);
    let spot = match machine.capacity {
        Some(Capacity::Spot) => format!(" as {}", paid(Capacity::Spot)),
        _ => String::new(),
    };
    let host = machine.host.as_ref();
    let host = host.map_or_else(String::new, |host| format!(", {host}"));
    Alternative {
        expected: pick.costs.expected,
        most: pick.costs.most,
        says: format!("{}{spot} for {}{host}", machine.name, amount(&pick.costs)),
        command: command(&machine),
        machine,
    }
}

impl Chosen {
    pub(super) fn of(
        choice: Choice,
        reason: String,
        mut found: Found,
        wish: &Wish,
        time: SignedDuration,
        from: &str,
    ) -> Self {
        let mut counts = BTreeMap::new();
        for one in &choice.left_out {
            *counts.entry(one.out.word().to_owned()).or_default() += 1;
        }
        let skipped = |one: &choosing::LeftOut| Skipped {
            machine: Machine::from(&one.candidate),
            expected: one.costs.expected,
            why: one.out.word().to_owned(),
        };
        let closed = found.world.closed.into_iter().map(|one| Account {
            account: one.account,
            why: one.out.word().to_owned(),
            says: one.why.message,
            fix: one.why.fix,
        });
        let chosen = &choice.chosen;
        let paid_by = chosen.paid_by.as_ref().map(|credit| credit.id.clone());
        if let Some(id) = paid_by.as_ref().filter(|id| found.unsure.contains(id)) {
            found.notes.push(format!(
                "Less may be left of credit {}, because anyrig does not see everything that uses it.",
                plain(id)
            ));
        }
        let machine = Machine::from(&chosen.candidate);
        let command = |machine: &Machine| Some(machine.command(time)? + from + &wish.options());
        Self {
            // One number for what is shown, what meets the caps and what a start may take.
            sets_aside: Some(chosen.costs.most),
            command: command(&machine),
            machine,
            expected: chosen.costs.expected,
            most: Some(chosen.costs.most),
            reason,
            why: choice.why.word().to_owned(),
            paid_by,
            paid_already: chosen.paid.as_ref().map(|its| its.id.clone()),
            falls_back: choice.falls_back,
            next: choice.next.as_ref().map(|next| alternative(next, command)),
            left_out: LeftOut {
                counts,
                cheapest: choice.left_out.iter().take(NAMED).map(skipped).collect(),
                accounts: closed.collect(),
            },
            own_servers: Vec::new(),
            notes: found.notes,
            time,
        }
    }

    /// Names the person's own servers beside it, at the price that they gave.
    pub(super) fn beside(mut self, config: &Config) -> Self {
        let own = config.servers.iter().map(|(name, server)| OwnServer {
            name: name.clone(),
            price_per_hour: server.usd_per_hour,
            price: server
                .usd_per_hour
                .map_or_else(|| "no price".to_owned(), price),
        });
        self.own_servers = own.collect();
        self
    }

    /// The person's own servers in one sentence, or nothing when there are none.
    pub fn own_says(&self) -> Option<String> {
        if self.own_servers.is_empty() {
            return None;
        }
        let its = self.own_servers.iter();
        let its = its.map(|one| format!("{}, {}", plain(&one.name), one.price));
        let its = its.collect::<Vec<_>>().join("; ");
        Some(format!(
            "Your own servers are not in the choice, and nobody looked whether they are busy: {its}"
        ))
    }

    /// Whether it is the server that the request key has already, so nothing new may start.
    pub(super) fn has_server(&self) -> bool {
        self.why == REQUEST_KEY
    }

    /// The server that the request key has already.
    pub(super) fn holder(machine: Machine, server: &str, time: SignedDuration) -> Self {
        Self {
            machine,
            expected: None,
            most: None,
            reason: format!(
                "This request key has server {} already, so nothing new is chosen.",
                plain(server)
            ),
            why: REQUEST_KEY.to_owned(),
            paid_by: None,
            paid_already: None,
            falls_back: false,
            command: None,
            next: None,
            left_out: LeftOut::default(),
            own_servers: Vec::new(),
            notes: Vec::new(),
            time,
            sets_aside: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use anyrig_catalog::choosing::Allowed;

    use super::*;
    use crate::Asking;

    #[test]
    fn a_command_carries_what_else_was_asked_for() {
        let wish = Wish {
            need: None,
            server_type: Some("t3.small".to_owned()),
            account: None,
            region: None,
            near: None,
            capacity: Allowed::Any,
            time: None,
            traffic_out_gib: Some(100),
            sends: Vec::new(),
            among: None,
            but: Vec::new(),
            max_usd: Usd::parse("1.5"),
            key: None,
            size: None,
            asking: Asking::Never,
            from: None,
            more: " --key k".to_owned(),
        };
        assert_eq!(wish.options(), " --traffic-out 100G --max-usd 1.50 --key k");
    }

    #[test]
    fn a_word_of_a_provider_cannot_end_the_command_that_a_person_copies() {
        let machine = |server_type: &str| Machine {
            server_type: Some(server_type.to_owned()),
            account: Some("work".to_owned()),
            region: Some("here".to_owned()),
            ..Machine::default()
        };
        let time = SignedDuration::from_mins(90);
        assert_eq!(
            machine("t3.small").command(time).as_deref(),
            Some("anyrig up --type t3.small --account work --region here --for 1h30m")
        );
        let hostile = machine("a'; rm -rf ~\n#").command(time).expect("a command");
        assert!(hostile.contains(r"'a'\''; rm -rf ~?#'"), "{hostile}");
        assert_eq!(Machine::default().command(time), None);
    }
}
