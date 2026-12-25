//! The calls to Vast.ai: one request at a time, and asked again where that is safe.

use std::time::Duration;

use anyrig_base::{
    budget::Bucket,
    clock::Clock,
    manners::{EVERYWHERE, Manners},
};
use anyrig_http::{Client, Request};
use anyrig_provider_contract::FailureKind;
use jiff::SignedDuration;
use serde_json::Value;

use crate::{
    login::Login,
    refused::{Refused, refused, unreadable},
};

const HOST: &str = "console.vast.ai";
/// Vast.ai says that there is a shortest time between two calls of the same kind, and not how long it is. This plans two
/// at once and two each second. A refusal empties the bucket, so a wrong one costs a pause.
const QUESTIONS: Bucket = Bucket::each_second("questions", 2, 2);
const CHANGES: Bucket = Bucket::each_second("changes", 2, 2);
/// The pauses after "too many requests", in seconds. Vast.ai does not say how long to wait. The last one is
/// repeated.
const PAUSES: [i64; 4] = [2, 4, 8, 15];
/// Between two calls to one address of theirs, which wants some time between them.
pub(crate) const BETWEEN: SignedDuration = SignedDuration::from_secs(2);

/// When a request may be asked again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Again {
    /// It changes nothing, or asking twice does the same as asking once. So also once after an answer that
    /// never came.
    WhenBusy,
    /// Not even when Vast.ai says that it did not look at it. It is the start, and a second one could rent a second
    /// machine.
    Never,
}

/// One of the calls, and the right that a key needs for it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Call {
    pub(crate) method: &'static str,
    /// What it is for, as a refusal says it.
    pub(crate) what: &'static str,
    pub(crate) right: &'static str,
    pub(crate) again: Again,
}

pub(crate) const ACCOUNT: Call = Call {
    method: "GET",
    what: "a look at the account",
    right: "user_read",
    again: Again::WhenBusy,
};
pub(crate) const SEARCH: Call = Call {
    method: "POST",
    what: "the search for offers",
    right: "misc",
    again: Again::WhenBusy,
};
pub(crate) const RENT: Call = Call {
    method: "PUT",
    what: "the start",
    right: "instance_write",
    again: Again::Never,
};
pub(crate) const LOOK: Call = Call {
    method: "GET",
    what: "a look at a rental",
    right: "instance_read",
    again: Again::WhenBusy,
};
pub(crate) const LIST: Call = Call {
    method: "GET",
    what: "the list of rentals",
    right: "instance_read",
    again: Again::WhenBusy,
};
pub(crate) const VOLUMES: Call = Call {
    method: "GET",
    what: "the list of volumes",
    right: "instance_read",
    again: Again::WhenBusy,
};
pub(crate) const LABEL: Call = Call {
    method: "PUT",
    what: "a new label",
    right: "instance_write",
    again: Again::WhenBusy,
};
pub(crate) const DESTROY: Call = Call {
    method: "DELETE",
    what: "the end of a rental",
    right: "instance_write",
    again: Again::WhenBusy,
};
pub(crate) const CHARGES: Call = Call {
    method: "GET",
    what: "the list of charges",
    right: "billing_read",
    again: Again::WhenBusy,
};
#[cfg(test)]
const ALL: [Call; 9] = [
    ACCOUNT, SEARCH, RENT, LOOK, LIST, VOLUMES, LABEL, DESTROY, CHARGES,
];

pub(crate) struct Caller {
    pub(crate) client: Client,
    pub(crate) login: Login,
    pub(crate) clock: Box<dyn Clock>,
    /// How long one request is asked again while Vast.ai says that there are too many.
    pub(crate) patience: Duration,
    pub(crate) manners: Manners,
}

impl Call {
    fn bucket(&self) -> &'static Bucket {
        // The search is a question too, although its method is another one.
        match self.method {
            "GET" | "POST" => &QUESTIONS,
            _ => &CHANGES,
        }
    }
}

impl Caller {
    /// One request, asked again with longer pauses while that is safe and may help. The answer is an object
    /// that does not say of itself that it failed.
    pub(crate) async fn ask(
        &self,
        call: Call,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Value, Refused> {
        let patience = SignedDuration::try_from(self.patience).unwrap_or(SignedDuration::MAX);
        let mut waited = SignedDuration::ZERO;
        let mut pauses = PAUSES.iter().copied();
        let mut may_repeat = call.again == Again::WhenBusy;
        loop {
            let refused = match self.ask_once(call, path, body).await {
                Ok(answer) => return Ok(answer),
                Err(refused) => refused,
            };
            if call.again == Again::Never {
                return Err(refused);
            }
            if refused.failure.kind != FailureKind::RateLimited {
                if !(refused.is_busy && may_repeat) {
                    return Err(refused);
                }
                may_repeat = false;
            }
            let pause = SignedDuration::from_secs(pauses.next().unwrap_or(PAUSES[3]));
            if waited + pause > patience {
                return Err(refused);
            }
            self.clock.sleep(pause).await;
            waited += pause;
        }
    }

    async fn ask_once(
        &self,
        call: Call,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Value, Refused> {
        let key = self.login.key()?;
        let mut headers = vec![
            ("authorization", key.header()),
            ("accept", "application/json".to_owned()),
        ];
        if body.is_some() {
            headers.push(("content-type", "application/json".to_owned()));
        }
        let request = Request {
            method: call.method,
            host: HOST.to_owned(),
            path: path.to_owned(),
            headers,
            body: body.map(Value::to_string).unwrap_or_default().into_bytes(),
        };
        let bucket = Some(call.bucket());
        self.manners.before(&*self.clock, EVERYWHERE, bucket).await;
        let answer = self.client.send(request).await?;
        if answer.status == 429 {
            self.manners.refused(&*self.clock, EVERYWHERE, bucket).await;
        }
        let read = answer.json::<Value>().ok().filter(Value::is_object);
        let has_failed = |answer: &Value| answer.get("success") == Some(&Value::Bool(false));
        match read {
            Some(read) if answer.is_good() && !has_failed(&read) => Ok(read),
            None if answer.is_good() => Err(unreadable(call.what, "it is no object of JSON")),
            read => {
                let mut refused = refused(call.what, call.right, &answer);
                let failure = &mut refused.failure;
                failure.message = key.hidden_in(&failure.message);
                if read.is_some_and(|read| read.get("new_contract").is_some()) {
                    // It names a rental, whatever else it says, so one may be running.
                    failure.kind = FailureKind::NoAnswer;
                }
                if failure.kind == FailureKind::LoginExpired {
                    failure.fix = Some(self.login.how_to_log_in());
                }
                if [FailureKind::LoginExpired, FailureKind::NotAllowed].contains(&failure.kind) {
                    self.login.forget();
                }
                Err(refused)
            }
        }
    }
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

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    /// A key with these rights can do everything here and nothing more. `user_write` would let a leaked key make
    /// itself another one.
    #[test]
    fn the_rights_are_exactly_those_of_the_calls() {
        let rights: Value = serde_json::from_str(crate::RIGHTS).expect("JSON");
        let given = rights["api"].as_object().expect("rights").keys().cloned();
        let needed = ALL.iter().map(|call| call.right.to_owned());
        assert_eq!(
            given.collect::<BTreeSet<_>>(),
            needed.collect::<BTreeSet<_>>()
        );
    }

    #[test]
    fn only_a_start_is_never_asked_again() {
        for call in ALL {
            let is_start = call.what == RENT.what;
            assert_eq!(call.again == Again::Never, is_start, "{}", call.what);
        }
    }
}
