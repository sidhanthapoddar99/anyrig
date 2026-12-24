use std::fmt::Write;

use anyrig_base::{home::Home, node::Node};
use anyrig_config::Config;
use anyrig_store::Store;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::NodeId,
};
use schemars::JsonSchema;
use serde::Serialize;

use crate::{
    VERSION,
    output::{Answer, Output},
};

/// This computer's anyrig.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct Status {
    pub(crate) version: String,
    pub(crate) home: String,
    /// This computer's own ID, made from its public key.
    pub(crate) node: NodeId,
    /// Servers whose end the provider has not confirmed yet. Each may still bill.
    pub(crate) open_servers: usize,
    /// What needs a person. Empty when all is well.
    pub(crate) problems: Vec<Refusal>,
}

impl Answer for Status {
    fn text(&self) -> String {
        let mut text = format!(
            "anyrig {}\nhome          {}\nthis computer {}\nopen servers  {}\n",
            self.version, self.home, self.node, self.open_servers
        );
        for problem in &self.problems {
            let _ = write!(
                text,
                "\nProblem: {}\nTo fix it: {}\n",
                problem.message, problem.fix
            );
        }
        text
    }
}

/// An error in the config or in one record is part of the answer and does not stop it, because a person
/// must still see that a server is open.
pub(crate) fn run(output: Output) -> Result<(), Refusal> {
    let home = Home::open()?;
    let node = Node::load(&home)?;
    let records = Store::open(&home)?.list(true)?;
    let mut problems: Vec<_> = Config::read(&home.config(), anyrig_providers::NAMES)
        .err()
        .into_iter()
        .collect();
    if let Some(warning) = node.warning {
        problems.push(Refusal::new(
            Cause::Home,
            warning,
            "Set ANYRIG_HOME to a new folder on this computer",
        ));
    }
    for damaged in &records.damaged {
        problems.push(Refusal::new(
            Cause::RecordDamaged,
            format!("Record {} cannot be read: {}", damaged.id, damaged.why),
            "Look for its server in the provider's own console, and end it there",
        ));
    }
    output.answer(&Status {
        version: VERSION.to_owned(),
        home: home.root().display().to_string(),
        node: node.id,
        // Each damaged record counts, because what it was cannot be told.
        open_servers: records
            .sound
            .iter()
            .filter(|record| record.server().is_some())
            .count()
            + records.damaged.len(),
        problems,
    })
}
