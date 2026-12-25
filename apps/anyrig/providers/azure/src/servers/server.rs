//! A server and its parts, as Azure describes them.

use anyrig_provider_contract::{Address, Failure, FailureKind, Machine, WhyGone};
use anyrig_types::id::RecordId;
use jiff::Timestamp;
use serde_json::{Value, json};

use crate::{
    call::Caller,
    group::{COMPUTE_API, DEPLOY_API, GROUPS_API, Id, NO_THING, Own, PROVED, STATE, is_uuid},
    refused::{Refused, unreadable},
    value::{at, needed, text, time},
};

/// The user that the template makes, and where its ssh answers.
pub(crate) const USER: &str = "ubuntu";
const PORT: u16 = 22;
/// The name of the one deployment in a group.
pub(crate) const DEPLOYMENT: &str = "start";

/// The states in which Azure bills the machine. One that was shut down from inside is `stopped`, and it bills in
/// full.
const THERE: [&str; 4] = ["running", "starting", "stopping", "stopped"];
/// Freed: the machine costs nothing any more. Its disk and its address still do.
const FREED: [&str; 2] = ["deallocating", "deallocated"];

#[derive(Clone, Debug)]
pub(crate) struct Server {
    /// Azure's own ID, which no other machine ever gets.
    pub(crate) vm: String,
    pub(crate) made_at: Timestamp,
    /// The word after `PowerState/`. `None` when Azure does not say it.
    pub(crate) state: Option<String>,
    pub(crate) path: String,
    pub(crate) region: String,
    pub(crate) tag: Option<RecordId>,
    /// Azure's date of this answer.
    pub(crate) said_at: Option<Timestamp>,
}

impl Server {
    /// Whether it is there and can bill. A state that nobody knows is an error, never a guess.
    pub(crate) fn is_there(&self) -> Result<bool, Refused> {
        match self.state.as_deref() {
            _ if self.is_freed() => Ok(false),
            Some(state) if THERE.contains(&state) => Ok(true),
            state => Err(unreadable(
                "show the server",
                &format!("its state is {}", state.unwrap_or("missing")),
            )),
        }
    }

    /// Whether Azure says that it is freed.
    fn is_freed(&self) -> bool {
        let state = self.state.as_deref();
        state.is_some_and(|state| FREED.contains(&state))
    }
}

/// The word of the machine's power, among everything that Azure says of its state.
pub(crate) fn power(instance: &Value) -> Option<String> {
    let all = at(instance, "statuses")?.as_array()?;
    let word = |status: &Value| {
        let word = text(status, "code")?.strip_prefix("PowerState/")?;
        Some(word.to_ascii_lowercase())
    };
    all.iter().find_map(word)
}

/// How far the one deployment of a group is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Deployed {
    /// There is none.
    No,
    /// Azure is at work on it.
    AtWork,
    Over {
        is_good: bool,
        /// Why it failed, in Azure's words.
        error: Value,
        is_spot: bool,
    },
}

impl Caller {
    /// The machine of this group, whichever it is.
    pub(crate) async fn server(&self, tag: &RecordId) -> Result<Option<Server>, Refused> {
        let what = "show the server";
        let path = self.own_path(tag, Own::Server);
        let said = match self
            .get(&format!("{path}?$expand=instanceView&{COMPUTE_API}"), what)
            .await
        {
            Ok(said) => said,
            Err(no) if no.is_missing(NO_THING) => return Ok(None),
            Err(other) => return Err(other),
        };
        let vm = needed(&said.body, "properties/vmId", what)?;
        if !is_uuid(vm) {
            return Err(unreadable(what, "its vmId is none"));
        }
        let made_at = time(&said.body, "properties/timeCreated");
        Ok(Some(Server {
            vm: vm.to_ascii_lowercase(),
            made_at: made_at.ok_or_else(|| unreadable(what, "it does not say when it was made"))?,
            state: at(&said.body, "properties/instanceView").and_then(power),
            path: needed(&said.body, "id", what)?.to_owned(),
            region: needed(&said.body, "location", what)?.to_owned(),
            tag: text(&said.body, "tags/anyrig-tag").and_then(|tag| tag.parse().ok()),
            said_at: said.date,
        }))
    }

