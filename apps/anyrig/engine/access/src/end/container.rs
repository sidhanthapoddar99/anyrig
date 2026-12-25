//! The end of a rented container, which has no systemd. Its first process is the timer, and at the time it asks
//! the provider to end it. The server's halves are `container.sh`, which is that process, and `inside.sh`, which
//! reads and moves the end over ssh.
//!
//! Only what that process says of itself counts as a proof: that it lives, which moment it goes by, and that the
//! provider's own test of the end went well a short while ago.

use anyrig_base::clock::Clock;
use anyrig_provider_contract::{Inside, Keys};
use anyrig_types::{cause::Refusal, id::RecordId};
use base64::{Engine, engine::general_purpose::STANDARD};
use jiff::{SignedDuration, Timestamp};

use super::not_proved;
use crate::{Access, script::word};

const FIRST_PROCESS: &str = include_str!("container.sh");
const SCRIPT: &str = include_str!("inside.sh");
/// How far the server's clock may be from this one. Its end is late by as much.
const OFF: SignedDuration = SignedDuration::from_mins(1);
/// How long ago the first process may have looked at its end. It does so every few seconds, and a call to the
/// provider holds it up for half a minute at most.
const SILENT: SignedDuration = SignedDuration::from_mins(2);
/// How old the last good test of the end may be. The next one comes every five minutes.
const TESTED: SignedDuration = SignedDuration::from_mins(15);

/// What a container runs as its first process, as one text for `sh`. It sets the end, tries whether the end would
/// work, and only then takes the keys and opens ssh.
///
/// Without an end the provider holds one itself, and the process only takes the keys and keeps ssh open.
///
/// The text stands in the data of the start, so it holds no secret but the first host key.
pub fn container_boot(server: &RecordId, keys: &Keys, end: Option<(Timestamp, Inside)>) -> String {
    let nothing = Inside {
        test: "exit 1",
        end: "exit 1",
    };
    // What is less than a second is left out, so the server never ends too late.
    let second = end.map(|(end, _)| end.as_second().to_string());
    let inside = end.map_or(nothing, |(_, inside)| inside);
    let words = [
        server.as_str().to_owned(),
        second.unwrap_or_default(),
        keys.login.clone(),
        STANDARD.encode(&keys.host),
    ];
    let words: Vec<_> = words.iter().map(|one| word(one)).collect();
    // The comments stay here, because some providers take only a short text.
    let lines = FIRST_PROCESS.lines().map(str::trim_start);
    let lines: Vec<_> = lines
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .collect();
    format!(
        "set -- {}\nwould_end() (\n{}\n)\nask_end() (\n{}\n)\n{}\n",
        words.join(" "),
        inside.test.trim(),
        inside.end.trim(),
        lines.join("\n")
    )
}

impl Access {
    /// The moment at which the container asks the provider to end it. Its first process has to go by exactly
    /// that one, and its last test of the call has to be a good one. Anything else is a refusal that says what
    /// is wrong.
    pub async fn called_end(&self, clock: &dyn Clock) -> Result<Timestamp, Refusal> {
        let from = clock.now();
        let said = self.inside_step(&["look", self.server.as_str()]).await?;
        let look = Look::read(&said)
            .ok_or_else(|| not_proved("what it says about its end cannot be read"))?;
        look.end(&self.server, from, clock.now())
            .map_err(not_proved)
    }

    /// Gives the container a later end. Until its first process has read that one, it goes by the old one. Whether
    /// it was moved is for [`Access::called_end`] to say.
    pub async fn move_called_end(&self, end: Timestamp) -> Result<(), Refusal> {
        let second = end.as_second().to_string();
        let words = ["move", self.server.as_str(), &second];
        self.inside_step(&words).await.map(drop)
    }

    async fn inside_step(&self, words: &[&str]) -> Result<String, Refusal> {
        self.root_step(SCRIPT, words)
            .await?
            .map_err(|why| not_proved(format!("setting or reading its end failed: {why}")))
    }
}

/// What the container says about its end.
#[derive(Debug, PartialEq, Eq)]
struct Look {
    clock: Timestamp,
    server: String,
    /// The moment in its file.
    end: Timestamp,
    /// Nothing while its first process is not the one that the start named.
    timer: Option<Timer>,
}

/// What the first process says of itself.
#[derive(Debug, PartialEq, Eq)]
struct Timer {
    /// When it last looked at the file.
    looked: Timestamp,
    /// The moment that it goes by.
    end: Timestamp,
    /// When the provider last showed that it would take the call.
    tested: Timestamp,
}

