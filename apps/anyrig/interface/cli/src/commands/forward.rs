//! `anyrig forward`: a port of a server on this computer, until it is told to stop.

use std::{str::FromStr, sync::Arc};

use anyrig_access::Ports;
use anyrig_actions::{Engine, find, given};
use anyrig_base::{home::Home, stop::Asked};
use anyrig_types::{cause::Refusal, id::RecordId, words::clean};
use jiff::Timestamp;
use schemars::JsonSchema;
use serde::Serialize;

use crate::{
    commands::PROVIDERS,
    output::{Answer, Output},
    signals,
};

#[derive(Debug, clap::Args)]
pub(crate) struct Forward {
    /// The server, by its name or its ID
    #[arg(value_name = "SERVER", value_parser = given::word)]
    server: String,
    /// The port inside the server, and behind a colon the one on this computer. Without one it is the same port.
    /// 8080:0 takes any free one
    #[arg(value_name = "PORT[:PORT HERE]", value_parser = ports)]
    ports: Ports,
}

/// A port that is open now, until this program ends.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct Opened {
    pub(crate) server: RecordId,
    pub(crate) server_name: String,
    /// The port inside the server.
    pub(crate) port_there: u16,
    /// Where it answers on this computer, such as `127.0.0.1:8080`. No other computer reaches it.
    pub(crate) address: String,
    pub(crate) port: u16,
    /// When the server ends by itself, and this with it. Nothing for one of the person's own servers.
    #[schemars(with = "Option<String>")]
    pub(crate) server_ends_at: Option<Timestamp>,
}

fn ports(text: &str) -> Result<Ports, String> {
    let number = |text: &str| u16::from_str(text).map_err(|_| "a port is 1 to 65535".to_owned());
    let (there, here) = text.split_once(':').unwrap_or((text, text));
    let ports = Ports {
        there: number(there)?,
        here: number(here)?,
    };
    if ports.there == 0 {
        return Err("the port inside the server is 1 to 65535".to_owned());
    }
    Ok(ports)
}

pub(crate) fn run(wanted: &Forward, output: Output) -> Result<(), Refusal> {
    let engine = Engine::to_look(PROVIDERS, Home::open()?)?;
    let record = find::to_work_on(&engine, &wanted.server)?.on_record(&engine)?;
    let host = engine.host(&record);
    host.end()?;
    engine.find_again(&record);
    anyrig_actions::run(async {
        let asked = Arc::new(Asked::default());
        let told = asked.clone();
        signals::watch(output, move || {
            told.ask();
            None
        })?;
        let forward = host.forward(wanted.ports, &asked).await?;
        output.answer(&Opened {
            server: record.id.clone(),
            server_name: record.name.clone(),
            port_there: wanted.ports.there,
            address: format!("127.0.0.1:{}", forward.here),
            port: forward.here,
            server_ends_at: forward.ends_at,
        })?;
        host.keep_forward(forward, &asked).await
    })
}

impl Answer for Opened {
    fn text(&self) -> String {
        format!(
            "127.0.0.1:{} on this computer leads to port {} of {}. Press Ctrl+C to close it.\n",
            self.port,
            self.port_there,
            clean(&self.server_name)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_port_is_a_number_and_no_address() {
        let is = |there, here| Ok(Ports { there, here });
        assert_eq!(ports("8080"), is(8080, 8080));
        assert_eq!(ports("8080:0"), is(8080, 0));
        for wrong in ["", "0", "70000", "0.0.0.0:80:80", "80:", "80:x", "-1"] {
            assert!(ports(wrong).is_err(), "{wrong:?}");
        }
    }
}
