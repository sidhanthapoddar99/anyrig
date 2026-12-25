//! One way for every request: the token, the waits, the second tries and the errors.
//!
//! Every request here gives the same thing when it is sent twice, because each change names what it makes. So a
//! request without an answer may be sent again, and what is left unclear after that is said to be unclear.

use std::{collections::BTreeSet, path::PathBuf, sync::Mutex};

use anyrig_base::{
    budget::Bucket,
    clock::Clock,
    manners::{EVERYWHERE, Manners},
    random,
};
use anyrig_http::{Answer, Client, Lost, Request};
use anyrig_provider_contract::FailureKind;
use anyrig_types::id::RecordId;
use jiff::{SignedDuration, Timestamp};
use serde_json::Value;

use crate::{
    blob::Signing,
    login::{Audience, Login},
    refused::{Refused, unreadable},
    value::path_at,
};

pub(crate) const HOST: &str = "management.azure.com";
/// As the page on the limits of Azure's Resource Manager has them, for one subscription and login. The other
/// services publish none.
const READS: Bucket = Bucket::each_second("reads", 250, 25);
const WRITES: Bucket = Bucket::each_second("writes", 200, 10);
const DELETES: Bucket = Bucket::each_second("deletes", 200, 10);
/// How often a request is sent in all when Azure has trouble of its own.
const TRIES: u32 = 3;
/// The wait before a second try, when Azure names none.
const PAUSE: SignedDuration = SignedDuration::from_secs(3);
/// More pages than any account has. An endless list is an answer that cannot be read.
const PAGES: usize = 500;

pub(crate) struct Caller {
    pub(crate) client: Client,
    pub(crate) login: Login,
    pub(crate) clock: Box<dyn Clock>,
    pub(crate) manners: Manners,
    /// How long one request is asked again while Azure says that there are too many.
    pub(crate) patience: SignedDuration,
    /// The folder where the public price list is kept for a day.
    pub(crate) prices: PathBuf,
    /// When every service of the subscription was last seen to be on.
    pub(crate) services_at: Mutex<Option<Timestamp>>,
    /// The groups that this program saw being deleted. After that, "there is no such group" is certain.
    pub(crate) leaving: Mutex<BTreeSet<RecordId>>,
    /// The keys that sign addresses of files. They stay in memory.
    pub(crate) signing: Signing,
}

/// One request, before the token is on it.
pub(crate) struct Sent<'a> {
    pub(crate) method: &'static str,
    pub(crate) host: &'a str,
    pub(crate) path: String,
    pub(crate) headers: Vec<(&'static str, String)>,
    pub(crate) body: Vec<u8>,
    /// Whose token goes with it. Without one it is a public question.
    pub(crate) audience: Option<Audience>,
    /// What is done, for an error: "Azure did not …".
    pub(crate) what: &'a str,
    /// It goes out once, whatever comes of it. So does the start of a server, because only a person asks for a second
    /// one.
    pub(crate) is_once: bool,
}

impl<'a> Sent<'a> {
    pub(crate) fn manage(method: &'static str, path: String, what: &'a str) -> Self {
        Self {
            method,
            host: HOST,
            path,
            headers: Vec::new(),
            body: Vec::new(),
            audience: Some(Audience::Manage),
            what,
            is_once: false,
        }
    }

    pub(crate) fn once(mut self) -> Self {
        self.is_once = true;
        self
    }

    fn bucket(&self) -> Option<&'static Bucket> {
        (self.host == HOST).then_some(match self.method {
            "GET" | "HEAD" => &READS,
            "DELETE" => &DELETES,
            _ => &WRITES,
        })
    }

    pub(crate) fn json(mut self, body: &Value) -> Self {
        self.headers
            .push(("content-type", "application/json".to_owned()));
        self.body = body.to_string().into_bytes();
        self
    }
}

/// A whole answer in JSON.
#[derive(Debug)]
pub(crate) struct Said {
    pub(crate) body: Value,
    /// What Azure says the time is.
    pub(crate) date: Option<Timestamp>,
}

impl Said {
    fn read(what: &str, answer: &Answer) -> Result<Self, Refused> {
        let body = if answer.body.is_empty() {
            Value::Null
        } else {
            let read = answer.json();
            read.map_err(|_| unreadable(what, "it is no JSON"))?
        };
        Ok(Self {
            body,
            date: answer.date,
        })
    }
}

/// What came of one try.
enum Tried {
    Done(Answer),
    /// Sent again after this wait.
    Again(Refused, SignedDuration),
    Over(Refused),
}

impl Caller {
    pub(crate) fn subscription(&self) -> String {
        format!("/subscriptions/{}", self.login.subscription)
    }

    pub(crate) async fn get(&self, path: &str, what: &str) -> Result<Said, Refused> {
        let sent = Sent::manage("GET", path.to_owned(), what);
        Said::read(what, &self.send(sent).await?)
    }

    pub(crate) async fn change(
        &self,
        method: &'static str,
        path: &str,
        body: Option<&Value>,
        what: &str,
    ) -> Result<Said, Refused> {
        let sent = Sent::manage(method, path.to_owned(), what);
        let sent = match body {
            Some(body) => sent.json(body),
            None => sent,
        };
        Said::read(what, &self.send(sent).await?)
    }

