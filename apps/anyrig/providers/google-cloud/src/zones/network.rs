//! Whether ssh reaches a server: the network that every server gets, and the rules of its firewall.
//!
//! anyrig writes no rule, because a rule opens the person's whole network. It says which one is missing.

use anyrig_provider_contract::{Failure, FailureKind};
use serde::Deserialize;

use crate::call::{Caller, refused::Refused, words::last};

pub(crate) const NETWORK: &str = "default";
/// On every server of anyrig, so that a rule can let ssh in to them alone.
pub(crate) const TAG: &str = "anyrig-ssh";
const SSH: u16 = 22;
/// What a rule has when it says nothing. The smaller number wins.
const USUAL: u32 = 1000;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Rule {
    #[serde(default)]
    network: String,
    direction: Option<String>,
    #[serde(default)]
    disabled: bool,
    priority: Option<u32>,
    #[serde(default)]
    source_ranges: Vec<String>,
    #[serde(default)]
    source_tags: Vec<String>,
    #[serde(default)]
    source_service_accounts: Vec<String>,
    #[serde(default)]
    target_tags: Vec<String>,
    #[serde(default)]
    target_service_accounts: Vec<String>,
    #[serde(default)]
    allowed: Vec<Ports>,
    #[serde(default)]
    denied: Vec<Ports>,
}

#[derive(Deserialize)]
struct Ports {
    #[serde(rename = "IPProtocol", default)]
    protocol: String,
    #[serde(default)]
    ports: Vec<String>,
}

impl Ports {
    fn is_for_ssh(&self) -> bool {
        let is_tcp = matches!(
            self.protocol.to_ascii_lowercase().as_str(),
            "tcp" | "6" | "all"
        );
        let holds = |range: &String| {
            let (from, to) = range.split_once('-').unwrap_or((range, range));
            match (from.trim().parse::<u16>(), to.trim().parse::<u16>()) {
                (Ok(from), Ok(to)) => (from..=to).contains(&SSH),
                _ => false,
            }
        };
        is_tcp && (self.ports.is_empty() || self.ports.iter().any(holds))
    }
}

impl Rule {
    /// Whether it says anything about what comes in to a server of anyrig.
    fn is_about_us(&self) -> bool {
        !self.disabled
            && last(&self.network) == NETWORK
            && self.direction.as_deref().unwrap_or("INGRESS") == "INGRESS"
            && self.target_service_accounts.is_empty()
            && (self.target_tags.is_empty() || self.target_tags.iter().any(|tag| tag == TAG))
    }

    fn priority(&self) -> u32 {
        self.priority.unwrap_or(USUAL)
    }

    /// Everybody, as a rule without any source means it, or everybody by its address.
    fn is_for_everybody(&self) -> bool {
        let from = &self.source_ranges;
        let others = self.source_tags.len() + self.source_service_accounts.len();
        from.is_empty() && others == 0 || from.iter().any(|range| range == "0.0.0.0/0")
    }
}

/// A rule lets ssh in from some address, and none that shuts everybody out stands before it. A rule that shuts
/// out only a few addresses may be meant, and whether it meets this computer shows with the first connection.
fn lets_ssh_in(rules: &[Rule]) -> bool {
    let about_us = || rules.iter().filter(|rule| rule.is_about_us());
    let shut = about_us()
        .filter(|rule| rule.denied.iter().any(Ports::is_for_ssh) && rule.is_for_everybody())
        .map(Rule::priority)
        .min();
    about_us().any(|rule| {
        !rule.source_ranges.is_empty()
            && rule.allowed.iter().any(Ports::is_for_ssh)
            // With the same number the one that shuts wins.
            && shut.is_none_or(|shut| rule.priority() < shut)
    })
}

impl Caller {
    /// Says what is missing for a way in, and with which command a person makes it.
    pub(crate) async fn way_in(&self) -> Result<(), Refused> {
        let project = self.login.project().await?;
        let path = format!("projects/{project}/global/networks/{NETWORK}");
        let network: Option<serde_json::Value> =
            self.read_one(&path, "compute.networks.get").await?;
        if network.is_none() {
            let why = format!(
                "The project {project} has no network {NETWORK:?}, and anyrig starts servers only in that one"
            );
            return Err(Failure::new(FailureKind::NotSetUp, why)
                .with_fix(format!(
                    "Make it once: gcloud compute networks create {NETWORK} --project={project} \
                     --subnet-mode=auto && {}",
                    make_rule(project)
                ))
                .into());
        }
        let path = format!("projects/{project}/global/firewalls?maxResults=500");
        let rules: Vec<Rule> = self.list(&path, "compute.firewalls.list").await?;
        if lets_ssh_in(&rules) {
            return Ok(());
        }
        let why = format!(
            "No firewall rule of the project {project} lets ssh in to the network {NETWORK:?}, so no server \
             there could be reached"
        );
        Err(Failure::new(FailureKind::NotSetUp, why)
            .with_fix(format!("Let it in from here: {}", make_rule(project)))
            .into())
    }
}

fn make_rule(project: &str) -> String {
    format!(
        "gcloud compute firewall-rules create {TAG} --project={project} --network={NETWORK} --allow=tcp:22 \
         --source-ranges=\"$(curl -s https://checkip.amazonaws.com)/32\" --target-tags={TAG}"
    )
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn rule(change: &[(&str, Value)]) -> Rule {
        let mut rule = json!({
            "network": "https://www.googleapis.com/compute/v1/projects/p/global/networks/default",
            "direction": "INGRESS", "priority": 1000, "sourceRanges": ["0.0.0.0/0"],
            "allowed": [{"IPProtocol": "tcp", "ports": ["22"]}],
        });
        for (key, value) in change {
            rule[*key] = value.clone();
        }
        serde_json::from_value(rule).expect("a rule")
    }

    #[test]
    fn only_a_rule_that_reaches_the_server_is_a_way_in() {
        assert!(lets_ssh_in(&[rule(&[])]));
        assert!(!lets_ssh_in(&[]));
        let range = json!([{"IPProtocol": "tcp", "ports": ["20-30"]}]);
        assert!(lets_ssh_in(&[rule(&[("allowed", range)])]));
        for (key, value) in [
            ("disabled", json!(true)),
            ("network", json!("global/networks/other")),
            ("direction", json!("EGRESS")),
            ("sourceRanges", json!([])),
            ("targetTags", json!(["web"])),
            ("allowed", json!([{"IPProtocol": "tcp", "ports": ["80"]}])),
        ] {
            assert!(!lets_ssh_in(&[rule(&[(key, value)])]), "{key}");
        }
        let shut = |priority: u32| {
            let all = json!([{"IPProtocol": "all"}]);
            rule(&[
                ("allowed", json!([])),
                ("denied", all),
                ("priority", json!(priority)),
            ])
        };
        assert!(!lets_ssh_in(&[rule(&[]), shut(900)]));
        assert!(!lets_ssh_in(&[rule(&[]), shut(1000)]));
        assert!(lets_ssh_in(&[rule(&[]), shut(1100)]));
    }
}
