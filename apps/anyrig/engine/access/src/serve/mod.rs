//! What a served model needs of its server beside its background job: a look whether it can run there, who can reach its
//! port, and its secrets.
//!
//! A secret goes there over the input of a step, into a file that only its user can read. It stands in no command line,
//! no record and no message.

use std::{ffi::OsString, io::Cursor};

use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    words::clean,
};
use serde::{Deserialize, Serialize};

use crate::{Host, script::word, step::Kept};

/// More than any of these steps has to say.
const MOST: usize = 256 * 1024;
const SERVE: &str = include_str!("serve.sh");

/// How Docker is reached on a server.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Docker {
    AsUser,
    /// The user may not use it, and root may without a password.
    AsRoot,
}

impl Docker {
    const fn word(self) -> &'static str {
        match self {
            Self::AsUser => "docker",
            Self::AsRoot => "sudo -n docker",
        }
    }
}

/// Who can reach a port that something listens on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    /// Only the server itself.
    Itself,
    Others,
}

/// The name of the container of a model.
fn container(model: &RecordId) -> String {
    format!("anyrig-{model}")
}

/// The command of the background job that serves a model with a program of the server.
pub fn serves(model: &RecordId, words: &[String]) -> Vec<OsString> {
    wrapped([model.as_str(), "", ""], words.iter().map(String::as_str))
}

/// The same with a container, whose port only the server itself can reach.
pub fn serves_image(
    model: &RecordId,
    docker: Docker,
    port: u16,
    (image, words): (&str, &[String]),
) -> Vec<OsString> {
    let name = container(model);
    // Without an address Docker would open the port to everybody.
    let port = format!("127.0.0.1:{port}:{port}");
    let gpu = [
        "--runtime",
        "nvidia",
        "--gpus",
        "all",
        "--ipc=host",
        "-p",
        &port,
        image,
    ];
    let all = gpu.into_iter().chain(words.iter().map(String::as_str));
    wrapped([model.as_str(), &name, docker.word()], all)
}

fn wrapped<'w>(its: [&'w str; 3], words: impl Iterator<Item = &'w str>) -> Vec<OsString> {
    // The job's record keeps these words, and nobody there needs the comments.
    let script = SERVE.lines().filter(|line| !line.trim().starts_with('#'));
    let script = script.collect::<Vec<_>>().join("\n");
    let first = ["sh", "-c", &script, "anyrig-serve"].map(OsString::from);
    let rest = its.into_iter().chain(words).map(OsString::from);
    first.into_iter().chain(rest).collect()
}

impl Host<'_> {
    async fn asks(&self, body: &str, input: Vec<u8>) -> Result<String, Refusal> {
        self.end()?;
        let access = self.access().await?;
        let mut session = access.begin_step(body).await?;
        let (out, err) = (Kept::new(MOST), Kept::errors());
        session.go(Some(Box::new(Cursor::new(input))), out.sink(), err.sink());
        if !session.ends().await {
            return Err(access.why(&session.said()));
        }
        Ok(out.take_text())
    }

    /// Looks before a model starts. An image needs a GPU, Docker and Docker's way to the GPU, and a program says itself
    /// what it needs. anyrig installs none of it, because that takes long on a GPU that is paid for and differs for
    /// each system.
    pub async fn can_serve(&self, port: u16, with_image: bool) -> Result<Option<Docker>, Refusal> {
        if self.listens(port).await?.is_some() {
            return Err(self.cannot_serve(
                &format!("its port {port} is in use already"),
                "Name another one with --port",
            ));
        }
        if !with_image {
            return Ok(None);
        }
        let said = self.asks(CAN, Vec::new()).await?;
        let fact = |name: &str| {
            let line = said.lines().find_map(|line| line.strip_prefix(name));
            line.map(str::trim).unwrap_or_default()
        };
        if fact("gpu ") != "yes" {
            return Err(self.cannot_serve(
                "nvidia-smi does not answer, so it has no GPU or no driver",
                "Choose a type with a GPU and a machine image with the NVIDIA driver",
            ));
        }
        let docker = match fact("docker ") {
            "user" => Docker::AsUser,
            "root" => Docker::AsRoot,
            "refused" => {
                return Err(self.cannot_serve(
                    "its user may not use Docker, or Docker does not run",
                    "Choose a machine image on which Docker runs, or start the model with its own command",
                ));
            }
            _ => {
                return Err(self.cannot_serve(
                    "it has no Docker, as on a server that is a container itself",
                    "Choose a machine image with Docker, or start the model with its own command and no --container",
                ));
            }
        };
        if !fact("runtimes ").contains("\"nvidia\"") {
            return Err(self.cannot_serve(
                "its Docker has no way to the GPU",
                "Choose a machine image with the NVIDIA Container Toolkit",
            ));
        }
        Ok(Some(docker))
    }

    fn cannot_serve(&self, what: &str, fix: &str) -> Refusal {
        let id = &self.record.id;
        let what = format!("Server {id} cannot run this model: {what}");
        Refusal::new(Cause::Unsupported, what, fix)
    }

    /// Who can reach this port of the server. Nothing when nobody listens on it. The kernel's own list says it, so no
    /// tool has to be there.
    pub async fn listens(&self, port: u16) -> Result<Option<Reach>, Refusal> {
        let said = self.asks(LISTENS, Vec::new()).await?;
        if !said.starts_with("readable") {
            return Err(Refusal::new(
                Cause::CannotTell,
                format!(
                    "Server {} does not say who can reach its ports",
                    self.record.id
                ),
                "Choose a machine image with Linux",
            ));
        }
        Ok(reach(&said, port))
    }

    /// Brings the secrets of a model there, each a name and a value of one line. Whoever starts its program again later
    /// finds them there, because nobody here has them any more.
    pub async fn give_secrets(
        &self,
        model: &RecordId,
        secrets: &[(String, String)],
    ) -> Result<(), Refusal> {
        let mut input = String::new();
        for (name, value) in secrets {
            input.push_str(&format!("{name}={value}\n"));
        }
        // An empty line stands between the two files, and no variable is one.
        input.push('\n');
        for (_, value) in secrets {
            input.push_str(&format!("s/{}/[secret]/g\n", as_pattern(value)));
        }
        let body = format!("{}\n{GIVE}", at(model));
        if self.asks(&body, input.into_bytes()).await?.trim() == "kept" {
            return Ok(());
        }
        Err(Refusal::new(
            Cause::NotHealthy,
            format!(
                "{} could not take the secrets of the model",
                clean(&self.record.name)
            ),
            "Look at its disk: anyrig exec <server> -- df -h",
        ))
    }

    /// Removes what a model left on a server that stays: its container, because that is a child of Docker and not of the
    /// job, and its secrets.
    pub async fn forget_model(
        &self,
        model: &RecordId,
        docker: Option<Docker>,
    ) -> Result<(), Refusal> {
        let name = container(model);
        let remove = docker.map(Docker::word).map_or_else(
            || "true".to_owned(),
            |docker| {
                format!(
                    "{docker} rm -f {name} >/dev/null 2>&1\nleft=$({docker} ps -aq --filter name=^{name}$) && [ -z \
                     \"$left\" ]"
                )
            },
        );
        let body = format!("{}\n{remove} && rm -rf \"$its\" && echo gone", at(model));
        if self.asks(&body, Vec::new()).await?.trim() == "gone" {
            return Ok(());
        }
        let id = &self.record.id;
        Err(Refusal::new(
            Cause::CannotTell,
            format!("The container {name} may still run on server {id}"),
            format!("End the server: anyrig down {id}"),
        ))
    }

    /// The exact image that runs, so that a new start takes the same one also when its name means another by then.
    pub async fn image_of(&self, model: &RecordId, docker: Docker) -> Option<String> {
        let (docker, name) = (docker.word(), container(model));
        let body = format!(
            "i=$({docker} inspect --format '{{{{.Image}}}}' {name} 2>/dev/null) && {docker} image inspect --format \
             '{{{{index .RepoDigests 0}}}}' \"$i\" 2>/dev/null"
        );
        let said = self.asks(&body, Vec::new()).await.ok()?;
        let digest = said.trim();
        digest.contains("@sha256:").then(|| digest.to_owned())
    }
}

