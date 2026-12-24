use std::fmt::Write;

use anyrig_inventory::view::Problem;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::NodeId,
};
use schemars::JsonSchema;
use serde::Serialize;

use crate::output::{Answer, Output};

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
    pub(crate) problems: Vec<Problem>,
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
                problem.refusal.message, problem.refusal.fix
            );
        }
        text
    }
}

pub(crate) fn run(output: Output) -> Result<(), Refusal> {
    let now = super::inventory()?.read()?;
    // Each record that cannot be read counts, because what it was cannot be told.
    let damaged = now
        .problems
        .iter()
        .filter(|problem| problem.refusal.cause == Cause::RecordDamaged)
        .count();
    output.answer(&Status {
        version: now.computer.version,
        home: now.computer.home,
        node: now.computer.id,
        open_servers: now.servers.iter().filter(|server| server.open).count() + damaged,
        problems: now.problems,
    })
}
