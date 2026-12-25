//! Google's own API: sessions, the operations that make them, what the account may start, and whose it is.

use serde_json::{Value, json};

use crate::{
    State,
    session::socket::Channels,
    wire::{Asked, Whole},
};

pub(crate) const COLAB: &str = "colaboratory.googleapis.com";
pub(crate) const PEOPLE: &str = "openidconnect.googleapis.com";
pub(crate) const TOKENS: &str = "oauth2.googleapis.com";
/// The end of every session's own name.
const SESSIONS: &str = ".stand-in.prod.colab.dev";

/// What to do with a connection.
pub(crate) enum Reply {
    Whole(Whole),
    Channels(Channels),
}

impl Reply {
    pub(crate) fn json(body: &Value) -> Self {
        Self::Whole(Whole::json(200, body))
    }
}

/// What a request is about, from where it goes to.
pub(crate) fn action(asked: &Asked, own: &str) -> String {
    let parts: Vec<_> = asked.path.trim_start_matches('/').split('/').collect();
    let method = asked.method.as_str();
    if asked.host.ends_with(SESSIONS) {
        return crate::session::jupyter::action(method, &asked.path).to_owned();
    }
    let action = match (asked.host.as_str(), method, parts.as_slice()) {
        (PEOPLE, "GET", ["v1", "userinfo"]) => "userinfo",
        // A token in the address would stand in the records of whoever sees it on the way.
        (TOKENS, "POST", ["tokeninfo"]) if asked.query.is_empty() => "tokeninfo",
        (COLAB, "POST", ["v1beta", "runtimes"]) => "runtimes.create",
        (COLAB, "GET", ["v1beta", "runtimes"]) => "runtimes.list",
        (COLAB, "GET", ["v1beta", "runtimes", _]) => "runtimes.get",
        (COLAB, "DELETE", ["v1beta", "runtimes", _]) => "runtimes.delete",
        (COLAB, "GET", ["v1beta", "runtimespecs"]) => "runtimespecs.list",
        (COLAB, "GET", ["v1beta", "subscription"]) => "subscription.get",
        (COLAB, "GET", ["v1beta", "operations"]) => "operations.list",
        (COLAB, "GET", ["v1" | "v1beta", "operations", id]) if id.ends_with(":wait") => {
            "operations.wait"
        }
        (COLAB, "GET", ["v1" | "v1beta", "operations", _]) => "operations.get",
        (host, "POST", ["unassign"]) if host == own => "unassign",
        (host, "POST", ["program"]) if host == own => {
            return asked.json["program"]
                .as_str()
                .unwrap_or_default()
                .to_owned();
        }
        _ => "",
    };
    action.to_owned()
}

/// An error in Google's own form, over HTTP.
pub(crate) fn no(status: u16, word: &str, reason: Option<&str>, message: &str) -> Whole {
    Whole::json(
        status,
        &json!({ "error": error(status, word, reason, message) }),
    )
}

pub(crate) fn error(code: u16, word: &str, reason: Option<&str>, message: &str) -> Value {
    let mut said = json!({ "code": code, "message": message });
    if !word.is_empty() {
        said["status"] = json!(word);
    }
    if let Some(reason) = reason {
        said["details"] = json!([{
            "@type": "type.googleapis.com/google.rpc.ErrorInfo",
            "reason": reason,
            "domain": COLAB,
        }]);
    }
    said
}

