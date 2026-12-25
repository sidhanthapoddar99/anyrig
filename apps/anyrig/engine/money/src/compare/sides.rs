//! The sums of a bill beside the count.

use anyrig_caps::Book;
use anyrig_provider_contract::{LineKind, Part, Thing};
use anyrig_store::money::{KeptBill, KeptLine, KeptTags};
use anyrig_types::cause::Refusal;
use jiff::{Timestamp, tz::TimeZone};

use super::{Comparison, Name, State, explain};
use crate::{Desk, Net, keep};

/// `unread` are the lines about servers that this computer started and whose records nobody can read. `cut` is where
/// the provider cuts the month: its zone, and the two edges.
pub(super) fn side_by_side(
    out: &mut Comparison,
    bill: &KeptBill,
    servers: &[explain::Its<'_, '_>],
    unread: &[&KeptLine],
    cut: (&TimeZone, (Timestamp, Timestamp)),
) -> Result<(), Refusal> {
    let mut all = 0_i128;
    let (mut use_of_all, mut taxes, mut credits, mut refunds) = (0_i128, 0_i128, 0_i128, 0_i128);
    for line in &bill.lines {
        let micros = i128::from(line.amount.micros());
        let (sum, sign) = match keep::read(line)?.0 {
            LineKind::Use => (&mut use_of_all, 1),
            LineKind::Tax => (&mut taxes, 1),
            LineKind::Credit => (&mut credits, -1),
            LineKind::Refund => (&mut refunds, -1),
        };
        *sum += sign * micros;
        all += sign * micros;
    }
    out.whole = Some(net(all)?);
    let is_told_apart = !unread.is_empty() || servers.iter().any(|its| !its.lines.is_empty());
    match &bill.tags {
        KeptTags::NotSwitchedOn { fix } => {
            out.state = State::TagNotOn;
            "The account does not show anyrig's tag in its bill, so nobody can tell which part of it is anyrig's"
                .clone_into(&mut out.says);
            out.fix = Some(fix.clone());
            return Ok(());
        }
        KeptTags::CannotTell if !is_told_apart && use_of_all > 0 => {
            out.state = State::Cannot;
            "The bill names nothing that anyrig started, so nobody can tell which part of it is anyrig's"
                .clone_into(&mut out.says);
            return Ok(());
        }
        KeptTags::CannotTell | KeptTags::Seen => {}
    }
    let mut not_read = 0_i128;
    for line in unread {
        if keep::read(line)?.0 == LineKind::Use {
            not_read += i128::from(line.amount.micros());
        }
    }
    let ours: i128 = servers
        .iter()
        .flat_map(|its| &its.lines)
        .filter(|(kind, _, _)| *kind == LineKind::Use)
        .map(|(_, _, line)| i128::from(line.amount.micros()))
        .sum();
    let ours = ours + not_read;
    let billed = ours + taxes + credits + refunds;
    let difference = billed - i128::from(out.counted.micros());
    let mut sums = explain::Sums::default();
    for its in servers {
        its.explain(bill, cut, &mut sums)?;
    }
    sums.add(Name::Unread, not_read);
    sums.add(Name::Tax, taxes);
    sums.add(Name::Credit, credits);
    sums.add(Name::Refund, refunds);
    // What the names together leave over is shown, and never pushed into one of them.
    sums.add(Name::NotExplained, difference - sums.all());
    out.gaps = sums.gaps()?;
    out.billed = Some(net(billed)?);
    out.difference = Some(net(difference)?);
    out.not_ours = Some(net(use_of_all - ours)?.amount);
    let is_final = bill.is_final;
    out.state = if is_final {
        State::Compared
    } else {
        State::NotFinal
    };
    let says = match (is_final, bill.counted_until) {
        (true, _) => "The provider will not change this bill any more",
        (false, Some(_)) => "The provider may still change this bill",
        (false, None) => {
            "The provider may still change this bill, and does not say until when it has counted"
        }
    };
    says.clone_into(&mut out.says);
    Ok(())
}

/// Whether a line is about a server that this computer started and whose record nobody can read. Such a line is
/// ours, because "not started by anyrig here" would hide a server that may still run.
pub(super) fn is_unread(desk: Desk<'_>, book: &Book<'_>, line: &KeptLine) -> bool {
    match (&line.tag, &line.thing) {
        (Some(tag), _) => book.is_unread(tag),
        (None, Some(thing)) => desk.lost.contains(thing) || book.is_unread_at_provider(thing),
        (None, None) => false,
    }
}

/// Whether a line is for the machine itself, which is what the price at the start covers.
pub(super) const fn is_machine(part: Part) -> bool {
    matches!(part, Part::Of(Thing::Server | Thing::Disk | Thing::Address))
}

pub(super) fn net(micros: i128) -> Result<Net, Refusal> {
    Net::of(micros).ok_or_else(|| Refusal::internal("A bill is too large to count"))
}
