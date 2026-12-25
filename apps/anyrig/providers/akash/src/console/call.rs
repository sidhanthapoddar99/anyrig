//! One request to the Console: with the key where it is needed, read, and asked again where that is safe.

use anyrig_base::{
    clock::Clock,
    manners::{EVERYWHERE, Manners},
};
use anyrig_http::{Answer, Client, Request};
use anyrig_provider_contract::Failure;
use jiff::SignedDuration;
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::Value;

use crate::console::{
    login::Login,
    paths::HOST,
    refused::{Asked, Refused, lost, refused, unreadable},
};

/// The first pause before a question is asked again. Each one after it is twice as long.
const PAUSE: SignedDuration = SignedDuration::from_secs(1);
const TRIES: u32 = 5;
/// Larger than any answer that is read here.
const MOST: usize = 8 << 20;

pub(crate) struct Caller {
    pub(crate) client: Client,
    pub(crate) login: Login,
    pub(crate) clock: Box<dyn Clock>,
    pub(crate) manners: Manners,
    /// How long one question is asked again.
    pub(crate) patience: SignedDuration,
}

/// Who asks. A question that anybody may ask goes without the key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum As {
    Account,
    Anybody,
}

/// The envelope around most answers.
#[derive(Deserialize)]
pub(crate) struct Data<T> {
    pub(crate) data: T,
}

impl Caller {
    /// A question that only this account may ask. It changes nothing.
    pub(crate) async fn ask<T: DeserializeOwned>(&self, path: &str) -> Result<T, Refused> {
        let answer = self.question("GET", path, None, As::Account).await?;
        read::<Data<T>>(path, &answer).map(|data| data.data)
    }

    /// The same with a body, for a check that keeps nothing.
    pub(crate) async fn ask_with<T: DeserializeOwned>(
        &self,
        path: &str,
        body: &Value,
    ) -> Result<T, Refused> {
        let answer = self.question("POST", path, Some(body), As::Account).await?;
        read::<Data<T>>(path, &answer).map(|data| data.data)
    }

    /// A question that anybody may ask. Most of these answers have no envelope.
    pub(crate) async fn ask_openly<T: DeserializeOwned>(
        &self,
        path: &str,
        body: Option<&Value>,
    ) -> Result<T, Refused> {
        let method = if body.is_some() { "POST" } else { "GET" };
        let answer = self.question(method, path, body, As::Anybody).await?;
        read(path, &answer)
    }

    /// Something that changes the account or costs money. It goes out once, because no field of it would make
    /// a repeat safe.
    pub(crate) async fn change<T: DeserializeOwned>(
        &self,
        method: &'static str,
        path: &str,
        body: Option<&Value>,
    ) -> Result<T, Refused> {
        let answer = self
            .send(method, path, body, As::Account, Asked::Change)
            .await?;
        read::<Data<T>>(path, &answer).map(|data| data.data)
    }

    async fn question(
        &self,
        method: &'static str,
        path: &str,
        body: Option<&Value>,
        who: As,
    ) -> Result<Answer, Refused> {
        let began = self.clock.now();
        let mut pause = PAUSE;
        for _ in 1..TRIES {
            let why = match self.send(method, path, body, who, Asked::Question).await {
                Ok(answer) => return Ok(answer),
                Err(why) => why,
            };
            let left = self.patience - self.clock.now().duration_since(began);
            let asked = SignedDuration::from_secs(why.wait.unwrap_or_default().max(0));
            let wait = pause.max(asked);
            if !may_pass(&why) || left < wait {
                return Err(why);
            }
            self.clock.sleep(wait).await;
            pause = pause + pause;
        }
        self.send(method, path, body, who, Asked::Question).await
    }

    async fn send(
        &self,
        method: &'static str,
        path: &str,
        body: Option<&Value>,
        who: As,
        asked: Asked,
    ) -> Result<Answer, Refused> {
        let mut headers = vec![("accept", "application/json".to_owned())];
        if who == As::Account {
            let key = self.login.key().await?;
            headers.push(("x-api-key", key.for_header()));
        }
        if body.is_some() {
            headers.push(("content-type", "application/json".to_owned()));
        }
        let request = Request {
            method,
            host: HOST.to_owned(),
            path: path.to_owned(),
            headers,
            body: body
                .map(|body| body.to_string().into_bytes())
                .unwrap_or_default(),
        };
        let answer = self.client.send(request).await;
        let answer = answer.map_err(|why| lost(asked, why))?;
        if answer.status == 429 {
            self.manners.refused(&*self.clock, EVERYWHERE, None).await;
        }
        if answer.body.len() > MOST {
            return Err(unreadable(name(path), "it is too long").into());
        }
        // A redirect is no good answer either, and nobody follows it with the key.
        if answer.is_good() {
            Ok(answer)
        } else {
            Err(refused(asked, &answer, self.login.known()))
        }
    }

    pub(crate) async fn rest(&self, seconds: i64) {
        self.clock.sleep(SignedDuration::from_secs(seconds)).await;
    }
}

/// Whether the same question may get an answer in a moment.
fn may_pass(why: &Refused) -> bool {
    match why.status {
        Some(status) => matches!(status, 429 | 502 | 503),
        // Without a login there was nothing to send, and that does not pass.
        None => why.failure.kind == anyrig_provider_contract::FailureKind::Unreachable,
    }
}

fn read<T: DeserializeOwned>(path: &str, answer: &Answer) -> Result<T, Refused> {
    let found: Result<T, _> = answer.json();
    // The error names the field that is wrong. No answer that is read here repeats a key of the server.
    found.map_err(|why| Failure::into(unreadable(name(path), why)))
}

/// The address without its question, for a message.
fn name(path: &str) -> &str {
    path.split('?').next().unwrap_or(path)
}
