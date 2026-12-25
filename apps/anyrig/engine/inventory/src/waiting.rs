//! What waiting costs: the servers that a pool keeps ready and that nobody has taken yet.

use std::collections::BTreeMap;

use anyrig_caps::sum;
use anyrig_types::{
    cause::Refusal,
    started_for::What,
    words::{clean, price},
};

use crate::view::{ServerView, WaitingView};

pub(crate) fn among(servers: &[&ServerView]) -> Result<Vec<WaitingView>, Refusal> {
    let mut pools: BTreeMap<&str, Vec<&ServerView>> = BTreeMap::new();
    for server in servers {
        if let Some(its) = &server.started_for
            && its.what == What::Pool
        {
            pools.entry(&its.name).or_default().push(server);
        }
    }
    let views = pools.into_iter().map(|(pool, all)| view(pool, &all));
    views.filter_map(Result::transpose).collect()
}

fn view(pool: &str, all: &[&ServerView]) -> Result<Option<WaitingView>, Refusal> {
    let waits = |one: &&&ServerView| one.open && one.is_waiting();
    let waiting: Vec<_> = all.iter().filter(waits).collect();
    let Some(oldest) = waiting.iter().map(|one| one.begin()).min() else {
        return Ok(None);
    };
    let given = all
        .iter()
        .filter_map(|one| one.started_for.as_ref()?.given_at);
    let price_per_hour = sum(waiting.iter().map(|one| one.price_per_hour))?;
    let servers = match waiting.len() {
        1 => "1 server waits".to_owned(),
        many => format!("{many} servers wait"),
    };
    Ok(Some(WaitingView {
        pool: pool.to_owned(),
        price_per_hour,
        since: given.fold(oldest, |since, at| since.max(at)),
        text: format!(
            "{servers} in pool {} for {}",
            clean(pool),
            price(price_per_hour)
        ),
        servers: waiting.iter().map(|one| one.id.clone()).collect(),
    }))
}
