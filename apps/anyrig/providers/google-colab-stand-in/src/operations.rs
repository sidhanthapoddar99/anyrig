//! Requests for a session. Google takes one at once and works on it afterwards, so its answer is an operation that
//! ends some time later, well or not.

use jiff::{SignedDuration, Timestamp};
use serde_json::{Value, json};

use crate::{
    State,
    google::{Reply, error, no},
    session::Spec,
    wire::Asked,
};

/// How the next start goes, when it does not go well.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Start {
    /// Google takes the request and refuses inside the operation.
    Refused {
        code: u16,
        reason: Option<&'static str>,
        message: &'static str,
    },
    /// Another GPU comes than the one that was asked for.
    Another(&'static str),
    /// The session shows up only after this time on the clock of the test, although nothing says so.
    After(SignedDuration),
    /// Both of these.
    AnotherAfter(&'static str, SignedDuration),
}

/// One request for a session.
pub(crate) struct Operation {
    pub(crate) name: String,
    runtime: String,
    request: String,
    spec: Spec,
    ready_at: Timestamp,
    end: Option<Result<(), Value>>,
}

impl State {
    pub(crate) fn create(&mut self, asked: &Asked) -> Reply {
        let bad = |why: &str| Reply::Whole(no(400, "INVALID_ARGUMENT", None, why));
        let field = |name: &str| asked.field(name).unwrap_or_default().to_owned();
        let (runtime, request) = (field("runtimeId"), field("requestId"));
        let plain = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-';
        let is_name = (1..=63).contains(&runtime.len())
            && runtime.bytes().all(plain)
            && runtime.starts_with(|first: char| first.is_ascii_lowercase());
        if !is_name {
            return bad("Invalid runtime_id");
        }
        if request.len() != 36 || request.as_bytes()[14] != b'4' {
            return bad("request_id must be a valid UUID4");
        }
        let Some(spec) = Spec::read(&asked.json["runtimeSpec"]) else {
            return bad("runtime_spec is required");
        };
        if let Some(at) = self
            .operations
            .iter()
            .position(|one| one.request == request)
        {
            let said = self.tell(at);
            return Reply::json(&said);
        }
        if self.sessions.iter().any(|session| session.id == runtime) {
            let why = format!("Resource 'runtimes/{runtime}' already exists");
            return Reply::Whole(no(409, "ALREADY_EXISTS", None, &why));
        }
        let now = self.clock.now();
        let next = (!self.starts.is_empty()).then(|| self.starts.remove(0));
        let mut operation = Operation {
            name: format!("operations/op-{}", self.operations.len() + 1),
            runtime,
            request,
            spec,
            ready_at: now,
            end: None,
        };
        match next {
            Some(Start::Refused {
                code,
                reason,
                message,
            }) => {
                operation.end = Some(Err(error(code, "", reason, message)));
            }
            Some(Start::Another(gpu)) => operation.spec.is_now(gpu),
            Some(Start::AnotherAfter(gpu, time)) => {
                operation.spec.is_now(gpu);
                operation.ready_at = now + time;
            }
            Some(Start::After(time)) => operation.ready_at = now + time,
            None => operation.end = self.refusal(&operation.spec).map(Err),
        }
        // Even a session that is there at once is told of only by the next question.
        let said = json!({ "name": operation.name, "done": false });
        self.operations.push(operation);
        Reply::json(&said)
    }

    /// Why Google starts nothing of this kind now, in the form that stands in an operation.
    fn refusal(&self, spec: &Spec) -> Option<Value> {
        let known = self.account.specs.iter().find(|(own, _)| own == spec);
        if !known.is_some_and(|(_, eligible)| *eligible) {
            let why = "The caller does not have permission";
            return Some(error(7, "", Some("INELIGIBLE_RUNTIME_SPEC"), why));
        }
        let is_full = self.sessions.len() >= self.account.at_once;
        let why = "Precondition check failed.";
        is_full.then(|| error(9, "", Some("TOO_MANY_ACTIVE_RUNTIMES"), why))
    }

    /// Brings everything to the time of now: the sessions that are ready, and the units that were used.
    pub(crate) fn settle(&mut self) {
        let now = self.clock.now();
        let rate = self.rate();
        self.units.settle(now, rate);
        for at in 0..self.operations.len() {
            let operation = &mut self.operations[at];
            if operation.end.is_none() && operation.ready_at <= now {
                operation.end = Some(Ok(()));
                let (id, spec) = (operation.runtime.clone(), operation.spec.clone());
                self.begin(id, spec);
            }
        }
    }

    pub(crate) fn tell(&mut self, at: usize) -> Value {
        let operation = &self.operations[at];
        let mut said = json!({ "name": operation.name, "done": operation.end.is_some() });
        match operation.end.clone() {
            None => {}
            Some(Err(error)) => said["error"] = error,
            Some(Ok(())) => {
                let id = operation.runtime.clone();
                // A session that ended since then still stands in the operation that made it.
                said["response"] = match self.shown(&id) {
                    Some(session) => session,
                    None => json!({ "name": format!("runtimes/{id}") }),
                };
            }
        }
        said
    }

    /// How long a wait for this operation would take, for whoever waits without holding everybody up.
    pub(crate) fn left_to_wait(&self, asked: &Asked) -> Option<SignedDuration> {
        let last = asked.path.rsplit('/').next()?.trim_end_matches(":wait");
        let name = format!("operations/{last}");
        let operation = self.operations.iter().find(|one| one.name == name)?;
        let most = asked.field("timeout")?.trim_end_matches('s').parse().ok()?;
        let left = operation.ready_at.duration_since(self.clock.now());
        let is_open = operation.end.is_none() && left.is_positive();
        is_open.then(|| left.min(SignedDuration::from_secs(most)))
    }
}
