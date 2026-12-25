//! How files are put together into one run of the script, and what a large one is cut into.

use anyrig_access::Moved;
use anyrig_types::cause::Refusal;
use jiff::SignedDuration;

/// How long an address opens its file. Whoever hears it can use it until then, so it is short, and a run is small
/// enough to be through by then also on a slow line.
pub(crate) const OPEN: SignedDuration = SignedDuration::from_hours(1);
/// The most files of one run, and the most bytes. A single file may be larger.
const FILES: usize = 64;
const BYTES: u64 = 512 * MIB;
pub(super) const MIB: u64 = 1 << 20;
/// A larger file goes in pieces, so that a line that breaks costs one piece and not all of it.
pub(super) const PIECE: u64 = 64 * MIB;
/// The providers take 10,000 pieces at most, and all of them but the last have to be of the same size.
const PIECES: u64 = 9_000;

/// The files in runs: as many as fit into one.
pub(super) fn runs<T>(all: Vec<T>, bytes: impl Fn(&T) -> u64) -> Vec<Vec<T>> {
    let mut runs: Vec<Vec<T>> = Vec::new();
    let mut sum = 0_u64;
    for one in all {
        let its = bytes(&one);
        let fits = runs
            .last()
            .is_some_and(|run| run.len() < FILES && sum.saturating_add(its) <= BYTES);
        if !fits {
            runs.push(Vec::new());
            sum = 0;
        }
        sum = sum.saturating_add(its);
        if let Some(run) = runs.last_mut() {
            run.push(one);
        }
    }
    runs
}

/// The pieces of a file of this size, each by the MiB it begins at and how many it has.
pub(super) fn pieces(bytes: u64) -> Vec<(u64, u64)> {
    let whole = bytes.div_ceil(MIB);
    let each = (PIECE / MIB).max(whole.div_ceil(PIECES));
    let mut all = Vec::new();
    let mut at = 0;
    while at < whole {
        all.push((at, each.min(whole - at)));
        at += each;
    }
    all
}

/// The hash that this errand gave.
pub(super) fn sum(moved: Option<&Option<Moved>>) -> Result<String, Refusal> {
    match moved {
        Some(Some(Moved::Sum(sum))) => Ok(sum.clone()),
        _ => Err(Refusal::internal("The copy did not say what it read")),
    }
}

/// The provider's mark of a piece.
pub(super) fn mark(moved: Option<Moved>) -> Result<String, Refusal> {
    match moved {
        Some(Moved::Put(mark)) => Ok(mark),
        _ => Err(Refusal::internal("The copy did not say what it sent")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A piece that is missing or counted twice would give a file that looks whole and is not.
    #[test]
    fn the_pieces_of_a_file_are_all_of_it_and_no_more_than_a_provider_takes() {
        for bytes in [1, MIB, PIECE + 1, 5 << 30, 5 << 40] {
            let all = pieces(bytes);
            let mut at = 0;
            for (from, many) in &all {
                assert_eq!(*from, at, "{bytes}");
                at += many;
            }
            assert_eq!(at, bytes.div_ceil(MIB));
            assert!(all.len() as u64 <= PIECES, "{bytes}: {}", all.len());
        }
    }

    #[test]
    fn a_run_holds_no_more_than_it_may() {
        let all = runs(vec![BYTES, 1, BYTES, 1, 1], |bytes| *bytes);
        assert_eq!(all, [vec![BYTES], vec![1], vec![BYTES], vec![1, 1]]);
        assert_eq!(runs(vec![0; FILES + 1], |_| 0).len(), 2);
    }
}
