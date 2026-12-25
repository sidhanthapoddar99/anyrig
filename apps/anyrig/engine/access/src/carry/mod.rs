//! Moving files between a bucket and a server, or this computer. Both sides run the same script with the machine's
//! own `curl`, so there is one way to move a file and one place that checks whether it is whole.
//!
//! A server never gets a login. It gets addresses that open one file each for a short time, and they go over ssh's
//! input: on a command line every user there could read them. They stand in no record, no log and no error.

use std::{
    ffi::OsStr,
    fs::File,
    io::{Cursor, Write},
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    process::Stdio,
    thread,
};

use anyrig_provider_contract::Link;
use anyrig_types::{
    cause::{Cause, Refusal},
    words::clean,
};
use tokio::process::Command;

use crate::{
    Host,
    copy::{
        folder::{begins_anywhere, from_the_last},
        names,
    },
    step::Kept,
};

const SCRIPT: &str = include_str!("carry.sh");
/// What the script prints last when it came to its end.
const DONE: &[u8] = b"done\n";
/// The most that it may say. A list of a million files is shorter.
const MOST: usize = 256 * 1024 * 1024;

/// Where the files are, beside the bucket.
#[derive(Clone, Copy)]
pub enum Carrier<'a> {
    Here,
    Server(&'a Host<'a>),
}

/// One thing to do there. The caller's number comes back with what came of it.
#[derive(Clone, Debug)]
pub enum Errand {
    /// What lies below a folder. It stands alone, because its answer has no end otherwise.
    List(PathBuf),
    /// The SHA-256 of a file.
    Sum(PathBuf),
    /// Sends a file, or so many MiB of it from a MiB on.
    Put {
        file: PathBuf,
        part: Option<(u64, u64)>,
        link: Link,
    },
    /// Fetches a file of exactly so many bytes to a new place.
    Get {
        file: PathBuf,
        bytes: u64,
        link: Link,
    },
    /// Reads what the bucket holds as this file, which has so many bytes, and gives its SHA-256. It is kept nowhere.
    Check {
        file: PathBuf,
        bytes: u64,
        link: Link,
    },
    /// Gives a folder its name, where nothing is in the way.
    Place {
        from: PathBuf,
        to: PathBuf,
    },
    Drop(PathBuf),
}

/// What came of an errand.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Moved {
    /// The provider's mark for what was sent. Some providers give none.
    Put(String),
    /// The SHA-256 of a file that was read, fetched or read back.
    Sum(String),
    Placed,
}

/// A file that is there, by its path below the folder that was asked about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub path: PathBuf,
    pub bytes: u64,
    /// When it was changed, as the machine writes it. It is only compared with itself.
    pub changed: String,
}

/// What lies in a folder.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listing {
    /// Whether the place is a file itself. A folder can hold a single file with its own name.
    pub is_file: bool,
    pub files: Vec<Found>,
    /// The files that may hold secrets, by their paths. They are never copied.
    pub secrets: Vec<String>,
}

/// Whether a file of this name may be written there, and whether it may hold secrets. A name from a bucket or a
/// server is somebody else's word.
pub fn may_be_copied(path: &Path) -> Result<bool, Refusal> {
    if names::stays_inside(path) {
        return Ok(!names::holds_a_secret(path));
    }
    Err(Refusal::new(
        Cause::UnsafeCopy,
        format!(
            "A name in it leads out of the folder: {}",
            clean(&path.to_string_lossy())
        ),
        "Look at what is in there",
    ))
}

/// A path as the script reads it, in one line.
fn escaped(path: &OsStr) -> String {
    let mut line = String::new();
    for byte in path.as_bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'/' | b'.' | b'_' | b'-' => {
                line.push(char::from(*byte));
            }
            _ => line.push_str(&format!("\\0{byte:03o}")),
        }
    }
    line
}

/// A link as lines of curl's config. A character that could end a line there is refused, because what stands behind
/// it would be another option.
fn config(link: &Link) -> Result<String, Refusal> {
    let bad = || Refusal::internal("The provider gave an address that cannot be used");
    let quoted = |text: &str| {
        if text.chars().any(char::is_control) {
            return Err(bad());
        }
        Ok(text.replace('\\', "\\\\").replace('"', "\\\""))
    };
    // Whoever hears an address can use it, so it goes only over TLS. A stand-in on this computer has none.
    let is_safe = link.url.starts_with("https://") || link.url.starts_with("http://127.0.0.1:");
    if !is_safe {
        return Err(bad());
    }
    let mut text = format!(
        "url = \"{}\"\nproto = \"=http,https\"\ngloboff\n",
        quoted(&link.url)?
    );
    if link.url.starts_with("https://") {
        text = text.replace("=http,https", "=https");
    }
    for (name, value) in &link.headers {
        text.push_str(&format!(
            "header = \"{}: {}\"\n",
            quoted(name)?,
            quoted(value)?
        ));
    }
    text.push_str(".\n");
    Ok(text)
}

