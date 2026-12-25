//! A command in a container on the server. docker there does it, and anyrig installs nothing.
//!
//! A login for the image's registry goes to the server over the input of `ssh`, into a folder that only root reads and
//! that is gone before the command begins. It stands in no command line, no record and no log.

use std::{ffi::OsString, io::Cursor};

use anyrig_base::random;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    words::clean,
};

use crate::{Ends, Host, Ran, Wanted, script, step::Kept};
use anyrig_base::stop::Asked;

const FETCH: &str = include_str!("fetch.sh");
/// Digests and one word more.
const MOST: usize = 64 * 1024;

/// Runs what follows it as root, with the folder it is in and the home.
const AS_ROOT: &str = "r='sudo -n'; [ \"$(id -u)\" = 0 ] && r=\nexec $r sh -c \"$0\" anyrig \"$PWD\" \"$HOME\" \"$@\"";
/// The job's folder stands at the same path inside. The home never does, because it holds the server's keys.
/// `--init` hands a signal on to the command, so ending the run ends it.
const RUN: &str = r#"d=$1 h=$2 n=$3 i=$4 g=$5
shift 5
set -- "$i" "$@"
[ "$d" = "$h" ] || set -- --mount "type=bind,src=$d,dst=$d" --workdir "$d" "$@"
[ -z "$g" ] || set -- --gpus all "$@"
exec docker run --rm --init --interactive --pull never --name "$n" "$@""#;
const CLEAR: &str = r#"docker rm --force "$1" >/dev/null 2>&1
[ -z "$(docker ps --all --quiet --filter "name=^/$1$")" ] || { echo "anyrig: it is still there" >&2; exit 1; }"#;

/// A login for a registry, for as long as one fetch takes.
pub struct Pass<'p> {
    pub registry: &'p str,
    pub user: &'p str,
    pub password: &'p str,
}

/// An image that is on the server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Container {
    /// With its digest, because a tag can name another image tomorrow.
    pub image: String,
    /// Whether the server shows a GPU. Then the container gets all of them.
    has_gpus: bool,
    /// The name that docker knows it by, to end it if the connection breaks.
    name: String,
}

impl Container {
    /// What runs on the server.
    pub(crate) fn words(&self, command: &[OsString]) -> Vec<OsString> {
        let gpus = if self.has_gpus { "all" } else { "" };
        let mut words: Vec<_> = ["sh", "-c", AS_ROOT, RUN, &self.name, &self.image, gpus]
            .map(OsString::from)
            .into();
        words.extend(command.iter().cloned());
        words
    }

    /// The same for the record, as a person would write it.
    pub(crate) fn text(&self, command: Vec<String>) -> Vec<String> {
        let mut words = vec!["docker".to_owned(), "run".to_owned(), self.image.clone()];
        words.extend(command);
        words
    }
}

/// The name of an image without its tag and its digest.
fn repository(image: &str) -> &str {
    let name = image.split('@').next().unwrap_or(image);
    match name.rsplit_once(':') {
        // A colon before a slash is a port.
        Some((name, tag)) if !tag.contains('/') => name,
        _ => name,
    }
}

/// The digest of this image among what docker says of it, which can name several repositories.
fn with_digest(image: &str, said: &str) -> Option<String> {
    let name = repository(image);
    let mut all = said
        .lines()
        .filter_map(|line| line.trim().split_once("@sha256:"));
    let its = all.clone().find(|(repository, _)| *repository == name);
    let (_, digest) = its.or_else(|| all.next())?;
    let is_whole = digest.len() == 64 && digest.bytes().all(|byte| byte.is_ascii_hexdigit());
    is_whole.then(|| format!("{name}@sha256:{digest}"))
}

/// The refusal where no ssh reaches the server. Such a session is a container itself, with no docker in it.
fn no_containers(server: &RecordId) -> Refusal {
    Refusal::new(
        Cause::NoContainers,
        format!(
            "Server {server} is a session without docker, so nothing can run in a container there"
        ),
        "Run the command there without an image, or start a server of another provider for it",
    )
}

