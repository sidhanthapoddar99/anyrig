//! What anyrig asks the server of a model: whether it can run one, and who can reach its port.

use anyrig_access::{Host, quoted};
use anyrig_types::cause::{Cause, Refusal};

use crate::model::{Model, Runs};

/// How Docker is reached there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Docker {
    AsUser,
    /// The user may not use it, and root may without a password.
    AsRoot,
}

fn refused(host: &Host<'_>, what: &str, fix: &str) -> Refusal {
    Refusal::new(
        Cause::Unsupported,
        format!("Server {} cannot run this model: {what}", host.record.id),
        fix,
    )
}

/// Looks before the model starts. An image needs a GPU, Docker and Docker's way to the GPU. A command says itself
/// what it needs. anyrig installs none of it, because that takes long on a GPU that is paid for and differs for
/// each system.
pub(super) async fn check(host: &Host<'_>, model: &Model) -> Result<Option<Docker>, Refusal> {
    let body = r#"nvidia-smi -L >/dev/null 2>&1 && echo "gpu yes" || echo "gpu no"
if ! command -v docker >/dev/null 2>&1; then echo "docker missing"
elif r=$(docker info --format '{{json .Runtimes}}' 2>/dev/null); then echo "docker user"; echo "runtimes $r"
elif r=$(sudo -n docker info --format '{{json .Runtimes}}' 2>/dev/null); then echo "docker root"; echo "runtimes $r"
else echo "docker refused"; fi"#;
    let said = host.aside(body, None).await?;
    let fact = |name: &str| {
        let line = said.lines().find_map(|line| line.strip_prefix(name));
        line.map(str::trim).unwrap_or_default()
    };
    if listens(host, model.port).await?.is_some() {
        return Err(refused(
            host,
            &format!("its port {} is in use already", model.port),
            "Name another one with --port",
        ));
    }
    if !matches!(model.runs, Runs::Image { .. }) {
        return Ok(None);
    }
    if fact("gpu ") != "yes" {
        return Err(refused(
            host,
            "nvidia-smi does not answer, so it has no GPU or no driver",
            "Choose a type with a GPU and a machine image with the NVIDIA driver",
        ));
    }
    let docker = match fact("docker ") {
        "user" => Docker::AsUser,
        "root" => Docker::AsRoot,
        "refused" => {
            return Err(refused(
                host,
                "its user may not use Docker, or Docker does not run",
                "Choose a machine image on which Docker runs, or start the model with its own command",
            ));
        }
        _ => {
            return Err(refused(
                host,
                "it has no Docker, as on a server that is a container itself",
                "Choose a machine image with Docker, or start the model with its own command and no --image",
            ));
        }
    };
    if !fact("runtimes ").contains("\"nvidia\"") {
        return Err(refused(
            host,
            "its Docker has no way to the GPU",
            "Choose a machine image with the NVIDIA Container Toolkit",
        ));
    }
    Ok(Some(docker))
}

/// Who can reach a port that something listens on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Reach {
    /// Only the server itself.
    Itself,
    Others,
}

/// Who can reach this port of the server. Nothing when nobody listens on it. The kernel's own list says it, so no
/// tool has to be there.
pub(super) async fn listens(host: &Host<'_>, port: u16) -> Result<Option<Reach>, Refusal> {
    let body =
        "[ -r /proc/net/tcp ] && echo readable; cat /proc/net/tcp /proc/net/tcp6 2>/dev/null; :";
    let said = host.aside(body, None).await?;
    if !said.starts_with("readable") {
        return Err(Refusal::new(
            Cause::CannotTell,
            format!(
                "Server {} does not say who can reach its ports",
                host.record.id
            ),
            "Choose a machine image with Linux",
        ));
    }
    Ok(reach(&said, port))
}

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

