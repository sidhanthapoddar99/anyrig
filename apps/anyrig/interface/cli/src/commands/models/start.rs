//! What `anyrig models start` takes, and what that asks for.

use anyrig_actions::given;
use anyrig_fleets::{Looked, model};
use jiff::SignedDuration;

use crate::renting::Kind;

/// The name stands first and without a dash.
#[derive(Debug, clap::Args)]
#[command(mut_arg("name", |it| it.long(None).index(1).required(true).value_name("MODEL")
    .help("What to call it. Two open models never share a name")))]
pub(super) struct Start {
    #[command(flatten)]
    pub(super) kind: Kind,
    /// Serve this model with vLLM, such as Qwen/Qwen3-8B
    #[arg(long, value_name = "MODEL", value_parser = given::word, conflicts_with = "container")]
    vllm: Option<String>,
    /// Run this container image instead, named with its version or its digest
    #[arg(long, value_name = "IMAGE", value_parser = given::word)]
    container: Option<String>,
    /// The port on the server on which it answers. 8000 with --vllm
    #[arg(long, value_parser = clap::value_parser!(u16).range(1..))]
    port: Option<u16>,
    /// The port of this computer that leads to it. Any free one when left out
    #[arg(long, value_name = "PORT", value_parser = clap::value_parser!(u16).range(1..))]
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
        conflicts_with_all = [
            "server_type", "need", "account", "region", "near", "capacity", "traffic_out", "time", "max_usd",
            "description", "project", "labels", "from", "image",
        ]
    )]
    pub(super) on: Option<String>,
    /// Come back once its program runs, and leave the rest to the background service
    #[arg(long)]
    pub(super) no_wait: bool,
    /// Show what it would start and what that costs, and start nothing
    #[arg(long)]
    pub(super) dry_run: bool,
    /// Start it without a question
    #[arg(long, conflicts_with = "dry_run")]
    pub(super) yes: bool,
    /// More words for vLLM or the container, or the whole command without either
    #[arg(last = true, index = 2, value_name = "WORDS")]
    words: Vec<String>,
}

impl Start {
    /// `looked` is the server to rent. Nothing on one that is there already.
    pub(super) fn wanted(&self, looked: Option<Looked>) -> model::Wanted {
        model::Wanted {
            name: self.kind.name_and_limit().0.map(ToOwned::to_owned),
            looked,
            on: self.on.clone(),
            vllm: self.vllm.clone(),
            image: self.container.clone(),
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
