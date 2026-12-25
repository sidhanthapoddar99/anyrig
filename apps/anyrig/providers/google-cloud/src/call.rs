//! The calls to Google: with a token, read as JSON, and asked again where that is safe.

pub(crate) mod lists;
pub(crate) mod login;
pub(crate) mod operation;
pub(crate) mod refused;
pub(crate) mod words;

use std::time::Duration;

use anyrig_base::{
    budget::Bucket,
    clock::Clock,
    manners::{EVERYWHERE, Manners},
    random,
};
use anyrig_http::{Answer, Client, Lost, Request};
use anyrig_provider_contract::FailureKind;
use jiff::{SignedDuration, Timestamp};
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::call::{
    lists::shape,
    login::Login,
    refused::{Refused, refused, unreadable},
};

pub(crate) const COMPUTE: &str = "compute.googleapis.com";
/// Google names these two for Compute Engine and gives no numbers. These are low ones to begin with, and a refusal
/// empties the bucket, so a wrong one costs a pause.
pub(crate) const READS: Bucket = Bucket {
    name: "reads",
    size: 600,
    per_minute: 600,
};
const WRITES: Bucket = Bucket {
    name: "writes",
    size: 60,
    per_minute: 60,
};
/// Google counts requests by the minute, so within this time a count starts again.
const PATIENCE: Duration = Duration::from_secs(60);
const PAUSE: Duration = Duration::from_secs(1);
/// How often a request is sent again whose answer did not come.
const TRIES: u32 = 3;

pub(crate) struct Caller {
    pub(crate) client: Client,
    pub(crate) login: Login,
    pub(crate) clock: Box<dyn Clock>,
    pub(crate) manners: Manners,
}

/// When a request may be sent again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Again {
    /// It changes nothing.
    Reads,
    /// It changes something, and twice is the same as once: it names one thing by its number, or it carries a
    /// request ID that Google keeps apart.
    SameTwice,
    /// Only when Google says that it did not even look at it.
    WhenTooMany,
    /// Not even then. It is the start of a server, and only a person asks for a second one.
    Never,
}

/// It has no `Debug`, because the server's first key may stand in its body.
pub(crate) struct Ask<'a> {
    pub(crate) method: &'static str,
    pub(crate) host: &'a str,
    /// With the query, both encoded.
    pub(crate) path: String,
    /// The right that the call needs, by which a message names it.
    pub(crate) right: &'a str,
    pub(crate) headers: Vec<(&'static str, String)>,
    pub(crate) body: Vec<u8>,
    pub(crate) again: Again,
}

impl<'a> Ask<'a> {
    pub(crate) fn get(host: &'a str, path: String, right: &'a str) -> Self {
        Self {
            method: "GET",
            host,
            path,
            right,
            headers: Vec::new(),
            body: Vec::new(),
            again: Again::Reads,
        }
    }

    pub(crate) fn send(
        method: &'static str,
        host: &'a str,
        path: String,
        right: &'a str,
        body: &Value,
        again: Again,
    ) -> Self {
        Self {
            method,
            // Nothing to say is no body at all.
            body: match body {
                Value::Null => Vec::new(),
                body => body.to_string().into_bytes(),
            },
            headers: vec![("content-type", "application/json".to_owned())],
            again,
            ..Self::get(host, path, right)
        }
    }
}

impl Ask<'_> {
    fn bucket(&self) -> Option<&'static Bucket> {
        let is_read = self.method == "GET" || self.again == Again::Reads;
        (self.host == COMPUTE).then_some(if is_read { &READS } else { &WRITES })
    }
}

impl Caller {
    /// Sends one request in its turn, and tells everybody when there were too many.
    pub(crate) async fn politely(
        &self,
        bucket: Option<&Bucket>,
        sent: impl Future<Output = Result<Answer, Lost>>,
    ) -> Result<Answer, Lost> {
        self.manners.before(&*self.clock, EVERYWHERE, bucket).await;
        let answer = sent.await;
        // It says so in more than one way.
        let is_too_many =
            |answer: &Answer| !answer.is_good() && refused("", "", answer).is_too_many();
        if answer.as_ref().is_ok_and(is_too_many) {
            self.manners.refused(&*self.clock, EVERYWHERE, bucket).await;
        }
        answer
    }