/// The words that run the model on the server. No secret stands in them: Docker takes a variable that is named
/// without a value from its own environment.
pub(super) fn words(model: &Model, container: &str, docker: Option<Docker>) -> Vec<String> {
    let Runs::Image {
        name,
        digest,
        words,
    } = &model.runs
    else {
        let Runs::Command { words } = &model.runs else {
            return Vec::new();
        };
        return words.clone();
    };
    let port = model.port;
    let mut all: Vec<String> = Vec::new();
    if docker == Some(Docker::AsRoot) {
        all.extend(["sudo".to_owned(), "-n".to_owned()]);
        if !model.secrets.is_empty() {
            all.push(format!("--preserve-env={}", model.secrets.join(",")));
        }
    }
    let run = "docker run --rm --name";
    all.extend(run.split(' ').map(ToOwned::to_owned));
    all.push(container.to_owned());
    let gpu = "--runtime nvidia --gpus all --ipc=host -p";
    all.extend(gpu.split(' ').map(ToOwned::to_owned));
    // Without an address Docker would open the port to everybody.
    all.push(format!("127.0.0.1:{port}:{port}"));
    for secret in &model.secrets {
        all.extend(["--env".to_owned(), secret.clone()]);
    }
    all.push(digest.as_ref().unwrap_or(name).clone());
    all.extend(words.iter().cloned());
    all
}

fn docker_word(docker: Docker) -> &'static str {
    match docker {
        Docker::AsUser => "docker",
        Docker::AsRoot => "sudo -n docker",
    }
}

/// Removes the container, because it is a child of Docker and not of the work that started it.
pub(super) async fn remove(
    host: &Host<'_>,
    container: &str,
    docker: Docker,
) -> Result<(), Refusal> {
    let word = docker_word(docker);
    let name = quoted(container);
    let body = format!(
        "{word} rm -f {name} >/dev/null 2>&1; {word} ps -aq --filter name=^{container}$ && echo asked"
    );
    let said = host.aside(&body, None).await?;
    if said.trim() == "asked" {
        return Ok(());
    }
    Err(Refusal::new(
        Cause::CannotTell,
        format!(
            "The container {container} may still run on server {}",
            host.record.id
        ),
        format!("End the server: anyrig down {}", host.record.id),
    ))
}

/// The exact image that runs, so that a new start takes the same one also when its name means another by then.
pub(super) async fn digest(host: &Host<'_>, container: &str, docker: Docker) -> Option<String> {
    let word = docker_word(docker);
    let name = quoted(container);
    let body = format!(
        "i=$({word} inspect --format '{{{{.Image}}}}' {name} 2>/dev/null) && {word} image inspect --format \
         '{{{{index .RepoDigests 0}}}}' \"$i\" 2>/dev/null"
    );
    let said = host.aside(&body, None).await.ok()?;
    let digest = said.trim();
    digest.contains("@sha256:").then(|| digest.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "readable\n  sl  local_address rem_address   st tx_queue rx_queue\n";

    #[test]
    fn a_port_that_others_can_reach_is_told_from_one_of_the_server_itself() {
        let line = |address: &str, state: &str| {
            format!("{HEAD}   0: {address} 00000000:0000 {state} 00000000:00000000\n")
        };
        assert_eq!(
            reach(&line("0100007F:1F40", "0A"), 8000),
            Some(Reach::Itself)
        );
        assert_eq!(
            reach(&line("00000000:1F40", "0A"), 8000),
            Some(Reach::Others)
        );
        assert_eq!(reach(&line("0100007F:1F40", "01"), 8000), None);
        assert_eq!(reach(&line("00000000:1F41", "0A"), 8000), None);
        let six = "00000000000000000000000000000000:1F40";
        assert_eq!(reach(&line(six, "0A"), 8000), Some(Reach::Others));
        let own = "00000000000000000000000001000000:1F40";
        assert_eq!(reach(&line(own, "0A"), 8000), Some(Reach::Itself));
        // One closed door does not hide an open one.
        let both = line("0100007F:1F40", "0A") + "   1: 0A00000A:1F40 00000000:0000 0A 0:0\n";
        assert_eq!(reach(&both, 8000), Some(Reach::Others));
    }
}
