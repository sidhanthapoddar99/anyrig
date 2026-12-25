//! Why a server is not there any more, and whether AWS is about to take one back. It is only a word for the person:
//! whether something still bills is asked in another place.

mod history;
mod notice;

use anyrig_provider_contract::{Failure, FailureKind, Notice, WhyGone};

pub(crate) use notice::CHECK;

use crate::{
    call::{Caller, filters},
    refused::{Refused, unreadable},
    server::{Id, Known},
    xml,
};

/// What AWS says about the request of a Spot server.
fn why(code: &str) -> Option<WhyGone> {
    match code {
        "instance-terminated-no-capacity"
        | "instance-terminated-by-price"
        | "instance-terminated-by-experiment"
        | "instance-terminated-capacity-oversubscribed"
        | "instance-terminated-launch-group-constraint" => Some(WhyGone::TakenBack),
        "instance-terminated-by-user" | "spot-instance-terminated-by-user" => Some(WhyGone::Ended),
        _ => None,
    }
}

impl Caller {
    /// The server says it first, because that needs no further right. AWS forgets an ended server after about an
    /// hour, and the request of a Spot server four hours after its end.
    pub(crate) async fn why_gone(&self, id: Id<'_>) -> Result<WhyGone, Refused> {
        if let Known::Server(server) = self.server(id).await? {
            if server.is_there() {
                let why = format!("AWS shows it as {}", server.state);
                return Ok(WhyGone::CannotTell(Some(why)));
            }
            return Ok(match server.reason.as_deref() {
                Some("Server.SpotInstanceTermination" | "Server.SpotInstanceShutdown") => {
                    WhyGone::TakenBack
                }
                // Its own timer or somebody inside, and somebody through AWS.
                Some("Client.InstanceInitiatedShutdown" | "Client.UserInitiatedShutdown") => {
                    WhyGone::Ended
                }
                other => WhyGone::CannotTell(other.map(str::to_owned)),
            });
        }
        let code = self.spot_request(id).await?;
        let known = code.as_deref().and_then(why);
        Ok(known.unwrap_or(WhyGone::CannotTell(code)))
    }

    /// The same question from outside, for a computer that cannot reach the server.
    pub(crate) async fn notice(&self, id: Id<'_>) -> Result<Notice, Refused> {
        let server = match self.server(id).await? {
            Known::Server(server) => Some(server),
            Known::Nothing(_) => None,
        };
        // AWS takes only Spot servers back.
        if server.is_some_and(|server| server.is_there() && !server.is_spot) {
            return Ok(Notice::None);
        }
        let code = self.spot_request(id).await?;
        match code.as_deref() {
            // The time stands only on the server itself.
            Some("marked-for-termination") => Ok(Notice::Leaving { at: None }),
            Some("fulfilled" | "request-canceled-and-instance-running") => Ok(Notice::None),
            Some(code) if why(code) == Some(WhyGone::TakenBack) => Ok(Notice::Taken),
            // Somebody ended it, so AWS takes nothing.
            Some(code) if why(code) == Some(WhyGone::Ended) => Ok(Notice::None),
            other => {
                let word = other.unwrap_or("nothing");
                let message = format!(
                    "AWS says {word} about the Spot request of {}, so nobody can tell whether it stays",
                    id.instance
                );
                Err(Failure::new(FailureKind::NoAnswer, message).into())
            }
        }
    }

    /// The word for how the request of this Spot server stands. `None` when AWS has none for it.
    async fn spot_request(&self, id: Id<'_>) -> Result<Option<String>, Refused> {
        let action = "DescribeSpotInstanceRequests";
        let params = filters(&[("instance-id", &[id.instance])]);
        let read = |root: roxmltree::Node<'_, '_>| {
            let mut codes = Vec::new();
            for item in xml::items(root, "spotInstanceRequestSet")? {
                if xml::text(item, "instanceId") == Some(id.instance) {
                    codes.push(xml::needed(item, "status/code")?.to_owned());
                }
            }
            Ok(codes)
        };
        let mut codes = self.all(id.region, action, params, read).await?;
        let code = codes.pop();
        if codes.is_empty() {
            Ok(code)
        } else {
            Err(unreadable(action, "one server has several requests"))
        }
    }
}
