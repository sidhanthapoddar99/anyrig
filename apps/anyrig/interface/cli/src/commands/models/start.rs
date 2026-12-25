//! What `anyrig models start` takes, and what that asks for.

use anyrig_actions::{given, need::Need, start as server_start};
use anyrig_fleets::model;
use anyrig_types::money::Usd;
use jiff::SignedDuration;

use crate::commands::up::How;

#[derive(Debug, clap::Args)]
pub(super) struct Start {
    /// What to call it. Two open models never share a name
    #[arg(value_parser = given::name)]
    name: String,
    /// Serve this model with vLLM, such as Qwen/Qwen3-8B
    #[arg(long, value_name = "MODEL", value_parser = given::word, conflicts_with = "image")]
    vllm: Option<String>,
    /// Run this container image instead
    #[arg(long, value_parser = given::word)]
    image: Option<String>,
    /// The port on the server on which it answers. 8000 with --vllm
    #[arg(long, value_parser = clap::value_parser!(u16).range(1..))]
    port: Option<u16>,
    /// The port of this computer that leads to it. Any free one when left out
    #[arg(long, value_parser = clap::value_parser!(u16).range(1..))]
    port_here: Option<u16>,
    /// The path that answers 200 once the model is ready. /health when left out
    #[arg(long, value_name = "PATH", value_parser = given::word)]
    health: Option<String>,
    /// The path with its numbers, in the names that vLLM uses
    #[arg(long, value_name = "PATH", value_parser = given::word)]
    metrics: Option<String>,
    /// A variable of this computer that the model needs, such as HF_TOKEN. Only its name is given and kept
    #[arg(long = "secret", value_name = "NAME", value_parser = given::word)]
    secrets: Vec<String>,
    /// End the server after so long without a request: 1h, or 30m
    #[arg(long, value_name = "TIME", value_parser = given::time)]
    idle: Option<SignedDuration>,
    /// End it when it does not answer within this time. 30m when left out
    #[arg(long, value_name = "TIME", value_parser = given::time)]
    ready_within: Option<SignedDuration>,
    /// Run it on a server that is there already. That one stays when the model ends
    #[arg(
        long,
        value_name = "SERVER",
        value_parser = given::word,
        conflicts_with_all = ["server_type", "need", "account", "region", "time", "max_usd", "project"]
    )]
    pub(super) on: Option<String>,
    /// The provider's own word for the size of the server
    #[arg(long = "type", value_name = "TYPE", value_parser = given::word)]
    server_type: Option<String>,
    /// What the server needs instead of a type: gpus=1,gpu-mem=24G
    #[arg(long, conflicts_with = "server_type")]
    need: Option<Need>,
    /// The account in config.toml that pays
    #[arg(long, value_name = "NAME", value_parser = given::word)]
    account: Option<String>,
    /// Where it runs
    #[arg(long, value_parser = given::word)]
    region: Option<String>,
    /// How it is paid for
    #[arg(long, value_enum, value_name = "HOW", default_value = "on-demand")]
    capacity: How,
    /// When it ends by itself, counted from now: 2h, or 90m
    #[arg(long = "for", value_name = "TIME", value_parser = given::time)]
    time: Option<SignedDuration>,
    /// Refuse when it could cost more than this until its end
    #[arg(long, value_name = "DOLLARS", value_parser = given::dollars)]
    max_usd: Option<Usd>,
    /// What it is for, in your own words
    #[arg(long, value_name = "TEXT", value_parser = given::word)]
    description: Option<String>,
    /// The project it belongs to
    #[arg(long, value_name = "NAME", value_parser = given::word)]
    project: Option<String>,
    /// A label. Give the option again for another one
    #[arg(long = "label", value_name = "NAME=VALUE", value_parser = given::label)]
    labels: Vec<(String, String)>,
    /// Come back once its program runs, and leave the rest to anyrig serve
    #[arg(long)]
    pub(super) no_wait: bool,
    /// Show what it would start and what that costs, and start nothing
    #[arg(long)]
    pub(super) dry_run: bool,
    /// Start it without a question
    #[arg(long, conflicts_with = "dry_run")]
    pub(super) yes: bool,
    /// More words for vLLM or the image, or the whole command without either
    #[arg(last = true, value_name = "WORDS")]
    words: Vec<String>,
}

impl Start {
    pub(super) fn wanted(&self) -> model::Wanted {
        model::Wanted {
            server: server_start::Wanted {
                account: self.account.clone(),
                server_type: self.server_type.clone(),
                region: self.region.clone(),
                capacity: self.capacity.capacity(),
                time: self.time,
                max_usd: self.max_usd,
                key: None,
                name: Some(self.name.clone()),
                description: self.description.clone(),
                project: self.project.clone(),
                labels: self.labels.clone(),
            },
            need: self.need.clone(),
            on: self.on.clone(),
            vllm: self.vllm.clone(),
            image: self.image.clone(),
            words: self.words.clone(),
            port: self.port,
            port_here: self.port_here,
            health: self.health.clone(),
            metrics: self.metrics.clone(),
            secrets: self.secrets.clone(),
            idle: self.idle,
            ready_within: self.ready_within,
        }
    }
}
