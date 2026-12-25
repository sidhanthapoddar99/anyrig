//! What a server did while a command ran on it, as charts over the same time.

use std::rc::Rc;

use anyrig_inventory::{
    measure::{Measure, length, rhythm, unseen},
    samples::{RunSamples, Summary},
    view::RunView,
};
use anyrig_types::words::span;
use jiff::SignedDuration;

use super::{Cx, refused};
use crate::{
    theme::Role,
    widgets::{Area, Block, Boxed, Item, UNSEEN},
};

const TITLE: &str = "What its server did";

/// Nothing for a run without samples.
pub(super) fn blocks(run: &RunView, cx: &Cx<'_>) -> Vec<Block> {
    if !run.is_sampled {
        return Vec::new();
    }
    let one = |words: &str| vec![Item::Words(words.to_owned(), Role::Dim)];
    let boxed = |items| vec![Block::Boxed(Boxed::new(TITLE, items))];
    if cx.opened != Some(run.id.as_str()) {
        return boxed(one("Open it to see its samples as charts."));
    }
    let look = cx.desk.looks.samples(&run.id);
    let Some((all, _)) = look.and_then(|look| look.said.as_ref()) else {
        let refusal = look.and_then(|look| look.refusal.as_ref());
        return boxed(refusal.map_or_else(|| one("Reading its samples."), refused));
    };
    let mut items = vec![Item::Fact("Samples", rhythm(all), Role::Text)];
    if let Some(unseen) = unseen(all) {
        let words = format!("{unseen}. The charts show {UNSEEN} there");
        items.push(Item::Fact("Nobody saw", words, Role::Warn));
    }
    if let Some(why) = look.and_then(|look| look.refusal.as_ref()) {
        items.extend(refused(why));
    }
    let Some(summary) = all.summary else {
        items.push(Item::Words(
            "The first sample is not here yet.".to_owned(),
            Role::Dim,
        ));
        return boxed(items);
    };
    let not_known = all.not_known.iter();
    items.extend(not_known.map(|what| Item::Fact("Not known", what.clone(), Role::Dim)));
    let mut blocks = boxed(items);
    let all = Rc::new((**all).clone());
    // The two of a pair belong together, such as what is read and what is written.
    for pair in Measure::ALL.chunks(2) {
        let mut areas = pair.iter().filter_map(|one| area(*one, &all, &summary));
        blocks.extend(match (areas.next(), areas.next()) {
            (Some(one), Some(other)) => Some(Block::Pair(Box::new([one, other]))),
            (one, _) => one,
        });
    }
    blocks
}

/// Nothing for what no sample has, such as a GPU that is not there.
fn area(one: Measure, all: &Rc<RunSamples>, summary: &Summary) -> Option<Block> {
    let [average, highest] = one.figures(summary)?;
    let top = one.top(all);
    let drawn = all.clone();
    Some(Block::Area(Area {
        title: one.title(),
        note: one.limit(all),
        figures: format!("average {average}, highest {highest}"),
        top,
        labels: [one.text(top), one.text(0.0)],
        long: span(SignedDuration::from_secs(length(all).into())),
        columns: Box::new(move |columns| one.columns(&drawn, columns)),
    }))
}