    /// The request that starts a server.
    pub(crate) async fn start(
        &self,
        path: &str,
        body: &Value,
        what: &str,
    ) -> Result<Said, Refused> {
        let sent = Sent::manage("PUT", path.to_owned(), what).json(body).once();
        Said::read(what, &self.send(sent).await?)
    }

    /// Every item of a list, over all its pages. A page that fails makes the whole answer an error, because a
    /// list with a hole looks like a shorter one.
    pub(crate) async fn all(&self, path: &str, what: &str) -> Result<Vec<Value>, Refused> {
        let mut path = path.to_owned();
        let mut all = Vec::new();
        for _ in 0..PAGES {
            let mut body = self.get(&path, what).await?.body;
            match body.get_mut("value").map(Value::take) {
                Some(Value::Array(items)) => all.extend(items),
                _ => return Err(unreadable(what, "it has no list")),
            }
            match body.get("nextLink").and_then(Value::as_str) {
                None | Some("") => return Ok(all),
                Some(next) => path = path_at(next, HOST, what)?,
            }
        }
        Err(unreadable(what, "its list has no end"))
    }

    /// Any answer that is a yes. What may have happened without one is said by its [`FailureKind`].
    pub(crate) async fn send(&self, sent: Sent<'_>) -> Result<Answer, Refused> {
        let is_change = !matches!(sent.method, "GET" | "HEAD");
        let begun = self.clock.now();
        // What goes out once does not go out again with another token either.
        let (mut tries, mut had_new_token, mut may_have_happened) = (0, sent.is_once, false);
        loop {
            let tried = self.attempt(&sent).await;
            let (refused, wait) = match tried {
                Tried::Done(answer) => return Ok(answer),
                Tried::Over(refused) => {
                    if refused.status == 401
                        && !had_new_token
                        && let Some(audience) = sent.audience
                    {
                        had_new_token = true;
                        self.login.drop_token(audience).await;
                        continue;
                    }
                    return Err(unclear(refused, may_have_happened));
                }
                Tried::Again(refused, wait) => (refused, wait),
            };
            let is_busy = refused.failure.kind == FailureKind::RateLimited;
            if !is_busy {
                tries += 1;
                may_have_happened |= is_change;
            }
            let waited = self.clock.now().duration_since(begun) + wait;
            if sent.is_once || tries >= TRIES || (is_busy && waited > self.patience) {
                return Err(unclear(refused, may_have_happened));
            }
            self.clock.sleep(wait).await;
        }
    }

    async fn attempt(&self, sent: &Sent<'_>) -> Tried {
        let mut headers = sent.headers.clone();
        headers.push(("accept", "application/json, application/xml".to_owned()));
        if let Ok(id) = random::bytes::<16>() {
            headers.push(("x-ms-client-request-id", crate::group::uuid(id)));
        }
        if let Some(audience) = sent.audience {
            match self.login.token(audience, self.clock.now()).await {
                Ok(token) => headers.push(("authorization", token.header())),
                Err(failure) => {
                    return Tried::Over(Refused {
                        status: 0,
                        codes: Vec::new(),
                        failure,
                    });
                }
            }
        }
        let request = Request {
            method: sent.method,
            host: sent.host.to_owned(),
            path: sent.path.clone(),
            headers,
            body: sent.body.clone(),
        };
        self.manners
            .before(&*self.clock, EVERYWHERE, sent.bucket())
            .await;
        let answer = match self.client.send(request).await {
            Ok(answer) => answer,
            Err(Lost::NeverSent(why)) => {
                return Tried::Over(Refused::none(FailureKind::Unreachable, why));
            }
            Err(Lost::MaybeRead(why)) => {
                return Tried::Again(Refused::none(FailureKind::NoAnswer, why), PAUSE);
            }
        };
        if answer.is_good() {
            return Tried::Done(answer);
        }
        let refused = Refused::read(sent.what, &answer);
        if refused.failure.kind == FailureKind::RateLimited {
            self.manners
                .refused(&*self.clock, EVERYWHERE, sent.bucket())
                .await;
        }
        match answer.status {
            429 => Tried::Again(refused, wait_of(&answer)),
            500 | 502 | 503 | 504 => Tried::Again(refused, wait_of(&answer)),
            _ => Tried::Over(refused),
        }
    }
}

/// A clear no to the second try says nothing about the first one.
fn unclear(mut refused: Refused, may_have_happened: bool) -> Refused {
    if may_have_happened && refused.status != 404 {
        refused.failure.kind = FailureKind::NoAnswer;
        refused.failure.fix = None;
    }
    refused
}

fn wait_of(answer: &Answer) -> SignedDuration {
    let seconds = answer
        .header("retry-after")
        .and_then(|it| it.trim().parse::<u32>().ok());
    seconds.map_or(PAUSE, |seconds| {
        SignedDuration::from_secs(seconds.max(1).into())
    })
}

#[cfg(test)]
mod tests;
