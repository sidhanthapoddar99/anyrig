//! Where a job should run, over all accounts, with the reason and the next best.

use anyrig_actions::{
    choose::{Chosen, Machine, Skipped},
    given,
    jobs::JobSearch,
    start::How,
};
use anyrig_types::{
    money::Usd,
    words::{clean, cost},
};

use super::{Cx, View, asked};
use crate::{
    theme::Role,
    widgets::{Block, Boxed, Cell, Column, Entry, Item, Table},
};

/// What the typed words ask for. A word with `=` is what the job needs, a time is how long it runs, and `spot`
/// or `any` is how it may be paid for. `account=` and `region=` name a place, and `traffic=` says what is sent to the
/// internet. Every other word names a type.
pub(crate) fn search(typed: &str) -> JobSearch {
    let mut search = JobSearch {
        // Here a person asks over all accounts. `anyrig choose` keeps to the default one.
        account: anyrig_actions::ANY.to_owned(),
        ..JobSearch::default()
    };
    for word in typed.split_whitespace() {
        let named = word.split_once('=');
        let named = named.map(|(name, value)| (name, value.trim_matches(',')));
        match word {
            _ if let Some(("account", name)) = named => name.clone_into(&mut search.account),
            _ if let Some(("region", name)) = named => name.clone_into(&mut search.region),
            _ if let Some(("traffic", all)) = named => all.clone_into(&mut search.traffic_out),
            "spot" => search.capacity = How::Spot,
            "any" => search.capacity = How::Any,
            _ if word.contains('=') => {
                if !search.need.is_empty() {
                    search.need.push(',');
                }
                search.need.push_str(word.trim_matches(','));
            }
            _ if given::time(word).is_ok() => word.clone_into(&mut search.time),
            _ => word.clone_into(&mut search.server_type),
        }
    }
    search
}

pub(super) fn choose(cx: &Cx<'_>) -> View {
    let look = &cx.desk.looks.choose;
    let how = "Press / and write what the job needs and how long it runs, such as cpus=8,mem=32G 4h. Add spot, or \
               any for whichever is cheaper, traffic=100G for what it sends to the internet, and account=<name> to \
               look at one account alone. This only looks.";
    let mut items = vec![Item::Words(how.to_owned(), Role::Dim)];
    items.extend(asked(look, "Asking your accounts what they can rent.", cx));
    let mut blocks = vec![Block::Boxed(Boxed::new("", items))];
    if let Some((chosen, _)) = &look.said {
        blocks.push(Block::Boxed(Boxed::new("Best", best(chosen))));
        blocks.push(Block::Table(left_out(chosen, cx)));
    }
    View::of(blocks)
}

fn known(amount: Option<Usd>) -> String {
    amount.map_or_else(|| "not known".to_owned(), cost)
}

fn best(chosen: &Chosen) -> Vec<Item> {
    let fact = |name, words: String| Item::Fact(name, clean(&words), Role::Text);
    let machine = &chosen.machine;
    let mut items = vec![
        Item::Words(clean(&chosen.reason), Role::Accent),
        Item::Gap,
        fact("Machine", machine.name.clone()),
    ];
    items.extend(machine.region.clone().map(|region| fact("Region", region)));
    items.extend(machine.host.clone().map(|host| fact("Whose machine", host)));
    items.extend([
        fact("Expected cost", known(chosen.expected)),
        fact("Most it can cost", known(chosen.most)),
    ]);
    items.extend(chosen.command.clone().map(|its| fact("Start it", its)));
    if let Some(next) = &chosen.next {
        items.push(fact("Next best", next.says.clone()));
        items.extend(next.command.clone().map(|its| fact("Start that", its)));
    }
    let accounts = chosen.left_out.accounts.iter();
    let accounts = accounts.map(|one| format!("{}: {}. {}", one.account, one.says, one.fix));
    let own = chosen.own_says().map(|its| its + ".");
    let notes = accounts.chain(own).chain(chosen.notes.iter().cloned());
    items.extend(notes.map(|words| Item::Words(clean(&words), Role::Dim)));
    items
}

fn left_out(chosen: &Chosen, cx: &Cx<'_>) -> Table {
    let columns = vec![
        Column::new("Left out", 16, 34, 0),
        Column::new("Account", 7, 18, 2),
        Column::new("Region", 8, 18, 3),
        Column::new("Cost", 8, 12, 0).right(),
        Column::new("Why", 12, 24, 0),
    ];
    let table = Table::new("What could not run it", columns, "Nothing was left out.");
    let entry = |(at, one): (usize, &Skipped)| {
        let Machine {
            name,
            account,
            region,
            server_type,
            ..
        } = &one.machine;
        let word = |word: &Option<String>| match word {
            Some(word) => Cell::words(word, Role::Dim),
            None => Cell::missing("—"),
        };
        Entry {
            id: format!("left-out:{at}"),
            cells: vec![
                Cell::words(server_type.as_ref().unwrap_or(name), Role::Text),
                word(account),
                word(region),
                match one.expected {
                    Some(amount) => Cell::number(cost(amount), amount.micros(), Role::Text),
                    None => Cell::missing("not known"),
                },
                Cell::words(&one.why, Role::Dim),
            ],
            also: Vec::new(),
        }
    };
    let rows = chosen.left_out.cheapest.iter().enumerate();
    // The words are the question here, and nothing to look for in the rows.
    table
        .entries(rows.map(entry).collect())
        .arranged("", cx.sort)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_words_of_a_job_stand_in_any_order() {
        let job = search("4h cpus=8,mem=32G any gpu=1");
        assert_eq!(job.need, "cpus=8,mem=32G,gpu=1");
        assert_eq!((job.time.as_str(), job.capacity), ("4h", How::Any));
        assert_eq!(
            (job.account.as_str(), job.server_type.as_str()),
            ("any", "")
        );
        assert_eq!(search("t3.small 90m").server_type, "t3.small");
        let named = search("cpus=8 account=colab traffic=100G region=here");
        assert_eq!(
            (named.need.as_str(), named.account.as_str()),
            ("cpus=8", "colab")
        );
        assert_eq!(
            (named.region.as_str(), named.traffic_out.as_str()),
            ("here", "100G")
        );
    }
}
