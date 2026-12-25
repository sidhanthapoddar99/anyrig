//! `anyrig ps --all`: what the accounts hold, whoever started it. It shows no way to end what this computer
//! did not start, because anyrig never ends that.

use anyrig_actions::everything::{Held, Holding, Whose};
use anyrig_types::words::span;
use jiff::Timestamp;

use crate::table::table;

pub(crate) fn text(all: &[Holding], now: Timestamp) -> String {
    if all.is_empty() {
        return "\nNo account is set up, so nobody was asked.\n".to_owned();
    }
    let mut text = "\nOn your accounts, whoever started it:\n".to_owned();
    let columns = [
        ("What", false),
        ("Name", false),
        ("Whose", false),
        ("Type", false),
        ("State", false),
        ("Age", true),
        ("End planned at its start", false),
        ("Account", false),
        ("Region", false),
        ("Provider's ID", false),
    ];
    let rows = all
        .iter()
        .flat_map(|its| its.things.iter().map(|one| row(its, one, now)));
    let rows: Vec<_> = rows.collect();
    if rows.is_empty() {
        text += "Nothing that costs money was seen.\n";
    } else {
        text += &table(columns, &rows);
    }
    text.push('\n');
    for its in all {
        if !its.regions.is_empty() {
            text += &format!("{}: looked in {}\n", its.account, its.regions.join(", "));
        }
        if let Some(why) = &its.old {
            text += &format!("{}: an old list. {why}\n", its.account);
        }
        if let Some(why) = &its.problem {
            text += &format!(
                "{}: not seen, so there may be more. {}. To fix it: {}\n",
                its.not_seen(),
                why.message.trim_end_matches('.'),
                why.fix
            );
        }
    }
    let is_strange = |its: &Holding| its.things.iter().any(|one| one.whose != Whose::Ours);
    if all.iter().any(is_strange) {
        text += "anyrig ends only what this computer started. End the rest where it was started.\n";
    }
    text
}

fn row(its: &Holding, one: &Held, now: Timestamp) -> [String; 10] {
    let or_not = |text: &Option<String>| text.clone().unwrap_or_else(|| "-".to_owned());
    let end = one.planned_end.map(|end| match end > now {
        true => format!("in {}", span(end.duration_since(now))),
        false => format!("{} ago", span(now.duration_since(end))),
    });
    [
        one.kind.word().to_owned(),
        or_not(&one.name),
        one.whose_text.clone(),
        or_not(&one.server_type),
        one.state.clone(),
        or_not(&one.started_at.map(|at| span(now.duration_since(at)))),
        or_not(&end),
        its.account.clone(),
        one.region.clone(),
        one.id.clone(),
    ]
}
