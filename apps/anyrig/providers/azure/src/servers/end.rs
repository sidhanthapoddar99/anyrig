//! Ending a server, and being certain that all of it is gone.
//!
//! One request deletes the whole group, and Azure finishes that without this computer. It is sent only when the
//! group holds nothing but what anyrig made. With something of somebody else in it, only anyrig's own things are
//! deleted, by their exact paths, because letting the machine bill on would be worse.

use anyrig_provider_contract::{Failure, FailureKind};
use anyrig_types::id::RecordId;
use jiff::{SignedDuration, Timestamp};
use serde_json::Value;

use crate::{
    call::Caller,
    group::{GROUPS_API, Id, NO_GROUP, NO_THING, Own},
    refused::Refused,
    server::part,
    value::{needed, text},
};

/// For this long after a start, "there is no such group" may be said of one that Azure is still making. Azure
/// names no number, and a start is over within minutes.
const HIDES: SignedDuration = SignedDuration::from_mins(15);

/// What lies in a group.
struct Inventory {
    own: Vec<Own>,
    /// The paths of everything that anyrig did not make.
    strangers: Vec<String>,
}

fn refused(why: String) -> Failure {
    Failure::new(FailureKind::NotAllowed, why)
        .with_fix("Look at the group in the Azure portal, and end the right server there")
}

impl Caller {
    pub(crate) async fn end(&self, id: &Id, parts: &[String]) -> Result<(), Failure> {
        let Some(group) = self.group(&id.tag).await? else {
            return Ok(());
        };
        if !group.is_of(&id.tag) {
            let name = crate::group::name(&id.tag);
            return Err(refused(format!(
                "The group {name} does not carry the tag of its server, so anyrig deletes nothing in it"
            )));
        }
        if group.is_leaving() {
            self.saw_leaving(&id.tag);
            return Ok(());
        }
        self.is_ours(id).await?;
        let inventory = self.inventory(id, parts).await?;
        if inventory.strangers.is_empty() {
            Ok(self.delete_group(&id.tag).await?)
        } else {
            self.delete_own(id, &inventory).await
        }
    }

    /// Refuses when another machine stands in the place of ours.
    async fn is_ours(&self, id: &Id) -> Result<(), Failure> {
        let Some(server) = self.server(&id.tag).await? else {
            return Ok(());
        };
        let is_ours = match &id.vm {
            Some(vm) => server.vm.eq_ignore_ascii_case(vm),
            // When this group was found, its machine was not there yet. The name of the group was made for one
            // start alone and holds 80 random bits, and Azure had said before that no such group was there. So a
            // machine in it that carries the tag too can only come from that start.
            None => server.tag.as_ref() == Some(&id.tag),
        };
        if is_ours {
            return Ok(());
        }
        Err(refused(format!(
            "Another machine, {}, stands in the place of server {}, so anyrig deletes nothing there",
            server.vm, id.tag
        )))
    }

    /// Everything in the group, read whole or not at all.
    async fn inventory(&self, id: &Id, parts: &[String]) -> Result<Inventory, Refused> {
        let what = "list what is in the server's group";
        let path = format!("{}/resources?{GROUPS_API}", self.group_path(&id.tag));
        let mut inventory = Inventory {
            own: Vec::new(),
            strangers: Vec::new(),
        };
        for thing in self.all(&path, what).await? {
            let (kind, name) = (needed(&thing, "type", what)?, needed(&thing, "name", what)?);
            let own = Own::ALL.into_iter().find(|own| {
                own.kind().eq_ignore_ascii_case(kind) && own.name().eq_ignore_ascii_case(name)
            });
            match own {
                Some(own) if self.is_that_part(id, own, parts).await? => inventory.own.push(own),
                None if is_below_the_server(kind, name) => {}
                _ => inventory
                    .strangers
                    .push(needed(&thing, "id", what)?.to_owned()),
            }
        }
        Ok(inventory)
    }

    /// A disk or an address with the right name can still be another one than the start made.
    async fn is_that_part(&self, id: &Id, own: Own, parts: &[String]) -> Result<bool, Refused> {
        if !matches!(own, Own::Disk | Own::Address) || id.vm.is_none() {
            return Ok(true);
        }
        Ok(match self.own(&id.tag, own).await? {
            Some(found) => parts.contains(&part(own, &found)?),
            None => true,
        })
    }

    pub(crate) async fn delete_group(&self, tag: &RecordId) -> Result<(), Refused> {
        let path = format!(
            "{}?forceDeletionTypes=Microsoft.Compute/virtualMachines&{GROUPS_API}",
            self.group_path(tag)
        );
        match self
            .change("DELETE", &path, None, "delete the server's group")
            .await
        {
            // Only a group that was there can be seen to go. One that is not there may still be coming.
            Ok(_) => self.saw_leaving(tag),
            Err(no) if no.is_missing(NO_GROUP) => {}
            Err(other) => return Err(other),
        }
        Ok(())
    }

