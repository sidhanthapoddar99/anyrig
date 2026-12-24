use std::fmt::Write;

use anyrig_base::home::Home;
use anyrig_config::{Config, Setting};
use anyrig_types::{cause::Refusal, money::Usd};
use schemars::JsonSchema;
use serde::Serialize;

use crate::output::{Answer, Output};

/// The settings in force.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct Settings {
    /// The file a person edits. It need not exist.
    pub(crate) file: String,
    pub(crate) settings: Vec<Setting>,
}

impl Answer for Settings {
    fn text(&self) -> String {
        let mut text = format!("{}\n\n", self.file);
        let width = self
            .settings
            .iter()
            .map(|setting| setting.key.len())
            .max()
            .unwrap_or_default();
        for Setting {
            key,
            value,
            line,
            money,
        } in &self.settings
        {
            let value = match (value, value.as_u64()) {
                (serde_json::Value::Null, _) => "not set".to_owned(),
                (_, Some(amount)) if *money => Usd::from_micros(amount).to_string(),
                _ => value.to_string(),
            };
            let from = line.map_or_else(|| "default".to_owned(), |line| format!("line {line}"));
            let _ = writeln!(text, "{key:width$}  {value}  ({from})");
        }
        text
    }
}

pub(crate) fn show(output: Output) -> Result<(), Refusal> {
    let file = Home::open()?.config();
    let config = Config::read(&file, anyrig_providers::NAMES)?;
    output.answer(&Settings {
        file: file.display().to_string(),
        settings: config.settings(),
    })
}
