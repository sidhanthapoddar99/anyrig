//! Every call of `curl`. The server's answer comes on a marker line of this module's own, after what
//! `curl` fetched, so nothing is guessed from a page.

use crate::error::{Error, Result};
use crate::source::Source;
use std::io::{self, Write};
use std::path::Path;
use std::process::{Child, Command, Output, Stdio};

const ANSWER: &str = "anyrig-answer ";
/// `curl` found no such local file.
const NO_FILE: i32 = 37;

/// How long a transfer may take. A person waits for an update, and nobody waits for a quiet look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Patience {
    Long,
    Short,
}

/// The list of releases, or `None` when there is none. GitHub allows a caller with a token more
/// requests. The token goes to `curl` on its stdin, because every process can read another's
/// arguments.
pub(crate) fn list(source: &Source, patience: Patience) -> Result<Option<String>> {
    let mut curl = plain(source, &source.list, patience);
    let token = std::env::var("GITHUB_TOKEN").ok().filter(|token| {
        let plain = |byte: u8| byte.is_ascii_graphic() && byte != b'"' && byte != b'\\';
        source.github && !token.is_empty() && token.bytes().all(plain)
    });
    let Some(token) = token else {
        return answer(&source.list, curl.output());
    };
    let header = format!("header = \"Authorization: Bearer {token}\"\n");
    answer(&source.list, with_input(curl.args(["-K", "-"]), &header))
}

/// The text at `url`, or `None` when the server, or the disk, says that it is not there.
pub(crate) fn text(source: &Source, url: &str) -> Result<Option<String>> {
    answer(url, plain(source, url, Patience::Long).output())
}

/// Downloads `url` into `file`, with `curl`'s progress bar on stderr when `bar`.
pub(crate) fn download(source: &Source, url: &str, file: &Path, bar: bool) -> Result<()> {
    let mut curl = curl(source, 3, 900);
    curl.args(["-f", "-L", if bar { "--progress-bar" } else { "-sS" }])
        .arg("-o")
        .arg(file)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(if bar {
            Stdio::inherit()
        } else {
            Stdio::piped()
        });
    let done = curl.spawn().and_then(Child::wait_with_output);
    let done = done.map_err(|error| no_curl(&error))?;
    match done.status.success() {
        true => Ok(()),
        false => Err(unreadable(url, why(&done))),
    }
}

pub(crate) fn unreadable(what: &str, why: String) -> Error {
    Error::Unreadable {
        what: what.to_owned(),
        why,
    }
}

fn plain(source: &Source, url: &str, patience: Patience) -> Command {
    let mut curl = match patience {
        Patience::Long => curl(source, 3, 60),
        Patience::Short => curl(source, 0, 5),
    };
    curl.args(["-sS", "-L", "-w"])
        .arg(format!("\n{ANSWER}%{{http_code}}\n"))
        .arg(url)
        .stdin(Stdio::null());
    curl
}

fn curl(source: &Source, tries: u32, seconds: u32) -> Command {
    let mut curl = Command::new("curl");
    if source.github {
        curl.args(["--proto", "=https"]);
    }
    if tries > 0 {
        curl.arg("--retry").arg(tries.to_string());
    }
    curl.args(["--connect-timeout", "10", "--max-time"])
        .arg(seconds.to_string());
    curl
}

fn with_input(command: &mut Command, input: &str) -> io::Result<Output> {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        // A `curl` that ended early says why itself.
        drop(stdin.write_all(input.as_bytes()));
    }
    child.wait_with_output()
}

fn answer(url: &str, done: io::Result<Output>) -> Result<Option<String>> {
    let done = done.map_err(|error| no_curl(&error))?;
    if done.status.code() == Some(NO_FILE) {
        return Ok(None);
    }
    if !done.status.success() {
        return Err(unreadable(url, why(&done)));
    }
    let said = String::from_utf8_lossy(&done.stdout);
    let (body, status) = said.rsplit_once(&format!("\n{ANSWER}")).unwrap_or(("", ""));
    match status.trim() {
        // A local file has no status of its own.
        "200" | "000" => Ok(Some(body.to_owned())),
        "404" => Ok(None),
        status @ ("403" | "429") => Err(unreadable(
            url,
            format!(
                "the server answered {status}. GitHub allows few requests an hour without a \
                 token, so try again later or set GITHUB_TOKEN"
            ),
        )),
        status => Err(unreadable(url, format!("the server answered {status}"))),
    }
}

/// What `curl` said of its failure, or how it ended when its words went to the terminal.
fn why(done: &Output) -> String {
    let said = String::from_utf8_lossy(&done.stderr);
    match said.trim() {
        "" => format!("curl ended with {}", done.status),
        said => said.to_owned(),
    }
}

fn no_curl(error: &io::Error) -> Error {
    unreadable(
        "the list of releases",
        format!("curl could not start: {error}"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn has(command: &Command, word: &str) -> bool {
        command.get_args().any(|arg| arg == word)
    }

    #[test]
    fn github_is_read_over_https_alone_and_a_quiet_look_asks_once() {
        let github = plain(&Source::github(), "https://h", Patience::Long);
        assert!(has(&github, "=https") && has(&github, "--retry"));
        let folder = plain(&Source::at("/r"), "file:///r", Patience::Short);
        assert!(!has(&folder, "=https") && !has(&folder, "--retry"));
    }
}
