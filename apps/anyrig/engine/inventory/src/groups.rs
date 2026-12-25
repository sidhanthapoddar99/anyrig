//! The servers that belong together: those with one value of the label `group`.

use std::collections::BTreeMap;

use anyrig_caps::sum;
use anyrig_types::{cause::Refusal, id::RecordId, money::Usd, server::Group};

use crate::view::{GroupView, ServerView};

/// The groups among these servers. A server that is gone counts only beside an open one of its own request,
/// because a name is used again and again, and yesterday's servers are not part of today's group.
pub(crate) fn among(servers: &[&ServerView]) -> Result<Vec<GroupView>, Refusal> {
    let mut by_name: BTreeMap<&str, Vec<&ServerView>> = BTreeMap::new();
    for server in servers {
        if let Some(name) = server.labels.get(Group::LABEL) {
            by_name.entry(name).or_default().push(server);
        }
    }
    let groups = by_name.into_iter().map(|(name, all)| group(name, &all));
    let mut groups: Vec<_> = groups
        .filter_map(Result::transpose)
        .collect::<Result<_, _>>()?;
    groups.sort_by_key(|group| group.first_end);
    Ok(groups)
}

fn group(name: &str, all: &[&ServerView]) -> Result<Option<GroupView>, Refusal> {
    let open = || all.iter().filter(|one| one.open);
    let Some(first_end) = open().map(|one| one.end()).min() else {
        return Ok(None);
    };
    let is_of_an_open_one = |one: &ServerView| {
        let its = request(one);
        its.is_some() && open().any(|other| request(other) == its)
    };
    let mut servers: Vec<_> = all
        .iter()
        .filter(|one| one.open || is_of_an_open_one(one))
        .collect();
    servers.sort_by_key(|one| {
        let number = one.group.as_ref().map(|its| its.number);
        (request(one).unwrap_or(&one.id), number, &one.id)
    });
    let is_one_request = servers
        .iter()
        .all(|one| request(one) == request(servers[0]));
    let asked = servers[0].group.as_ref().map(|its| its.asked);
    Ok(Some(GroupView {
        name: name.to_owned(),
        open_servers: open().count(),
        asked: asked.filter(|_| is_one_request),
        price_per_hour: sum(open().map(|one| one.price_per_hour))?,
        cost_so_far: all_or_none(servers.iter().map(|one| one.cost_so_far))?,
        // Nothing more comes of one that is gone, and what was set aside for it is free again.
        most_it_can_cost: all_or_none(servers.iter().map(|one| {
            if one.open {
                one.most_it_can_cost
            } else {
                one.cost_so_far
            }
        }))?,
        first_end,
        servers: servers.into_iter().map(|one| one.id.clone()).collect(),
    }))
}

/// The start that a server was a part of. Nothing for one that was asked for alone.
fn request(server: &ServerView) -> Option<&RecordId> {
    server.group.as_ref().map(|its| &its.id)
}

/// The sum, and nothing when one amount cannot be told, because a sum without it would look like all.
fn all_or_none(amounts: impl Iterator<Item = Option<Usd>>) -> Result<Option<Usd>, Refusal> {
    let all: Option<Vec<_>> = amounts.collect();
    all.map(|all| sum(all.into_iter())).transpose()
}
