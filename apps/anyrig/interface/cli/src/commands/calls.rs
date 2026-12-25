//! `anyrig status --calls`: how many calls anyrig made at each provider, and how many that provider allows.

use anyrig_actions::{
    Engine,
    calls::{Called, read},
};
use anyrig_base::home::Home;
use anyrig_types::cause::Refusal;
use schemars::JsonSchema;
use serde::Serialize;

use crate::{
    commands::PROVIDERS,
    output::{Answer, Output},
    table::table,
};

#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct Calls {
    /// Each limit that a call was counted against, by provider and login.
    pub(crate) calls: Vec<Called>,
}

pub(crate) fn run(output: Output) -> Result<(), Refusal> {
    output.answer(&Calls { calls: counted()? })
}

/// What was counted in this home. It reads files and asks nobody.
pub(crate) fn counted() -> Result<Vec<Called>, Refusal> {
    let engine = Engine::to_look(PROVIDERS, Home::open()?)?;
    let clock = (PROVIDERS.clock)(engine.home.root());
    Ok(read(&engine.home, &*clock))
}

impl Answer for Calls {
    fn text(&self) -> String {
        if self.calls.is_empty() {
            return "anyrig has called no provider yet that says how many calls it allows.\n"
                .to_owned();
        }
        let columns = [
            ("Provider", false),
            ("Login", false),
            ("Region", false),
            ("Calls", false),
            ("Last minute", true),
            ("At once", true),
            ("A minute", true),
            ("How it stands", false),
        ];
        let rows = self.calls.iter().map(|one| {
            [
                one.provider.clone(),
                one.profile.clone(),
                one.region.clone(),
                one.name.clone(),
                one.last_minute.to_string(),
                one.at_once.to_string(),
                one.each_minute.to_string(),
                one.says.clone(),
            ]
        });
        let rows: Vec<_> = rows.collect();
        table(columns, &rows)
            + "\nThe limits are those that each provider publishes. anyrig plans with half of them, and keeps a \
               part of that for ends.\n"
    }
}