impl Errand {
    fn lines(&self, number: usize) -> Result<String, Refusal> {
        let path = |path: &PathBuf| escaped(path.as_os_str());
        Ok(match self {
            Self::List(folder) => format!("list\n{number}\n{}\n", path(folder)),
            Self::Sum(file) => format!("sum\n{number}\n{}\n", path(file)),
            Self::Put { file, part, link } => {
                let (skip, many) = part.map_or_else(
                    || ("0".to_owned(), "all".to_owned()),
                    |(skip, many)| (skip.to_string(), many.to_string()),
                );
                let link = config(link)?;
                format!("put\n{number}\n{}\n{skip}\n{many}\n{link}", path(file))
            }
            Self::Get { file, bytes, link } => {
                format!("get\n{number}\n{}\n{bytes}\n{}", path(file), config(link)?)
            }
            Self::Check { file, bytes, link } => {
                format!(
                    "check\n{number}\n{}\n{bytes}\n{}",
                    path(file),
                    config(link)?
                )
            }
            Self::Place { from, to } => {
                format!("place\n{number}\n{}\n{}\n", path(from), path(to))
            }
            Self::Drop(folder) => format!("drop\n{number}\n{}\n", path(folder)),
        })
    }
}

impl Carrier<'_> {
    /// A path on that machine as somebody named it, in a way that no program takes for an option. On a server it
    /// begins where the one of a pull begins: in the folder of the last push, or in the folder of this computer on an
    /// own server, which the first use makes.
    pub async fn place(&self, path: &Path) -> Result<PathBuf, Refusal> {
        let begins_there = begins_anywhere(path.as_os_str());
        let whole = match self {
            Self::Here if path.is_absolute() => return Ok(path.to_owned()),
            Self::Here => return Ok(Path::new(".").join(path)),
            Self::Server(_) if begins_there => return Ok(path.to_owned()),
            Self::Server(host) => {
                let last = host.last_folder()?;
                let work = host
                    .work_folder()
                    .filter(|work| last.as_ref() == Some(work));
                if let Some(work) = work {
                    host.end()?;
                    host.access().await?.make_work_folder(&work).await?;
                }
                PathBuf::from(from_the_last(path.as_os_str(), last.as_deref()))
            }
        };
        Ok(match begins_anywhere(whole.as_os_str()) {
            true => whole,
            false => Path::new(".").join(whole),
        })
    }

    /// Does these errands one after another, and gives what came of each in the same order. The first one that fails
    /// ends it.
    pub async fn run(&self, errands: &[Errand]) -> Result<Vec<Option<Moved>>, Refusal> {
        let out = self.script(errands).await?;
        let out = String::from_utf8_lossy(&out).into_owned();
        let mut moved: Vec<Option<Moved>> = errands.iter().map(|_| None).collect();
        for line in out.lines() {
            let mut words = line.splitn(3, ' ');
            let (verb, number) = (words.next(), words.next());
            let its = words.next().unwrap_or_default().trim().to_owned();
            let slot = number.and_then(|number| number.parse::<usize>().ok());
            let Some(slot) = slot.and_then(|at| moved.get_mut(at)) else {
                continue;
            };
            *slot = match verb {
                Some("put") => Some(Moved::Put(its)),
                Some("sum" | "get" | "check") => Some(Moved::Sum(its)),
                Some("place") => Some(Moved::Placed),
                _ => None,
            };
        }
        Ok(moved)
    }

    /// The files below this folder, or the one file. Links are left out, because they lead anywhere.
    pub async fn list(&self, folder: &Path) -> Result<Listing, Refusal> {
        let out = self.script(&[Errand::List(folder.to_owned())]).await?;
        let cut = || broken("the list of the files was cut off");
        let out = out.strip_suffix(b"end\0").ok_or_else(cut)?;
        let folder = out.strip_prefix(b"folder\0");
        let mut listing = Listing {
            is_file: folder.is_none(),
            ..Listing::default()
        };
        let file = || out.strip_prefix(b"file\0").ok_or_else(cut);
        let out = folder.map_or_else(file, Ok)?;
        for one in out.split(|byte| *byte == 0).filter(|one| !one.is_empty()) {
            let mut words = one.splitn(3, |byte| *byte == b' ');
            let mut word = || words.next().ok_or_else(cut);
            let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
            let bytes = text(word()?).parse().map_err(|_| cut())?;
            let changed = text(word()?);
            let path = PathBuf::from(OsStr::from_bytes(word()?));
            if !may_be_copied(&path)? {
                listing.secrets.push(path.to_string_lossy().into_owned());
                continue;
            }
            listing.files.push(Found {
                path,
                bytes,
                changed,
            });
        }
        Ok(listing)
    }

    /// Runs the script with these errands, and gives what it printed before its last word.
    async fn script(&self, errands: &[Errand]) -> Result<Vec<u8>, Refusal> {
        let mut input = String::new();
        for (number, errand) in errands.iter().enumerate() {
            input.push_str(&errand.lines(number)?);
        }
        let (out, said) = match self {
            Self::Here => here(input).await?,
            Self::Server(host) => on(host, input).await?,
        };
        if let Some(out) = out.strip_suffix(DONE) {
            return Ok(out.to_vec());
        }
        let last = said
            .lines()
            .rev()
            .map(str::trim)
            .find(|line| !line.is_empty());
        let why = last.unwrap_or("it did not say why");
        Err(broken(&without_addresses(why)))
    }
}

