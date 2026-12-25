//! Served models as text.

use anyrig_fleets::model::{Listed, ModelView, Shown};
use anyrig_types::words::{clean, cost, price, span};
use jiff::SignedDuration;

use crate::{
    commands::fleets::{known, left, wrong},
    output::Answer,
    table::{facts, table},
};

impl Answer for Listed {
    fn text(&self) -> String {
        let mut text = if self.models.is_empty() {
            "No model is served. Start one: anyrig models start --help\n".to_owned()
        } else {
            let columns = [
                ("Model", false),
                ("State", false),
                ("Server", false),
                ("Address", false),
                ("Requests", true),
                ("Cost so far", true),
                ("Ends", true),
                ("ID", false),
            ];
            let row = |one: &ModelView| {
                [
                    one.name.clone(),
                    one.state.word().to_owned(),
                    one.server_name.clone().unwrap_or_else(|| "none".to_owned()),
                    address(one),
                    one.requests(),
                    known(one.cost_so_far),
                    one.end
                        .map_or_else(|| "-".to_owned(), |end| left(end, self.read_at)),
                    one.id.to_string(),
                ]
            };
            table(columns, &self.models.iter().map(row).collect::<Vec<_>>())
        };
        for one in &self.models {
            for note in one.why.iter().chain(&one.warnings) {
                text.push_str(&format!("\n{}: {}\n", clean(&one.name), clean(note)));
            }
        }
        text + &wrong(&self.problems)
    }
}

fn address(model: &ModelView) -> String {
    match &model.address {
        Some(address) if model.is_reachable => address.clone(),
        Some(address) => format!("{address} (closed)"),
        None => "none yet".to_owned(),
    }
}

impl Answer for Shown {
    fn text(&self) -> String {
        let model = &self.model;
        let mut lines = vec![
            ("Model", format!("{} ({})", model.name, model.id)),
            ("State", model.state.word().to_owned()),
        ];
        lines.extend(model.why.iter().map(|why| ("Why", why.clone())));
        lines.push(("Runs", model.runs.text()));
        if let (Some(name), Some(id)) = (&model.server_name, &model.server) {
            lines.push(("Server", format!("{name} ({id})")));
        }
        lines.push(("Address", address(model)));
        if model.address.is_some() && !model.is_reachable {
            lines.push((
                "Open it",
                format!("anyrig service start, or anyrig models open {}", model.name),
            ));
        }
        if model.key_file.is_some() {
            lines.push((
                "Its key",
                format!("anyrig models show {} --key", model.name),
            ));
        }
        lines.push(("Requests", model.requests()));
        let cache = model.now.and_then(|now| now.cache);
        lines.extend(cache.map(|cache| ("Memory for them", format!("{:.0}% full", cache * 100.0))));
        lines.extend(
            model
                .tokens
                .map(|tokens| ("Tokens so far", tokens.to_string())),
        );
        if !model.on_existing_server {
            lines.push(("Cost so far", known(model.cost_so_far)));
        }
        let each = model.price_per_million_tokens;
        lines.extend(each.map(|its| ("For a million tokens", cost(its))));
        lines.extend(model.price_per_hour.map(|its| ("Price", price(its))));
        lines.extend(
            model
                .price_per_day
                .map(|its| ("A whole day costs", cost(its))),
        );
        lines.extend(model.end.map(|end| ("Ends in", left(end, self.read_at))));
        if let Some(idle) = model.idle_seconds {
            let idle = span(SignedDuration::from_secs(idle));
            lines.push(("Without requests", format!("ends after {idle}")));
        }
        if model.restarts > 0 {
            lines.push(("Started again", format!("{} times", model.restarts)));
        }
        lines.extend(model.warnings.iter().map(|note| ("Soon", note.clone())));
        let job = model.job.as_ref();
        lines.extend(job.map(|job| ("Output", format!("anyrig jobs output {job}"))));
        facts(&lines)
    }
}
