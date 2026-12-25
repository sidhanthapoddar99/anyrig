//! The requests to Google: with the login and the project, read, and asked again where that is safe.

use std::sync::Arc;

use anyrig_base::clock::Clock;
use anyrig_http::{Answer, Client, Request};
use anyrig_provider_contract::{Failure, FailureKind};
use jiff::SignedDuration;
use serde_json::Value;

use crate::{
    end::Said,
    google::refused::{Refused, What, refused, unreadable},
    login::{Login, Purpose},
    start::notes::Notes,
};

/// Colab's official public API.
const API: &str = "colaboratory.googleapis.com";
/// Where Google says whose login it is.
const OWNER: &str = "openidconnect.googleapis.com";
/// The pauses before a question that got no answer is asked again.
pub(crate) const PAUSES: [i64; 3] = [2, 4, 8];
/// More than any answer of these calls needs.
const MOST: usize = 4 << 20;
/// More pages than any account fills.
const PAGES: usize = 100;

pub(crate) struct Caller {
    pub(crate) client: Arc<Client>,
    pub(crate) login: Arc<Login>,
    pub(crate) clock: Arc<dyn Clock>,
    pub(crate) notes: Arc<Notes>,
    pub(crate) said: Arc<Said>,
    /// What everything is asked for that goes this way.
    pub(crate) purpose: Purpose,
}

/// When a request may be asked again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Again {
    /// It changes nothing.
    Reads,
    /// Only the code that knows what it means may ask again.
    Never,
}

/// One call. Its name stands in a message, such as `runtimes.create`.
pub(crate) struct Call<'a> {
    pub(crate) name: &'static str,
    pub(crate) method: &'static str,
    /// With the version and the query.
    pub(crate) path: &'a str,
    pub(crate) body: Option<&'a Value>,
    pub(crate) again: Again,
    /// It asks for a new session, so a no can be a sign of a block.
    pub(crate) is_start: bool,
}

impl Caller {
    /// The same way to Google, for an end and for the looks that one needs.
    pub(crate) fn for_an_end(&self) -> Self {
        Self {
            client: self.client.clone(),
            login: self.login.clone(),
            clock: self.clock.clone(),
            notes: self.notes.clone(),
            said: self.said.clone(),
            purpose: Purpose::End,
        }
    }

    /// Google's own ID of the account that this login opens.
    pub(crate) async fn owner(&self) -> Result<String, Refused> {
        // A login that was used a moment ago and has the right age is asked for no second time.
        self.token(None).await?;
        if let Some(owner) = self.login.owner() {
            return Ok(owner);
        }
        let call = Call {
            name: "userinfo",
            method: "GET",
            path: "/v1/userinfo",
            body: None,
            again: Again::Reads,
            is_start: false,
        };
        let (said, token) = self.ask(OWNER, &call).await?;
        let owner = said.get("sub").and_then(Value::as_str);
        let is_id = |id: &&str| {
            !id.is_empty() && id.len() <= 255 && id.bytes().all(|byte| byte.is_ascii_alphanumeric())
        };
        let owner = owner
            .filter(is_id)
            .ok_or_else(|| unreadable("userinfo", "it does not say whose login it is"))?;
        self.login.belongs_to(&token, owner.to_owned());
        Ok(owner.to_owned())
    }

    /// A token that came through the person's own client. Whatever goes to Google asks for one first, also a program
    /// that has a login of its own.
    pub(crate) async fn token(&self, old: Option<&str>) -> Result<String, Failure> {
        let (client, clock) = (&*self.client, &*self.clock);
        self.login.token(client, clock, self.purpose, old).await
    }

    /// A question to Colab that changes nothing.
    pub(crate) async fn read(&self, name: &'static str, path: &str) -> Result<Value, Refused> {
        self.colab(&Call {
            name,
            method: "GET",
            path,
            body: None,
            again: Again::Reads,
            is_start: false,
        })
        .await
    }

    pub(crate) async fn colab(&self, call: &Call<'_>) -> Result<Value, Refused> {
        let refused = match self.ask(API, call).await {
            Ok((said, _)) => return Ok(said),
            Err(refused) => refused,
        };
        if refused.what != What::Block {
            return Err(refused);
        }
        // It counts whatever was asked, and it has to stop the starts of every other program too.
        let failure = match self.owner().await {
            Ok(owner) => self.learn(&owner, "", refused).await,
            Err(_) => refused.failure,
        };
        Err(Refused {
            failure,
            what: What::Block,
        })
    }

    /// Everything on all pages of a list. A list of which one page is missing is no list, because "it is not on
    /// it" would be wrong.
    pub(crate) async fn all(
        &self,
        name: &'static str,
        path: &str,
        field: &str,
    ) -> Result<Vec<Value>, Refused> {
        let mut all = Vec::new();
        let mut next: Option<String> = None;
        for _ in 0..PAGES {
            let query = next
                .as_ref()
                .map(|next| format!("?pageToken={}", encoded(next)));
            let page = format!("{path}{}", query.unwrap_or_default());
            let mut said = self.read(name, &page).await?;
            // Google names a place that did not answer there, and what is in it is missing in the list.
            let is_whole = said
                .get("unreachable")
                .is_none_or(|places| places.as_array().is_some_and(Vec::is_empty));
            if !is_whole {
                return Err(unreadable(name, "a part of the list is missing"));
            }
            match said.get_mut(field).map(Value::take) {
                Some(Value::Array(items)) => all.extend(items),
                // Google leaves an empty list out. An answer with something else in it is no list.
                None if is_only_a_page(&said) => {}
                _ => return Err(unreadable(name, &format!("it has no list of {field}"))),
            }
            let after = match said.get("nextPageToken") {
                None => return Ok(all),
                Some(after) => after.as_str(),
            };
            let after = after.ok_or_else(|| unreadable(name, "its next page has no name"))?;
            if after.is_empty() {
                return Ok(all);
            }
            if next.as_deref() == Some(after) {
                return Err(unreadable(name, "the same page comes again"));
            }
            next = Some(after.to_owned());
        }
        Err(unreadable(name, "it never ends"))
    }