    /// One request, sent again with longer and longer pauses while that is safe and may help.
    pub(crate) async fn ask(&self, ask: &Ask<'_>) -> Result<Answer, Refused> {
        let (mut pause, mut waited, mut lost) = (PAUSE, Duration::ZERO, 0);
        loop {
            let mut refused = match self.once(ask).await {
                Ok(answer) => return Ok(answer),
                Err(refused) => refused,
            };
            let is_unclear = refused.failure.may_have_happened();
            lost += u32::from(is_unclear);
            let is_worth_it = match ask.again {
                Again::Never => false,
                Again::WhenTooMany => refused.is_too_many(),
                Again::Reads | Again::SameTwice => {
                    refused.is_too_many() || is_unclear && lost < TRIES
                }
            };
            if is_worth_it && waited < PATIENCE {
                // Programs that were refused together do not come back together.
                let part = random::bytes::<1>().map_or(255, |[byte]| byte);
                let now = pause / 2 + pause.mul_f64(f64::from(part) / 510.0);
                let time = SignedDuration::try_from(now).unwrap_or(SignedDuration::from_secs(1));
                self.clock.sleep(time).await;
                waited += now;
                pause *= 2;
                continue;
            }
            // One of the tries may have done it, whatever the last one says.
            if lost > 0 && ask.again != Again::Reads {
                refused.failure.kind = FailureKind::NoAnswer;
            }
            return Err(refused);
        }
    }

    /// With one more token when Google does not take the one that is held. A 401 did nothing. The questions before a
    /// start have shown that its token is good, so a start does not go out again for this either.
    async fn once(&self, ask: &Ask<'_>) -> Result<Answer, Refused> {
        let project = self.login.project().await?;
        for _ in 0..2 {
            let token = self.login.token().await?;
            let mut headers = ask.headers.clone();
            headers.push(("authorization", format!("Bearer {token}")));
            if ask.host != COMPUTE {
                // Without it Google counts a person's request for no project, and some services refuse that.
                headers.push(("x-goog-user-project", project.to_owned()));
            }
            let request = Request {
                method: ask.method,
                host: ask.host.to_owned(),
                path: ask.path.clone(),
                headers,
                body: ask.body.clone(),
            };
            let answer = self.client.send(request);
            let answer = self.politely(ask.bucket(), answer).await?;
            if answer.is_good() {
                return Ok(answer);
            }
            if answer.status != 401 {
                return Err(refused(ask.right, project, &answer));
            }
            self.login.forget(&token).await;
            if ask.again == Again::Never {
                break;
            }
        }
        Err(Refused {
            failure: self.login.expired(),
            status: 401,
        })
    }

    pub(crate) async fn json(&self, ask: &Ask<'_>) -> Result<Value, Refused> {
        let answer = self.ask(ask).await?;
        answer.json().map_err(|e| unreadable(ask.right, &shape(&e)))
    }

    /// Reads one thing of Compute Engine. `path` starts after the version.
    pub(crate) async fn read<T: DeserializeOwned>(
        &self,
        path: &str,
        right: &str,
    ) -> Result<T, Refused> {
        let ask = Ask::get(COMPUTE, format!("/compute/v1/{path}"), right);
        let answer = self.ask(&ask).await?;
        answer.json().map_err(|e| unreadable(right, &shape(&e)))
    }

    /// The same, with nothing when Google says that there is no such thing. A project that this login does not
    /// see any more says that too, so the project itself has to answer.
    pub(crate) async fn read_one<T: DeserializeOwned>(
        &self,
        path: &str,
        right: &str,
    ) -> Result<Option<T>, Refused> {
        match self.read(path, right).await {
            Ok(one) => Ok(Some(one)),
            Err(no) if no.is_missing() => {
                self.project().await?;
                Ok(None)
            }
            Err(other) => Err(other),
        }
    }

    pub(crate) async fn project(&self) -> Result<Value, Refused> {
        let project = self.login.project().await?;
        self.read(&format!("projects/{project}"), "compute.projects.get")
            .await
    }

    /// What Google says the time is, together with the project's answer.
    pub(crate) async fn google_time(&self) -> Result<Option<Timestamp>, Refused> {
        let project = self.login.project().await?;
        let path = format!("/compute/v1/projects/{project}");
        let answer = self
            .ask(&Ask::get(COMPUTE, path, "compute.projects.get"))
            .await?;
        Ok(answer.date)
    }

    /// Asks for a change in Compute Engine and gives the operation that Google makes of it.
    pub(crate) async fn change(
        &self,
        method: &'static str,
        path: &str,
        right: &str,
        body: &Value,
        again: Again,
    ) -> Result<Value, Refused> {
        let ask = Ask::send(
            method,
            COMPUTE,
            format!("/compute/v1/{path}"),
            right,
            body,
            again,
        );
        let operation = self.json(&ask).await?;
        if operation["name"].as_str().is_none() || operation["status"].as_str().is_none() {
            return Err(unreadable(right, "it is no operation"));
        }
        Ok(operation)
    }
}