/// `curl` can name the host that it did not reach, and never more than that may be shown.
fn without_addresses(text: &str) -> String {
    let words = text.split(' ').map(|word| {
        if word.contains("://") || word.contains('?') {
            "(an address)"
        } else {
            word
        }
    });
    clean(&words.collect::<Vec<_>>().join(" "))
}

fn broken(why: &str) -> Refusal {
    Refusal::new(
        Cause::CopyBroken,
        format!("The copy broke off: {}", why.trim_start_matches("anyrig: ")),
        "Ask for it again. What is whole there already is not sent twice",
    )
}

/// On this computer, in a plain shell.
async fn here(input: String) -> Result<(Vec<u8>, String), Refusal> {
    let not_begun = |e: std::io::Error| Refusal::internal(format!("sh could not be started: {e}"));
    let mut child = Command::new("sh")
        .args(["-c", SCRIPT, "anyrig"])
        .env("LC_ALL", "C")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(not_begun)?;
    let stdin = child.stdin.take();
    if let Some(stdin) = stdin {
        let mut pipe = File::from(stdin.into_owned_fd().map_err(not_begun)?);
        // On a thread of its own, because the script answers while it still reads. One that gave up takes no more,
        // and its own words say why.
        thread::spawn(move || pipe.write_all(input.as_bytes()));
    }
    let output = child.wait_with_output().await.map_err(not_begun)?;
    Ok((
        output.stdout,
        String::from_utf8_lossy(&output.stderr).into_owned(),
    ))
}

/// On a server, over its open connection.
async fn on(host: &Host<'_>, input: String) -> Result<(Vec<u8>, String), Refusal> {
    host.end()?;
    let access = host.access().await?;
    let mut session = access.begin_step(SCRIPT).await?;
    let (out, err) = (Kept::new(MOST), Kept::errors());
    let input = Box::new(Cursor::new(input.into_bytes()));
    session.go(Some(input), out.sink(), err.sink());
    if !session.ends().await {
        return Err(access.why(&session.said()));
    }
    Ok((out.take(), err.take_text()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(url: &str, header: &str) -> Link {
        Link {
            url: url.to_owned(),
            headers: vec![("x-one".to_owned(), header.to_owned())],
            until: jiff::Timestamp::UNIX_EPOCH,
        }
    }

    /// An address goes only over TLS, and nothing in it can become another option of curl.
    #[test]
    fn an_address_is_one_line_of_the_config_and_nothing_else() {
        let good = config(&link("https://a.example/k?s=\"1\"", "a\\b")).expect("lines");
        assert!(
            good.contains("url = \"https://a.example/k?s=\\\"1\\\"\"\n"),
            "{good}"
        );
        assert!(good.contains("proto = \"=https\"\n"), "{good}");
        assert!(good.contains("header = \"x-one: a\\\\b\"\n"), "{good}");
        for (url, header) in [
            ("http://a.example/k", "a"),
            ("file:///etc/passwd", "a"),
            ("https://a.example/\noutput = \"/etc/x\"", "a"),
            ("https://a.example/k", "a\noutput = \"/etc/x\""),
        ] {
            let why = config(&link(url, header)).expect_err(url);
            assert!(!why.message.contains("example"), "it shows no address");
        }
    }

    #[test]
    fn an_error_shows_no_address() {
        let said = without_addresses("curl: (22) no https://a.example/k?sig=secret there");
        assert_eq!(said, "curl: (22) no (an address) there");
    }

    #[test]
    fn a_path_is_one_line_whatever_is_in_it() {
        assert_eq!(escaped(OsStr::new("a b/c\n%")), "a\\0040b/c\\0012\\0045");
    }
}
