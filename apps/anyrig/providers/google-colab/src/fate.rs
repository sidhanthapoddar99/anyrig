//! What became of a start whose answer nobody has seen. "There is none" is no answer to that, because Google may
//! still work on the request, or may not show yet what it made.

use anyrig_provider_contract::{Failure, FailureKind, Machine};
use anyrig_types::id::RecordId;
use jiff::{SignedDuration, Timestamp};
use serde_json::Value;

use crate::{
    Colab,
    google::call::Caller,
    google::refused::Refused,
    google::runtime::{Runtime, id_of, made_at},
    start::create::LONG,
};

/// Google's page says that it may not offer the list of open requests. Then a start that nobody saw counts as
/// possible for so long, which is the longest that any session lives.
const FOREVER: SignedDuration = SignedDuration::from_hours(24);

/// What Google's list of requests says about the one for a session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Request {
    /// It is open, or it is one that does not say what it makes, and then nobody can rule it out.
    Open,
    /// It ended well, so the session came. It may be gone again by now.
    Made,
    /// No request there can make it.
    None,
}

impl Request {
    fn of(all: &[Value], id: &str) -> Self {
        let own = format!("runtimes/{id}");
        let is_done = |said: &Value| said.get("done").and_then(Value::as_bool) == Some(true);
        let is_made = |said: &&Value| {
            is_done(said) && said.pointer("/response/name").and_then(Value::as_str) == Some(&own)
        };
        let is_open = |said: &&Value| {
            // Google leaves a no out, so a request without a word about its end is open.
            let about = said.get("metadata").map(Value::to_string);
            let about = about.unwrap_or_default();
            !is_done(said) && (!about.contains("runtimes/") || about.contains(id))
        };
        if all.iter().any(|said| is_made(&said)) {
            Self::Made
        } else if all.iter().any(|said| is_open(&said)) {
            Self::Open
        } else {
            Self::None
        }
    }
}

impl Caller {
    async fn request_for(&self, id: &str) -> Result<Request, Refused> {
        let all = self.all("operations.list", "/v1beta/operations", "operations");
        Ok(Request::of(&all.await?, id))
    }

    /// The session by its ID or on the whole list. `None` only when neither shows it.
    pub(crate) async fn anywhere(&self, id: &str) -> Result<Option<Runtime>, Refused> {
        if let Some(runtime) = self.runtime(id).await? {
            return Ok(Some(runtime));
        }
        let all = self.runtimes().await?;
        Ok(all.into_iter().find(|runtime| runtime.id == id))
    }
}

impl Colab {
    /// Whether "there is none" says nothing yet about the session of this record. Ask it first and for the session
    /// afterwards: a request that ends in between has brought its session by then.
    pub(crate) async fn may_come(&self, id: &str, asked_at: Timestamp) -> Result<bool, Failure> {
        let note = self.caller.notes.start(id)?;
        let asked_at = note.as_ref().map_or(asked_at, |started| started.asked_at);
        if self.is_recent(asked_at) {
            return Ok(true);
        }
        if let Some(made_at) = note.as_ref().and_then(|started| started.made_at) {
            return Ok(self.is_recent(made_at));
        }
        let now = self.caller.clock.now();
        let is_first_day = now.duration_since(asked_at) <= FOREVER;
        match self.ending.request_for(id).await {
            Ok(Request::Open) => Ok(true),
            Ok(Request::Made) => {
                // Only from now on is it known, so it gets the same time to show itself. Without a note nobody
                // could remember this moment.
                self.caller.notes.saw(id, now)?;
                Ok(note.is_some() || is_first_day)
            }
            Ok(Request::None) => Ok(false),
            // Google may refuse this question for good. A session that nobody saw is then possible for a day.
            Err(_) => Ok(is_first_day),
        }
    }

    /// Google needs a moment until it shows a session, so soon after a start its "there is none" says nothing.
    pub(crate) fn is_recent(&self, at: Timestamp) -> bool {
        self.caller.clock.now().duration_since(at) <= LONG
    }

    pub(crate) async fn may_come_for(&self, tag: &RecordId) -> Result<bool, Failure> {
        self.may_come(&id_of(tag), made_at(tag)).await
    }

    /// The session of this record. No session is an answer only when no request can still bring one. The note about
    /// the start stays all the same, because a session that shows up against all that could not be proved ours
    /// without it.
    pub(crate) async fn find_by(&self, tag: &RecordId) -> Result<Option<Machine>, Failure> {
        let id = id_of(tag);
        if let Some(machine) = self.look_for(&id).await? {
            return Ok(Some(machine));
        }
        let may_come = self.may_come(&id, made_at(tag)).await?;
        if let Some(runtime) = self.ending.anywhere(&id).await? {
            return self.machine(&runtime).map(Some);
        }
        if !may_come {
            return Ok(None);
        }
        let why = format!(
            "Google does not show session {id}, and has not said either that its start is over"
        );
        Err(Failure::new(FailureKind::NoAnswer, why).with_fix(
            "anyrig looks for it again with each command. Until then its units stay reserved",
        ))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_request_that_ended_well_is_told_from_one_that_made_nothing() {
        let made = json!({ "done": true, "response": { "name": "runtimes/rec-1" } });
        let other = json!({ "done": true, "response": { "name": "runtimes/rec-12" } });
        let failed = json!({ "done": true, "error": { "code": 9 } });
        let open = json!({ "name": "operations/op-1" });
        let another = json!({ "metadata": { "target": "runtimes/m-s-1" } });
        let own = json!({ "metadata": { "target": "runtimes/rec-1" } });
        let of = |all: &[&Value]| {
            let all: Vec<_> = all.iter().map(|one| (*one).clone()).collect();
            Request::of(&all, "rec-1")
        };
        assert_eq!(of(&[]), Request::None);
        assert_eq!(of(&[&other, &failed, &another]), Request::None);
        assert_eq!(of(&[&failed, &open]), Request::Open);
        assert_eq!(of(&[&own]), Request::Open);
        assert_eq!(of(&[&open, &made]), Request::Made);
    }
}