    /// One call and the token that it was answered with.
    async fn ask(&self, host: &str, call: &Call<'_>) -> Result<(Value, String), Refused> {
        let mut pauses = PAUSES.iter();
        loop {
            let refused = match self.ask_with_login(host, call).await {
                Ok(answer) => return Ok(answer),
                Err(refused) => refused,
            };
            let pause = pauses.next().filter(|_| call.again == Again::Reads);
            let (What::Busy, Some(pause)) = (refused.what, pause) else {
                return Err(refused);
            };
            self.clock.sleep(SignedDuration::from_secs(*pause)).await;
        }
    }

    /// The call, and once more with a new token when Google did not take the first one. Google does nothing for
    /// somebody it does not know, so that is safe. Only a start goes out once whatever the answer is: the questions
    /// before it have shown that its token is good, and Google may count each request for a session.
    async fn ask_with_login(
        &self,
        host: &str,
        call: &Call<'_>,
    ) -> Result<(Value, String), Refused> {
        let mut old: Option<String> = None;
        loop {
            let token = self.token(old.as_deref()).await?;
            let refused = match self.ask_once(host, call, &token).await {
                Ok(said) => return Ok((said, token)),
                Err(refused) => refused,
            };
            if refused.what != What::Login {
                return Err(self.with_fix(refused));
            }
            if call.is_start {
                self.login.forget(&token);
                let why = "Google did not take the login when it was asked for the session, and no start is asked for \
                           twice. Nothing was started";
                let fix = format!(
                    "Try again. If it stays so, sign in again: {}",
                    self.login.command_to_log_in()
                );
                return Err(Refused {
                    failure: Failure::new(FailureKind::LoginExpired, why).with_fix(fix),
                    what: What::Login,
                });
            }
            if old.is_some() {
                let why = "Google does not take the login, also not with a new token. In Testing, Google ends \
                           the login of an own client after 7 days";
                let failure = Failure::new(FailureKind::LoginExpired, why);
                return Err(Refused {
                    failure: failure.with_fix(self.login.how_to_log_in()),
                    what: What::Login,
                });
            }
            old = Some(token);
        }
    }

    async fn ask_once(&self, host: &str, call: &Call<'_>, token: &str) -> Result<Value, Refused> {
        let mut headers = vec![("authorization", format!("Bearer {token}"))];
        if host == API {
            headers.push(("x-goog-user-project", self.login.project().await?));
        }
        let body = call.body.map(Value::to_string).unwrap_or_default();
        if call.body.is_some() {
            headers.push(("content-type", "application/json".to_owned()));
        }
        let request = Request {
            method: call.method,
            host: host.to_owned(),
            path: call.path.to_owned(),
            headers,
            body: body.into_bytes(),
        };
        let answer: Answer = self.client.send(request).await?;
        if !answer.is_good() {
            let refused = refused(call.name, &answer, call.is_start);
            if refused.failure.kind == FailureKind::RateLimited {
                self.login.too_many(&*self.clock).await;
            }
            return Err(refused);
        }
        if answer.body.len() > MOST {
            return Err(unreadable(call.name, "it is far too long"));
        }
        let said: Value = answer
            .json()
            .map_err(|why| unreadable(call.name, &why.to_string()))?;
        if !said.is_object() {
            return Err(unreadable(call.name, "it is no object"));
        }
        Ok(said)
    }

    /// The same refusal, with what a person can do about it on this computer.
    pub(crate) fn with_fix(&self, refused: Refused) -> Refused {
        let failure = refused.failure;
        let fix = match failure.kind {
            _ if failure.fix.is_some() => None,
            FailureKind::NoLogin | FailureKind::LoginExpired => Some(self.login.how_to_log_in()),
            FailureKind::NotSetUp => Some(self.login.how_to_set_up()),
            FailureKind::NotAllowed if refused.what == What::Block => Some(BLOCKED.to_owned()),
            FailureKind::QuotaFull => {
                Some("End the other session, or wait until Colab lets you start again".to_owned())
            }
            _ => None,
        };
        Refused {
            failure: match fix {
                Some(fix) => failure.with_fix(fix),
                None => failure,
            },
            what: refused.what,
        }
    }
}

/// What a person does after a sign of a block. More tries by a program can only make it worse.
pub(crate) const BLOCKED: &str =
    "Open https://colab.research.google.com in a browser and look what it says about your account";

/// Whether nothing stands in this answer but what belongs to every list.
fn is_only_a_page(said: &Value) -> bool {
    let known = ["nextPageToken", "unreachable"];
    said.as_object()
        .is_some_and(|said| said.keys().all(|name| known.contains(&name.as_str())))
}

/// A text as a part of a query.
pub(crate) fn encoded(text: &str) -> String {
    text.bytes().fold(String::new(), |mut all, byte| {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
            all.push(char::from(byte));
        } else {
            all.push_str(&format!("%{byte:02X}"));
        }
        all
    })
}