    /// Asks for the end of only what the start made, as far as Azure takes it now. It never waits, because the
    /// engine asks again until all of it is gone. The machine goes first, because everything else hangs on it.
    async fn delete_own(&self, id: &Id, inventory: &Inventory) -> Result<(), Failure> {
        let mut left = Vec::new();
        let own = Own::ALL.into_iter();
        for own in own.filter(|own| inventory.own.contains(own)) {
            let Some(found) = self.own(&id.tag, own).await? else {
                continue;
            };
            // Asked again while it goes, Azure would only count requests.
            if !is_leaving(&found) {
                match self.delete_one(&id.tag, own).await {
                    Err(no) if own.must_go() && no.failure.kind == FailureKind::NotAllowed => {
                        return Err(no.into());
                    }
                    // One thing still holds another one for a while.
                    Err(no) if own.must_go() => {
                        left.push(format!("{} ({})", own.name(), no.failure.message));
                    }
                    _ => {}
                }
            }
            if own == Own::Server {
                break;
            }
        }
        if left.is_empty() {
            return Ok(());
        }
        Err(Failure::new(
            FailureKind::NoAnswer,
            format!(
                "Azure has not deleted all of server {} yet: {}. The group stays, because this in it is not \
                 anyrig's: {}",
                id.tag,
                left.join(", "),
                inventory.strangers.join(", ")
            ),
        ))
    }

    async fn delete_one(&self, tag: &RecordId, own: Own) -> Result<(), Refused> {
        let force = match own {
            Own::Server => "forceDeletion=true&",
            _ => "",
        };
        let path = format!("{}?{force}{}", self.own_path(tag, own), own.api());
        match self
            .change("DELETE", &path, None, "delete a part of the server")
            .await
        {
            Err(no) if no.is_missing(NO_THING) => Ok(()),
            other => other.map(drop),
        }
    }

    /// Only Azure's own word counts: that it knows no such group. Soon after a start it may say so of one that
    /// is still coming, unless this program saw the group go.
    pub(crate) async fn is_gone(
        &self,
        id: &Id,
        parts: &[String],
        since: Timestamp,
    ) -> Result<bool, Refused> {
        let is_long_ago = self.clock.now().duration_since(since) > HIDES;
        let Some(group) = self.group(&id.tag).await? else {
            return Ok(is_long_ago || self.has_seen_leaving(&id.tag));
        };
        if group.is_leaving() {
            self.saw_leaving(&id.tag);
            return Ok(false);
        }
        // An empty group is one that a delete has not reached yet. One with a stranger in it stays.
        let inventory = self.inventory(id, parts).await?;
        if inventory.strangers.is_empty() || !is_long_ago {
            return Ok(false);
        }
        // The list can lag behind, so each thing is asked for by its path. What costs nothing may stay when a
        // stranger's thing uses it, because Azure never deletes it then. While it goes, it is waited for.
        for own in Own::ALL {
            let Some(found) = self.own(&id.tag, own).await? else {
                continue;
            };
            let is_open = own.must_go() || is_leaving(&found);
            if is_open && self.is_still_ours(id, own, parts, &found)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn is_still_ours(
        &self,
        id: &Id,
        own: Own,
        parts: &[String],
        found: &Value,
    ) -> Result<bool, Refused> {
        Ok(match (own, &id.vm) {
            (Own::Server, Some(vm)) => {
                needed(found, "properties/vmId", "show the server")?.eq_ignore_ascii_case(vm)
            }
            (Own::Disk | Own::Address, Some(_)) => parts.contains(&part(own, found)?),
            _ => true,
        })
    }

    fn leaving(&self) -> std::sync::MutexGuard<'_, std::collections::BTreeSet<RecordId>> {
        let held = self.leaving.lock();
        held.unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(crate) fn saw_leaving(&self, tag: &RecordId) {
        self.leaving().insert(tag.clone());
    }

    pub(crate) fn has_seen_leaving(&self, tag: &RecordId) -> bool {
        self.leaving().contains(tag)
    }
}

/// Whether Azure is deleting it already.
fn is_leaving(found: &Value) -> bool {
    text(found, "properties/provisioningState")
        .is_some_and(|state| state.eq_ignore_ascii_case("Deleting"))
}

/// Something such as an extension, which is a part of the machine and goes with it.
fn is_below_the_server(kind: &str, name: &str) -> bool {
    let (kind, name) = (kind.to_ascii_lowercase(), name.to_ascii_lowercase());
    kind.starts_with("microsoft.compute/virtualmachines/") && name.starts_with("server/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_is_below_the_machine_goes_with_it() {
        let below = is_below_the_server;
        assert!(below(
            "Microsoft.Compute/virtualMachines/extensions",
            "server/Agent"
        ));
        assert!(!below("Microsoft.Compute/virtualMachines", "server2"));
        assert!(!below(
            "Microsoft.Compute/virtualMachines/extensions",
            "server2/Agent"
        ));
        assert!(!below("Microsoft.Storage/storageAccounts", "server/x"));
    }
}