fn at(model: &RecordId) -> String {
    format!("its=${{HOME:?}}/.anyrig/serve/{}", word(model.as_str()))
}

/// The value as sed looks for it, with no sign that means something else there.
fn as_pattern(value: &str) -> String {
    let mut out = String::new();
    for letter in value.chars() {
        if matches!(letter, '\\' | '/' | '.' | '*' | '[' | ']' | '^' | '$') {
            out.push('\\');
        }
        out.push(letter);
    }
    out
}

const CAN: &str = r#"nvidia-smi -L >/dev/null 2>&1 && echo "gpu yes" || echo "gpu no"
if ! command -v docker >/dev/null 2>&1; then echo "docker missing"
elif r=$(docker info --format '{{json .Runtimes}}' 2>/dev/null); then echo "docker user"; echo "runtimes $r"
elif r=$(sudo -n docker info --format '{{json .Runtimes}}' 2>/dev/null); then echo "docker root"; echo "runtimes $r"
else echo "docker refused"; fi"#;

const LISTENS: &str =
    "[ -r /proc/net/tcp ] && echo readable; cat /proc/net/tcp /proc/net/tcp6 2>/dev/null; :";

/// Each file is there whole or not at all, and `hide` first: without it nothing may ever be printed.
const GIVE: &str = r#"umask 077
mkdir -p "$its" && chmod 700 "$its" && : >"$its/env.new" && : >"$its/hide.new" || exit 0
to=env
while IFS= read -r one; do
  if [ -z "$one" ]; then to=hide; continue; fi
  printf '%s\n' "$one" >>"$its/$to.new" || exit 0
done
[ "$to" = hide ] && mv "$its/hide.new" "$its/hide" && mv "$its/env.new" "$its/env" && echo kept"#;

fn reach(said: &str, port: u16) -> Option<Reach> {
    let port = format!("{port:04X}");
    let addresses = said.lines().filter_map(|line| {
        let words: Vec<_> = line.split_whitespace().collect();
        let (local, state) = (words.get(1)?, words.get(3)?);
        let (address, its) = local.split_once(':')?;
        // 0A is a port that waits for connections.
        (*state == "0A" && its == port).then_some(address)
    });
    let mut found = None;
    for address in addresses {
        if !is_loopback(address) {
            return Some(Reach::Others);
        }
        found = Some(Reach::Itself);
    }
    found
}

/// The kernel writes each group of four bytes the other way round.
fn is_loopback(address: &str) -> bool {
    match address.len() {
        8 => address.ends_with("7F"),
        32 => {
            address == "00000000000000000000000001000000"
                || (address.starts_with("0000000000000000FFFF0000") && address.ends_with("7F"))
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests;