impl Look {
    /// Nothing when any part of the answer is missing or is something else than it should be.
    fn read(said: &str) -> Option<Self> {
        let mut lines = said.lines();
        let mut line = |name: &str| lines.next()?.strip_prefix(name)?.strip_prefix(' ');
        let clock = moment(line("clock")?)?;
        let server = line("server")?.to_owned();
        let end = moment(line("end")?)?;
        let timer = match line("timer")? {
            "none" => None,
            said => {
                let all: Option<Vec<_>> = said.split(' ').map(moment).collect();
                let [looked, end, tested] = all?.try_into().ok()?;
                Some(Timer {
                    looked,
                    end,
                    tested,
                })
            }
        };
        let is_whole = lines.next() == Some("done") && lines.next().is_none();
        is_whole.then_some(Self {
            clock,
            server,
            end,
            timer,
        })
    }

    /// The one moment at which it ends, or why nobody can be certain of one. The question was asked and answered
    /// between these two moments.
    fn end(&self, server: &RecordId, from: Timestamp, to: Timestamp) -> Result<Timestamp, String> {
        if self.server != server.as_str() {
            return Err(format!("it says that it is server {:?}", self.server));
        }
        if self.clock < from - OFF || self.clock > to + OFF {
            return Err(format!(
                "its clock says {}, and here it is {to}",
                self.clock
            ));
        }
        let Some(timer) = &self.timer else {
            return Err("the process that ends it does not run".to_owned());
        };
        if timer.end != self.end {
            return Err(format!(
                "it still goes by {}, and {} stands in its file",
                timer.end, self.end
            ));
        }
        let ago = |then: Timestamp| self.clock.duration_since(then).abs();
        if ago(timer.looked) > SILENT {
            return Err(format!(
                "the process that ends it last looked at the time at {}",
                timer.looked
            ));
        }
        if ago(timer.tested) > TESTED {
            return Err(format!(
                "the provider last showed at {} that it could end itself",
                timer.tested
            ));
        }
        Ok(self.end)
    }
}

fn moment(second: &str) -> Option<Timestamp> {
    let is_plain = !second.is_empty() && second.bytes().all(|byte| byte.is_ascii_digit());
    Timestamp::from_second(is_plain.then(|| second.parse().ok())??).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SERVER: &str = "rec_00000000000000000000000000";
    const SAID: &str = "clock 1767225600\nserver rec_00000000000000000000000000\nend 1767240000\n\
                        timer 1767225595 1767240000 1767225400\ndone\n";

    fn end(said: &str) -> Result<i64, String> {
        let now = "2026-01-01T00:00:00Z".parse().expect("a time");
        let look = Look::read(said).ok_or("unreadable")?;
        let end = look.end(&SERVER.parse().expect("an ID"), now, now);
        end.map(Timestamp::as_second)
    }

    #[test]
    fn only_a_living_process_with_a_good_test_is_an_end() {
        assert_eq!(end(SAID), Ok(1_767_240_000));
        for (from, to, says) in [
            ("clock 1767225600", "clock 1767225700", "its clock says"),
            ("rec_0", "rec_1", "it says that it is server"),
            ("end 1767240000", "end 1767250000", "it still goes by"),
            ("timer 1767225595", "timer 1767225000", "last looked"),
            (" 1767225400", " 1767220000", "last showed"),
            ("end 1767240000", "end 1767240000\n1", "unreadable"),
            ("end 1767240000", "end ", "unreadable"),
            ("end 1767240000", "end -1", "unreadable"),
            ("done\n", "", "unreadable"),
            ("done\n", "done\nmore\n", "unreadable"),
        ] {
            let why = end(&SAID.replacen(from, to, 1)).expect_err(to);
            assert!(why.contains(says), "{from} is {to}: {why}");
        }
        let none = SAID.replace("timer 1767225595 1767240000 1767225400", "timer none");
        assert!(end(&none).expect_err("none").contains("does not run"));
    }

    #[test]
    fn the_first_process_gets_its_end_and_no_secret_but_the_first_host_key() {
        let keys = Keys {
            login: "ssh-ed25519 AAAA anyrig".to_owned(),
            host: "-----BEGIN KEY-----\nsecret\n-----END KEY-----\n".to_owned(),
        };
        let inside = Inside {
            test: "exit 0",
            end: "exit 1",
        };
        let at = "2026-01-01T04:00:00.9Z".parse().expect("a time");
        let text = container_boot(&SERVER.parse().expect("an ID"), &keys, Some((at, inside)));
        let first = format!("set -- '{SERVER}' '1767240000' 'ssh-ed25519 AAAA anyrig' '");
        assert!(text.starts_with(&first), "{text}");
        assert!(!text.contains("secret") && text.contains(&STANDARD.encode(&keys.host)));
        assert!(text.contains("would_end() (\nexit 0\n)\nask_end() (\nexit 1\n)\n"));
        assert!(!text.contains("\n#"));
        let read = std::process::Command::new("sh")
            .args(["-n", "-c", &text])
            .status();
        assert!(read.expect("sh starts").success());
    }
}