impl Host<'_> {
    /// Refuses a server on which anyrig runs no container, by its record alone and before anybody is asked.
    ///
    /// On an own server a container would belong to docker's service there. anyrig could then never say that nothing of
    /// a run is left, and it has to say that before it calls such a run over.
    pub fn can_hold_containers(&self) -> Result<(), Refusal> {
        if self.is_own() {
            return Err(Refusal::new(
                Cause::NoContainers,
                format!(
                    "{} is your own server, and anyrig runs no container there, because it could not say whether \
                     something of it is left",
                    clean(&self.record.name)
                ),
                "Run docker there yourself, as the command: -- docker run --rm IMAGE COMMAND",
            ));
        }
        match self.record.server() {
            Some(server) if server.is_linked => Err(no_containers(&self.record.id)),
            _ => Ok(()),
        }
    }

    /// Brings the image to the server, with this login when its registry needs one.
    pub async fn fetch_image(
        &self,
        image: &str,
        pass: Option<&Pass<'_>>,
    ) -> Result<Container, Refusal> {
        let name = clean(&self.record.name);
        // The first letter decides, because docker would read a dash as an option of its own.
        let is_plain = |one: char| one.is_ascii_alphanumeric() || "._-/:@".contains(one);
        if !image.chars().all(is_plain)
            || !image.starts_with(|one: char| one.is_ascii_alphanumeric())
        {
            return Err(Refusal::new(
                Cause::Usage,
                format!("{} is not the name of a container image", clean(image)),
                "Write it as docker does, such as ubuntu:24.04",
            ));
        }
        self.end()?;
        self.can_hold_containers()?;
        let access = self.over_ssh(no_containers).await?;
        let (registry, user) = pass.map_or(("", ""), |pass| (pass.registry, pass.user));
        let body = script::as_root(FETCH, &[image, registry, user]);
        let mut session = access.begin_step(&body).await?;
        let (out, err) = (Kept::new(MOST), Kept::errors());
        let password = pass.map_or("", |pass| pass.password).to_owned();
        session.go(
            Some(Box::new(Cursor::new(password.into_bytes()))),
            out.sink(),
            err.sink(),
        );
        if !session.ends().await {
            return Err(access.why(&session.said()));
        }
        let (out, said) = (out.take_text(), err.take_text());
        let Some(out) = out.strip_suffix(script::DONE) else {
            let lines = said.lines().map(str::trim).filter(|line| !line.is_empty());
            // docker says the reason before anyrig's own sentence.
            let why: Vec<_> = lines.map(clean).collect();
            let why = why[why.len().saturating_sub(2)..].join(". ");
            return Err(Refusal::new(
                Cause::NotFound,
                format!("Image {image} did not come to {name}: {why}"),
                "Check its name, and that it is public or in the registry of this server's own account",
            ));
        };
        if out.trim() == "none" {
            return Err(Refusal::new(
                Cause::NoContainers,
                format!(
                    "docker does not answer on {name}, so nothing can run in a container there"
                ),
                "Start the server from an image of yours with docker in it. anyrig installs nothing by itself",
            ));
        }
        let image = with_digest(image, out).ok_or_else(|| {
            Refusal::internal(format!(
                "docker on {name} did not say the digest of image {image}"
            ))
        })?;
        let number = random::bytes::<8>()?.map(|byte| format!("{byte:02x}"));
        Ok(Container {
            image,
            has_gpus: out.lines().any(|line| line.trim() == "gpus"),
            name: format!("anyrig-{}", number.concat()),
        })
    }

    /// Runs a command in it. The container goes with the command, also when the command was stopped.
    pub async fn run_in(
        &self,
        container: &Container,
        wanted: &Wanted<'_>,
        ends: Ends,
        asked: &Asked,
    ) -> Result<Ran, Refusal> {
        let wanted = Wanted {
            container: Some(container),
            ..*wanted
        };
        let ran = self.run(&wanted, ends, asked).await;
        let Err(mut why) = ran else {
            return ran;
        };
        // The end of docker's own program is not the end of the container, which belongs to its service.
        let cleared = match self.access().await {
            Ok(access) => access.root_step(CLEAR, &[&container.name]).await,
            Err(why) => Err(why),
        };
        if !matches!(cleared, Ok(Ok(_))) {
            why.fix = format!(
                "{}. Its container may still run there: end it with docker rm --force {}",
                why.fix, container.name
            );
        }
        Err(why)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_record_names_the_digest_and_not_the_tag() {
        let digest = "a".repeat(64);
        let said = format!(
            "other/one@sha256:{}\nhost:5000/team/trainer@sha256:{digest}\n",
            "b".repeat(64)
        );
        assert_eq!(
            with_digest("host:5000/team/trainer:v2", &said),
            Some(format!("host:5000/team/trainer@sha256:{digest}"))
        );
        assert_eq!(with_digest("trainer", "trainer@sha256:short"), None);
    }

    #[test]
    fn the_password_is_no_word_of_the_script() {
        let body = script::as_root(FETCH, &["image", "registry", "user"]);
        assert!(body.contains("--password-stdin"));
        assert!(!body.contains("--password "));
    }
}
