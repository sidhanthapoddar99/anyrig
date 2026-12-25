//! The sums of a bill beside the count.

use anyrig_caps::Book;
use anyrig_provider_contract::{LineKind, Part, Thing};
use anyrig_store::money::{KeptBill, KeptLine, KeptTags};
use anyrig_types::cause::Refusal;
use jiff::{Timestamp, tz::TimeZone};

use super::{Comparison, Name, State, explain};
use crate::{Desk, Net, keep};

/// What this computer made, with the lines of the bill that are about it.
pub(super) struct Ours<'a, 'b> {
    pub(super) book: &'a Book<'b>,
    pub(super) servers: &'a [explain::Its<'a, 'b>],
    pub(super) kept: &'a [explain::ItsKept<'a, 'b>],
    /// The lines about what this computer made and whose records nobody can read.
    pub(super) unread: &'a [&'a KeptLine],
    /// The lines that are about none of these.
    pub(super) free: &'a [&'a KeptLine],
}

impl Ours<'_, '_> {
    /// The lines of all that can be read here.
    fn lines(&self) -> impl Iterator<Item = &explain::Read<'_>> {
        let servers = self.servers.iter().flat_map(|its| &its.lines);
        servers.chain(self.kept.iter().flat_map(|its| &its.lines))
    }

    /// Whether a line has the tag of a server and is no part of it, such as for a snapshot that a person made of its
    /// disk. It is on nobody else's account, so it stands in the difference, and nothing explains it.
    fn has_copied_tag(&self, line: &KeptLine, part: Part) -> bool {
        let mut servers = self.book.servers.iter();
        let tag = line.tag.as_ref().filter(|_| is_kept(part));
        tag.is_some_and(|tag| servers.any(|its| its.record.id == *tag))
    }
}

/// What lines like this use together, in millionths of a dollar.
fn used<'a>(
    lines: impl Iterator<Item = &'a &'a KeptLine>,
    which: impl Fn(&KeptLine, Part) -> bool,
) -> Result<i128, Refusal> {
    let mut sum = 0;
    for line in lines {
        let (kind, part) = keep::read(line)?;
        if kind == LineKind::Use && which(line, part) {
            sum += i128::from(line.amount.micros());
        }
    }
    Ok(sum)
}

/// `cut` is where the provider cuts the month: its zone, and the two edges.
pub(super) fn side_by_side(
    out: &mut Comparison,
    bill: &KeptBill,
    its: &Ours<'_, '_>,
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
    let is_told_apart = !its.unread.is_empty() || its.lines().next().is_some();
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
        // It says how only where something that is kept has no line.
        KeptTags::SeenOfServers { fix } if its.kept.iter().any(|one| one.lines.is_empty()) => {
            out.fix = Some(fix.clone());
        }
        KeptTags::CannotTell | KeptTags::Seen | KeptTags::SeenOfServers { .. } => {}
    }
    let not_read = used(its.unread.iter(), |_, _| true)?;
    let copied = used(its.free.iter(), |line, part| its.has_copied_tag(line, part))?;
    let ours: i128 = its
        .lines()
        .filter(|(kind, _, _)| *kind == LineKind::Use)
        .map(|(_, _, line)| i128::from(line.amount.micros()))
        .sum();
    let ours = ours + not_read + copied;
    let not_told = used(its.free.iter(), |line, part| {
        let is_nameless = line.tag.is_none() && line.thing.is_none();
        is_nameless && (is_kept(part) || part == Part::Traffic)
    })?;
    let billed = ours + taxes + credits + refunds;
    let difference = billed - i128::from(out.counted.micros());
    let mut sums = explain::Sums::default();
    for one in its.servers {
        one.explain(bill, cut, &mut sums)?;
    }
    for one in its.kept {
        one.explain(bill, cut.1, &mut sums)?;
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
    out.not_told = Some(net(not_told)?.amount);
    out.not_ours = Some(net(use_of_all - ours - not_told)?.amount);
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

/// Whether a line is about something that this computer made and whose record nobody can read. Such a line is
/// ours, because "not started by anyrig here" would hide a server that may still run.
pub(super) fn is_unread(desk: Desk<'_>, book: &Book<'_>, line: &KeptLine) -> bool {
    match (&line.tag, &line.thing) {
        (Some(tag), _) => book.is_unread(tag),
        (None, Some(thing)) => desk.lost.contains(thing) || book.is_unread_at_provider(thing),
        (None, None) => false,
    }
}

/// Whether a line is for something that bills on its own and never as a part of a server.
pub(super) const fn is_kept(part: Part) -> bool {
    matches!(
        part,
        Part::Of(Thing::Snapshot | Thing::Image | Thing::Bucket)
    )
}

/// Whether a line is for the machine itself, which is what the price at the start covers.
pub(super) const fn is_machine(part: Part) -> bool {
    matches!(part, Part::Of(Thing::Server | Thing::Disk | Thing::Address))
}

pub(super) fn net(micros: i128) -> Result<Net, Refusal> {
    Net::of(micros).ok_or_else(|| Refusal::internal("A bill is too large to count"))
}