impl State {
    pub(crate) fn google(&mut self, asked: &Asked) -> Reply {
        let refused = self.check_login(asked);
        if let Some(refused) = refused {
            return Reply::Whole(refused);
        }
        self.settle();
        let last = asked.path.rsplit('/').next().unwrap_or_default().to_owned();
        match asked.action.as_str() {
            "userinfo" => Reply::json(&json!({
                "sub": self.account.id,
                "email": self.account.email,
                "email_verified": true,
            })),
            "subscription.get" => {
                Reply::json(&json!({ "name": "subscription", "tier": self.account.tier }))
            }
            "runtimespecs.list" => {
                let specs =
                    self.account.specs.iter().map(
                        |(spec, eligible)| json!({ "key": spec.json(), "eligible": eligible }),
                    );
                self.page_of("runtimeSpecs", specs.collect(), asked)
            }
            "runtimes.create" => self.create(asked),
            "runtimes.list" => {
                let mut all: Vec<_> = self.sessions.iter().map(|one| one.short()).collect();
                if self.lingering.0 > 0 {
                    all.extend(self.lingering.1.iter().cloned());
                }
                let from = asked.field("pageToken").and_then(|from| from.parse().ok());
                // Only a whole list counts as one, also when it comes on several pages.
                if from.unwrap_or(0) + self.page >= all.len() {
                    self.lingering.0 = self.lingering.0.saturating_sub(1);
                }
                self.page_of("runtimes", all, asked)
            }
            "runtimes.get" => self.show(&last),
            "runtimes.delete" => {
                let is_there = self.end(&last);
                if is_there || asked.field("allowMissing") == Some("true") {
                    Reply::json(&json!({}))
                } else {
                    none(&last)
                }
            }
            "operations.list" if self.switches.hides_operations => Reply::Whole(no(
                501,
                "UNIMPLEMENTED",
                None,
                "Operation is not implemented, or supported, or enabled.",
            )),
            "operations.list" => {
                let all: Vec<_> = (0..self.operations.len()).map(|at| self.tell(at)).collect();
                self.page_of("operations", all, asked)
            }
            _ => {
                let name = format!("operations/{}", last.trim_end_matches(":wait"));
                let at = self.operations.iter().position(|one| one.name == name);
                match at {
                    Some(at) => {
                        let said = self.tell(at);
                        Reply::json(&said)
                    }
                    None => none(&name),
                }
            }
        }
    }

    /// Every request carries the login of right now, and Google wants to know the project of each.
    fn check_login(&self, asked: &Asked) -> Option<Whole> {
        let token = asked.header("authorization").unwrap_or_default();
        let token = token.strip_prefix("Bearer ").unwrap_or_default();
        if !self.account.knows(token, self.clock.now()) {
            let why = "Request had invalid authentication credentials.";
            return Some(no(
                401,
                "UNAUTHENTICATED",
                Some("ACCESS_TOKEN_EXPIRED"),
                why,
            ));
        }
        let project = asked.header("x-goog-user-project").unwrap_or_default();
        let is_ours = self.account.project.as_deref() == Some(project);
        if asked.host == COLAB && !is_ours {
            let why =
                "The colaboratory.googleapis.com API requires a quota project, which is not set.";
            return Some(no(403, "PERMISSION_DENIED", Some("SERVICE_DISABLED"), why));
        }
        None
    }

    /// One page of a list. Google leaves an empty list out.
    fn page_of(&self, name: &str, all: Vec<Value>, asked: &Asked) -> Reply {
        let from = asked.field("pageToken").and_then(|from| from.parse().ok());
        let from = from.unwrap_or(0).min(all.len());
        let to = (from + self.page).min(all.len());
        let mut said = json!({});
        if from < to {
            said[name] = json!(all[from..to]);
        }
        if to < all.len() {
            said["nextPageToken"] = json!(to.to_string());
        }
        Reply::json(&said)
    }

    fn show(&mut self, id: &str) -> Reply {
        match self.shown(id) {
            Some(session) => Reply::json(&session),
            None => none(&format!("runtimes/{id}")),
        }
    }

    pub(crate) fn shown(&mut self, id: &str) -> Option<Value> {
        self.count += 1;
        let token = format!("stand-in-session-token-{}", self.count);
        let now = self.clock.now();
        let session = self.sessions.iter_mut().find(|session| session.id == id)?;
        Some(session.whole(now, token))
    }
}

fn none(name: &str) -> Reply {
    let why = format!("Resource '{name}' was not found");
    Reply::Whole(no(404, "NOT_FOUND", None, &why))
}