    /// The machine with exactly this ID. Another one in its place is not it.
    pub(crate) async fn exactly(&self, id: &Id) -> Result<Option<Server>, Refused> {
        let Some(vm) = &id.vm else {
            return Ok(None);
        };
        let server = self.server(&id.tag).await?;
        Ok(server.filter(|server| server.vm.eq_ignore_ascii_case(vm)))
    }

    pub(crate) async fn deployed(&self, tag: &RecordId) -> Result<Deployed, Refused> {
        let what = "show how far the start is";
        let path = format!("{}?{DEPLOY_API}", self.deployment_path(tag));
        let said = match self.get(&path, what).await {
            Ok(said) => said.body,
            Err(no) if no.is_missing(&["DeploymentNotFound", "ResourceGroupNotFound"]) => {
                return Ok(Deployed::No);
            }
            Err(other) => return Err(other),
        };
        let state = needed(&said, "properties/provisioningState", what)?;
        let is_good = state.eq_ignore_ascii_case("Succeeded");
        let is_bad = ["Failed", "Canceled"]
            .iter()
            .any(|bad| state.eq_ignore_ascii_case(bad));
        if !is_good && !is_bad {
            return Ok(Deployed::AtWork);
        }
        Ok(Deployed::Over {
            is_good,
            error: at(&said, "properties/error")
                .cloned()
                .unwrap_or(Value::Null),
            is_spot: at(&said, "properties/parameters/spot/value").and_then(Value::as_bool)
                == Some(true),
        })
    }

    pub(crate) fn deployment_path(&self, tag: &RecordId) -> String {
        let group = self.group_path(tag);
        format!("{group}/providers/Microsoft.Resources/deployments/{DEPLOYMENT}")
    }

    /// The disk and the address by their unique IDs. Only these two bill on their own.
    pub(crate) async fn parts(&self, tag: &RecordId) -> Result<Vec<String>, Refused> {
        let (disk, address) =
            tokio::try_join!(self.own(tag, Own::Disk), self.own(tag, Own::Address))?;
        let mut parts = Vec::new();
        for (found, own) in [(disk, Own::Disk), (address, Own::Address)] {
            if let Some(found) = found {
                parts.push(part(own, &found)?);
            }
        }
        Ok(parts)
    }

    /// Every server of this record. A half-made start and one that Azure has freed are among them, because a
    /// disk or an address of theirs bills on, and an empty list would close the record.
    pub(crate) async fn tagged(
        &self,
        tag: &RecordId,
        region: &str,
    ) -> Result<Vec<Machine>, Refused> {
        let Some(group) = self.group(tag).await? else {
            return Ok(Vec::new());
        };
        if group.region != region {
            let why = format!("the group is in {} and not in {region}", group.region);
            return Err(unreadable("find the server", &why));
        }
        if !group.is_leaving() && self.deployed(tag).await? == Deployed::AtWork {
            let why = format!("Azure is still making server {tag}");
            return Err(Refused::none(FailureKind::NoAnswer, why));
        }
        let (server, parts) = tokio::try_join!(self.server(tag), self.parts(tag))?;
        let asked_at = i64::try_from(tag.millis()).ok();
        let asked_at = asked_at.and_then(|millis| Timestamp::from_millisecond(millis).ok());
        let vm = server.as_ref().map(|server| server.vm.as_str());
        let machine = Machine {
            id: Id::text(tag, vm),
            tag: group.is_of(tag).then(|| tag.clone()),
            pending: group.is_pending(),
            parts,
            // A group does not say when it was made. The record's ID says when it was asked for.
            started_at: match &server {
                Some(server) => server.made_at,
                None => asked_at.unwrap_or(Timestamp::UNIX_EPOCH),
            },
            price_per_hour: None,
        };
        Ok(vec![machine])
    }

