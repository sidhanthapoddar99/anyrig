//! A served model that answers, with its numbers of the last hour, and one that is gone.

use anyrig_fleets::model::{Model, ModelState, Rents, Runs};
use anyrig_jobs::{JobState, PartOf};
use anyrig_store::refused;
use anyrig_types::{cause::Refusal, id::RecordId};
use jiff::SignedDuration;
use rusqlite::params;
use serde_json::json;

use crate::{
    Samples,
    fleets::{Row, agreed, kind},
    servers::{self, GPU, Times, Wanted},
};

const IMAGE: &str = "vllm/vllm-openai:v0.11.0";

impl Samples<'_> {
    pub(super) fn models(&mut self) -> Result<(), Refusal> {
        self.model(
            "coder",
            "sample/coder-7b",
            Times::open(-164, 316),
            3_412_600,
        )?;
        self.model(
            "embedder",
            "sample/embedder-small",
            Times::gone(-2_990, -2_750, -2_802),
            812_300,
        )
    }

    fn model(
        &mut self,
        name: &str,
        weights: &str,
        times: Times,
        tokens: u64,
    ) -> Result<(), Refusal> {
        let id = self.id(times.started);
        let is_open = times.gone.is_none();
        let description = "A model for the editor";
        let wanted = Wanted {
            name: &format!("{name}-model"),
            description,
            key: Some(format!("model:{id}:1")),
            ..Wanted::default()
        };
        let server = self.id(times.started);
        let server = self.rent(server, GPU, wanted, times)?;
        let words = ["--model", weights].map(str::to_owned).to_vec();
        let mut job = self.job(&server, &words, times.started + 4);
        name.clone_into(&mut job.name);
        job.part_of = Some(PartOf {
            kind: "model".to_owned(),
            id: id.to_string(),
        });
        if let Some(gone) = times.gone {
            job.state = JobState::Stopped;
            (job.ended_at, job.finished_at) = (Some(self.at(gone)), Some(self.at(gone)));
            job.seen_at = job.ended_at;
        }
        self.put_job(&mut job, "Application startup complete.\n")?;
        let minutes = times.end - times.started;
        let rents = Rents {
            agreed: agreed(description, "", GPU),
            first: kind(GPU),
            reason: None,
            time: SignedDuration::from_mins(minutes),
            price_per_hour: servers::price_of(GPU),
            most: servers::cost(GPU, minutes),
        };
        let runs = Runs::Image {
            name: IMAGE.to_owned(),
            digest: None,
            words,
        };
        let state = if is_open {
            ModelState::Answering
        } else {
            ModelState::Gone
        };
        // One of its parts is known to its own crate alone, so it is read from JSON like any other one.
        let model: Model = serde_json::from_value(json!({
            "id": id,
            "name": name,
            "rents": rents,
            "runs": runs,
            "port": 8000,
            "here": is_open.then_some(41_234),
            "is_here_chosen": false,
            "health": "/health",
            "metrics": "/metrics",
            "secrets": [],
            "has_key": false,
            "idle_seconds": 3_600,
            "ready_within_seconds": 1_800,
            "state": state,
            "why": (!is_open).then_some("Nobody asked it anything for an hour"),
            "job": job.id,
            "begun_at": self.at(times.started + 4),
            "answered_at": self.at(times.gone.unwrap_or(0)),
            "misses": 0,
            "restarts": 0,
            "quiet_since": null,
            "counter": tokens,
            "tokens": tokens,
            "created_at": self.at(times.started),
            "changed_at": self.at(times.gone.unwrap_or(0)),
        }))
        .map_err(|e| Refusal::internal(format!("A sample is no model: {e}")))?;
        let row = Row {
            id: &id,
            kind: "model",
            name,
            is_open,
            changed_at: model.changed_at,
            limit: None,
        };
        self.put_row(&row, &model)?;
        if is_open {
            self.numbers(&id, tokens)?;
        }
        Ok(())
    }

    /// One row a minute. The requests come in waves.
    fn numbers(&self, model: &RecordId, tokens: u64) -> Result<(), Refusal> {
        for minute in -59..=0_i32 {
            let wave = f64::from((minute + 12).rem_euclid(17));
            let of_all = f64::from(minute + 160) / 160.0;
            let tokens = f64::from(u32::try_from(tokens).unwrap_or(u32::MAX)) * of_all;
            let row = params![
                model.as_str(),
                self.at(i64::from(minute)).as_millisecond(),
                (wave / 3.0).round(),
                (wave / 9.0).floor(),
                0.2 + wave / 40.0,
                (tokens * 0.8).round(),
                (tokens * 0.2).round(),
            ];
            let written = self.write.tables().execute(
                "INSERT INTO model_samples (model, at, running, waiting, cache, prompt_tokens, generation_tokens)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                row,
            );
            written.map_err(|e| refused("could not keep a sample", &e))?;
        }
        Ok(())
    }
}