    pub(crate) async fn look(&self, id: &Id) -> Result<Option<Machine>, Refused> {
        // One whose state nobody knows counts as running. A machine whose start failed may never get a state, and
        // an error here would keep it from being ended.
        let server = self.exactly(id).await?;
        let Some(server) = server.filter(|server| !server.is_freed()) else {
            return Ok(None);
        };
        let (group, parts) = tokio::try_join!(self.group(&id.tag), self.parts(&id.tag))?;
        let Some(group) = group else {
            return Ok(None);
        };
        Ok(Some(Machine {
            id: Id::text(&id.tag, Some(&server.vm)),
            tag: group.is_of(&id.tag).then(|| id.tag.clone()),
            pending: group.is_pending(),
            parts,
            started_at: server.made_at,
            price_per_hour: None,
        }))
    }

    pub(crate) async fn address(&self, id: &Id) -> Result<Option<Address>, Failure> {
        let Some(server) = self.exactly(id).await? else {
            return Ok(None);
        };
        if !server.is_there()? {
            return Ok(None);
        }
        let address = self.own(&id.tag, Own::Address).await?;
        let Some(host) = address
            .as_ref()
            .and_then(|address| text(address, "properties/ipAddress"))
        else {
            return Ok(None);
        };
        // It goes into the file that ssh reads.
        if host.parse::<std::net::IpAddr>().is_err() {
            let why = format!("Azure says that the server's address is {host:?}");
            return Err(Failure::new(FailureKind::NoAnswer, why));
        }
        Ok(Some(Address {
            host: host.to_owned(),
            port: PORT,
            user: USER.to_owned(),
        }))
    }

    /// Takes the pending mark off the group. The change names every tag, because Azure replaces all of them.
    pub(crate) async fn mark_proved(&self, id: &Id) -> Result<(), Failure> {
        let (server, group) = tokio::try_join!(self.exactly(id), self.group(&id.tag))?;
        let (Some(_), Some(mut group)) = (server, group) else {
            let why = format!(
                "Server {} is not there any more",
                Id::text(&id.tag, id.vm.as_deref())
            );
            return Err(Failure::new(FailureKind::NoAnswer, why));
        };
        if !group.is_of(&id.tag) {
            let why = "The server's group carries the tag of another one";
            return Err(Failure::new(FailureKind::NotAllowed, why));
        }
        group.tags.insert(STATE.to_owned(), PROVED.to_owned());
        let path = format!("{}?{GROUPS_API}", self.group_path(&id.tag));
        let body = json!({ "tags": group.tags });
        self.change("PATCH", &path, Some(&body), "mark the server as proved")
            .await?;
        Ok(())
    }

    /// Why a server does not run any more, as far as what is left of it says that. After its group is gone,
    /// nobody can say it.
    pub(crate) async fn why_gone(&self, id: &Id) -> Result<WhyGone, Refused> {
        if self.group(&id.tag).await?.is_none() {
            return Ok(WhyGone::CannotTell(None));
        }
        match self.exactly(id).await? {
            Some(server) if server.is_there()? => Ok(WhyGone::CannotTell(Some(
                "Azure says that it still runs".to_owned(),
            ))),
            // Only the schedule or a person frees a machine. An eviction deletes it.
            Some(_) => Ok(WhyGone::Ended),
            None => Ok(match self.deployed(&id.tag).await? {
                Deployed::Over { is_spot: true, .. } => WhyGone::TakenBack,
                _ => WhyGone::CannotTell(None),
            }),
        }
    }
}

/// The unique ID of a disk or an address, as anyrig keeps it.
pub(crate) fn part(own: Own, value: &Value) -> Result<String, Refused> {
    let field = match own {
        Own::Disk => "properties/uniqueId",
        _ => "properties/resourceGuid",
    };
    let id = needed(value, field, "show a part of the server")?;
    Ok(format!("{}/{}", own.name(), id.to_ascii_lowercase()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_machine_that_azure_calls_freed_counts_as_freed() {
        let server = |state: Option<&str>| Server {
            vm: String::new(),
            made_at: Timestamp::UNIX_EPOCH,
            state: state.map(str::to_owned),
            path: String::new(),
            region: String::new(),
            tag: None,
            said_at: None,
        };
        assert!(server(Some("deallocated")).is_freed());
        for unknown in [None, Some("unknown")] {
            assert!(!server(unknown).is_freed(), "{unknown:?}");
            assert!(server(unknown).is_there().is_err(), "{unknown:?}");
        }
        assert_eq!(server(Some("stopped")).is_there().ok(), Some(true));
    }
}
