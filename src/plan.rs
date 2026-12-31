//! The arithmetic of a payout, with no input or output: which intervals this payout address
//! answers for, what each voter is still owed, whether the voters found add up to the indexer's
//! totals, and how the payments are split into transactions.
//!
//! The indexer's measurement (`docs/spec/indexer.md` section 6.5) credits a payment from the
//! payout address `P` to a voter to the intervals with payout address `P` whose receipt window
//! holds the payment, oldest first, each up to the voter's expected share. So the sum of a
//! voter's shortfalls over the intervals that are still settling is exactly what one payment now
//! must carry for every one of those intervals to be paid in full.

use std::collections::BTreeMap;

use crate::{Result, err};

/// Whether an interval's receipt window is still open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// The interval ended and its receipt window is open: payments still count.
    Settling,
    /// The receipt window is over: the figures no longer change.
    Closed,
}

/// One interval of `/validator/sharing`, as the indexer measured it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Interval {
    /// The start, in milliseconds since 1970 (`start_ms`).
    pub start_ms: u64,
    /// The network epoch, in milliseconds since 1970 (`start_ms` less `start_seconds`): the grid
    /// of intervals counts from it.
    pub epoch_ms: u64,
    /// The end (`end_ms`).
    pub end_ms: u64,
    /// Settling or closed.
    pub state: State,
    /// The payout address of the terms in force for the interval.
    pub payout_address: String,
    /// The share, in basis points.
    pub share_basis_points: u32,
    /// The interval's length in days (1 or 7).
    pub interval_days: u32,
    /// What the validator owed its voters (`owed`).
    pub owed: u128,
    /// The sum of the voters' expected shares.
    pub expected: u128,
    /// The sum of the voters' credits.
    pub credited: u128,
}

impl Interval {
    /// What is still owed: `expected − credited`.
    pub fn shortfall(&self) -> u128 {
        self.expected.saturating_sub(self.credited)
    }

    /// The end of the receipt window, in milliseconds: one interval after the interval's end.
    pub fn window_end_ms(&self) -> u64 {
        self.end_ms.saturating_add(self.end_ms.saturating_sub(self.start_ms))
    }
}

/// One voter's line for one interval (`/validator/sharing` with `voter`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VoterLine {
    /// The voter's address.
    pub voter: String,
    /// The interval's start, which names the interval.
    pub start_ms: u64,
    /// The voter's expected share.
    pub expected: u128,
    /// What has been credited to it.
    pub credited: u128,
}

impl VoterLine {
    /// What is still owed to the voter for the interval.
    pub fn shortfall(&self) -> u128 {
        self.expected.saturating_sub(self.credited)
    }
}

/// What a run owes, worked out from the indexer's figures.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Owed {
    /// The settling intervals of this payout address that are not yet paid in full.
    pub intervals: Vec<Interval>,
    /// Settling intervals whose terms name another payout address: not this tool's to pay.
    pub foreign: Vec<Interval>,
    /// The payments, by address (so the order is the same on every run).
    pub payments: Vec<(String, u128)>,
    /// Shortfalls under the minimum payout, left unpaid on purpose.
    pub below_minimum: Vec<(String, u128)>,
    /// A shortfall of the payout address itself, which no payment can settle (an output to the
    /// payout address is not a payment, section 6.5).
    pub unpayable: Vec<(String, u128)>,
    /// For each interval (by its start) in which a voter was not found: what is owed to voters
    /// that are not in `payments`.
    pub missing: Vec<(u64, u128)>,
    /// Shortfalls of voters that hold too many assets for the relay to take any payment to them.
    pub too_heavy: Vec<(String, u128)>,
    /// How many balances each voter of `payments` holds, which bounds the size of a transfer.
    pub rows: BTreeMap<String, usize>,
    /// What the payments carry for each interval (by its start).
    pub paid_by_interval: BTreeMap<u64, u128>,
    /// What is left unpaid for each interval: `below_minimum`, `unpayable` and `too_heavy`.
    pub left_by_interval: BTreeMap<u64, u128>,
}

impl Owed {
    /// The sum of the payments.
    pub fn total(&self) -> u128 {
        self.payments.iter().fold(0u128, |sum, (_, amount)| sum.saturating_add(*amount))
    }

    /// Take `voter` out of the payments, because no transfer to it would be accepted. `lines` are
    /// the voters' lines that this was worked out from.
    pub fn set_aside(&mut self, voter: &str, lines: &[VoterLine]) {
        let Some(at) = self.payments.iter().position(|(address, _)| address == voter) else { return };
        self.too_heavy.push(self.payments.remove(at));
        for line in lines.iter().filter(|l| l.voter == voter && l.shortfall() > 0) {
            if let Some(paid) = self.paid_by_interval.get_mut(&line.start_ms) {
                *paid = paid.saturating_sub(line.shortfall());
                let left = self.left_by_interval.entry(line.start_ms).or_insert(0);
                *left = left.saturating_add(line.shortfall());
            }
        }
    }
}

/// The settling intervals of `intervals` that this payout address answers for and that still show
/// a shortfall, and the settling intervals of other payout addresses.
pub fn open_intervals(our_address: &str, intervals: &[Interval]) -> (Vec<Interval>, Vec<Interval>) {
    let settling = intervals.iter().filter(|i| i.state == State::Settling);
    let (ours, foreign): (Vec<&Interval>, Vec<&Interval>) = settling.partition(|i| i.payout_address == our_address);
    let ours = ours.into_iter().filter(|i| i.shortfall() > 0).cloned().collect();
    (ours, foreign.into_iter().cloned().collect())
}

/// What each voter is owed for `intervals`, from the voters' `lines`.
///
/// The check that makes the payout complete: for every interval, the voters' expected shares
/// must add up to the interval's `expected`, and their credits to its `credited`. When they add up
/// to less, the enumeration missed a voter: the voters found are paid what they are owed (their own
/// lines do not depend on the missing one), and the gap is reported in [`Owed::missing`], so that
/// nobody is left out silently. Anything else is a contradiction in the indexer's answers, and
/// nothing is paid.
pub fn owed(
    our_address: &str,
    intervals: &[Interval],
    foreign: &[Interval],
    lines: &[VoterLine],
    min_payout: u128,
) -> Result<Owed> {
    let mut per_voter: BTreeMap<String, Vec<(u64, u128)>> = BTreeMap::new();
    let mut missing = Vec::new();
    for interval in intervals {
        let of_interval = lines.iter().filter(|line| line.start_ms == interval.start_ms);
        let mut expected: u128 = 0;
        let mut credited: u128 = 0;
        for line in of_interval {
            expected = expected.saturating_add(line.expected);
            credited = credited.saturating_add(line.credited);
            if line.shortfall() > 0 {
                per_voter.entry(line.voter.clone()).or_default().push((interval.start_ms, line.shortfall()));
            }
        }
        if expected == interval.expected && credited == interval.credited {
            continue;
        }
        let gap = (interval.expected.checked_sub(expected), interval.credited.checked_sub(credited));
        match gap {
            (Some(due), Some(paid)) if due > 0 && paid <= due => missing.push((interval.start_ms, due - paid)),
            _ => {
                return err(format!(
                    "the voters' figures contradict the indexer's totals for the interval starting at {} ms: \
                     expected {expected} of {}, credited {credited} of {}. Nothing is paid",
                    interval.start_ms, interval.expected, interval.credited
                ));
            }
        }
    }
    let mut owed = Owed { intervals: intervals.to_vec(), foreign: foreign.to_vec(), missing, ..Owed::default() };
    for (voter, parts) in per_voter {
        let amount = parts.iter().fold(0u128, |sum, (_, part)| sum.saturating_add(*part));
        let paid = voter != our_address && amount >= min_payout.max(1);
        let per_interval = if paid { &mut owed.paid_by_interval } else { &mut owed.left_by_interval };
        for (start, part) in parts {
            let entry = per_interval.entry(start).or_insert(0);
            *entry = entry.saturating_add(part);
        }
        if voter == our_address {
            owed.unpayable.push((voter, amount));
        } else if amount < min_payout.max(1) {
            owed.below_minimum.push((voter, amount));
        } else {
            owed.payments.push((voter, amount));
        }
    }
    Ok(owed)
}

/// The most balance rows of one transfer that a relay's pool takes (`docs/spec/assets.md` section
/// 13): the balances of every recipient, and of the sender for at most half of the limit.
pub const MAX_ROWS: usize = 4_096;
/// The rows of the recipients that one transfer is planned with. It fits whatever the sender holds,
/// and mostly leaves room for assets that the recipients get before the transfer is in a block.
pub const PLANNED_ROWS: usize = MAX_ROWS / 2;

/// Whether the pool takes a transfer to one account of `rows` balances from one of `own` balances.
pub fn can_be_paid(rows: usize, own: usize) -> bool {
    rows.saturating_add(own.min(MAX_ROWS / 2)) <= MAX_ROWS
}

/// The payments in batches of at most `max_outputs` (a `TRANSFER` carries 1 to 256 outputs) and of
/// at most [`PLANNED_ROWS`] balances, in the order given. An account that holds more than that gets
/// a transfer of its own, after all others, so that a refusal of it holds up nobody else's.
pub fn batches(
    payments: &[(String, u128)],
    rows: &BTreeMap<String, usize>,
    max_outputs: usize,
) -> Vec<Vec<(String, u128)>> {
    let size = max_outputs.clamp(1, 256);
    let mut out: Vec<Vec<(String, u128)>> = Vec::new();
    let mut alone = Vec::new();
    let mut used = 0usize;
    for payment in payments {
        let held = rows.get(&payment.0).copied().unwrap_or(1);
        if held > PLANNED_ROWS {
            alone.push(vec![payment.clone()]);
            continue;
        }
        match out.last_mut() {
            Some(batch) if batch.len() < size && used.saturating_add(held) <= PLANNED_ROWS => {
                batch.push(payment.clone());
                used = used.saturating_add(held);
            }
            _ => {
                out.push(vec![payment.clone()]);
                used = held;
            }
        }
    }
    out.append(&mut alone);
    out
}

/// The share of `pool` at `basis_points`, rounded down as the indexer rounds it (section 6.3).
pub fn share_of(pool: u128, basis_points: u32) -> Result<u128> {
    match pool.checked_mul(u128::from(basis_points)) {
        Some(product) => Ok(product / 10_000),
        None => err("the interval's pool is too large"),
    }
}

/// When a declaration of a block at `declared_ms` takes effect (section 6.1): the first interval
/// start of its own grid, counted from the epoch, at least 24 hours after the block.
pub fn effective_from_ms(epoch_ms: u64, declared_ms: u64, interval_days: u32) -> u64 {
    const DAY: u64 = 86_400_000;
    let length = DAY.saturating_mul(u64::from(interval_days.max(1)));
    let earliest = declared_ms.saturating_sub(epoch_ms).saturating_add(DAY);
    epoch_ms.saturating_add(earliest.div_ceil(length).saturating_mul(length))
}

/// One declaration of `/validator/terms`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Terms {
    /// The payout address it names.
    pub payout_address: String,
    /// The share, in basis points.
    pub share_basis_points: u32,
    /// The interval's length in days.
    pub interval_days: u32,
    /// When it takes effect, in milliseconds since 1970.
    pub effective_from_ms: u64,
}

/// The promise in force and the next end of one of its intervals.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NextEnd {
    /// The share, in basis points.
    pub share_basis_points: u32,
    /// The interval's length in days.
    pub interval_days: u32,
    /// When the interval ends, in milliseconds since 1970.
    pub end_ms: u64,
}

/// The first interval of `declarations` (in block order) that ends after `now_ms`: of the terms in
/// force, or of the first that are still to come.
pub fn next_end(declarations: &[Terms], now_ms: u64) -> Option<NextEnd> {
    let in_force = declarations.iter().rev().find(|d| d.effective_from_ms <= now_ms);
    let terms = in_force.or_else(|| declarations.iter().min_by_key(|d| d.effective_from_ms))?;
    let length = 86_400_000 * u64::from(terms.interval_days.max(1));
    let passed = now_ms.saturating_sub(terms.effective_from_ms) / length;
    Some(NextEnd {
        share_basis_points: terms.share_basis_points,
        interval_days: terms.interval_days,
        end_ms: terms.effective_from_ms.saturating_add((passed + 1).saturating_mul(length)),
    })
}

/// A stretch of time in which the declared payout address is not this tool's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WrongAddress {
    /// The address the terms name.
    pub payout_address: String,
    /// When these terms start to apply.
    pub from_ms: u64,
    /// When later terms take over; `None` when nothing takes over.
    pub until_ms: Option<u64>,
}

/// The present and coming stretches in which `declarations` (in block order) name another payout
/// address than `our_address`. The terms in force at a time are those of the latest declaration
/// that has taken effect by then, so a second declaration does not repair the days before it.
pub fn wrong_addresses(our_address: &str, declarations: &[Terms], now_ms: u64) -> Vec<WrongAddress> {
    let mut starts: Vec<u64> = declarations.iter().map(|d| d.effective_from_ms).collect();
    starts.sort_unstable();
    starts.dedup();
    let mut out: Vec<WrongAddress> = Vec::new();
    for (n, from) in starts.iter().enumerate() {
        let until = starts.get(n + 1).copied();
        let Some(terms) = declarations.iter().rev().find(|d| d.effective_from_ms <= *from) else {
            continue;
        };
        if terms.payout_address == our_address || until.is_some_and(|until| until <= now_ms) {
            continue;
        }
        match out.last_mut() {
            Some(last) if last.until_ms == Some(*from) && last.payout_address == terms.payout_address => {
                last.until_ms = until
            }
            _ => {
                out.push(WrongAddress { payout_address: terms.payout_address.clone(), from_ms: *from, until_ms: until })
            }
        }
    }
    out
}

/// The highest share that `declarations` (in block order) promise for any time from `from_ms` up to
/// `to_ms`; 0 when no terms are in force then.
pub fn highest_share(declarations: &[Terms], from_ms: u64, to_ms: u64) -> u32 {
    let in_force =
        |at: u64| declarations.iter().rev().find(|d| d.effective_from_ms <= at).map_or(0, |d| d.share_basis_points);
    let changes = declarations.iter().map(|d| d.effective_from_ms).filter(|at| (from_ms..=to_ms).contains(at));
    changes.chain([from_ms]).map(in_force).max().unwrap_or(0)
}

/// Whether a voter whose most recent vote (at the as-of block) is `latest` can carry weight in an
/// interval that starts at `earliest_start_ms` or later. A vote that names the validator can; a
/// vote that names it no longer can only if it was cast at or after the start (the voter carried
/// weight in the snapshots before it). With no vote at all, it cannot.
pub fn may_carry_weight(latest: Option<(bool, u64)>, earliest_start_ms: u64) -> bool {
    match latest {
        Some((names_validator, cast_ms)) => names_validator || cast_ms >= earliest_start_ms,
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOT: u128 = 1_000_000_000_000_000_000;
    const P: &str = "tice1payout";

    fn interval(start_ms: u64, state: State, payout: &str, expected: u128, credited: u128) -> Interval {
        Interval {
            start_ms,
            epoch_ms: 0,
            end_ms: start_ms + 86_400_000,
            state,
            payout_address: payout.to_owned(),
            share_basis_points: 2000,
            interval_days: 1,
            owed: expected,
            expected,
            credited,
        }
    }

    fn line(voter: &str, start_ms: u64, expected: u128, credited: u128) -> VoterLine {
        VoterLine { voter: voter.to_owned(), start_ms, expected, credited }
    }

    /// The worked example of `docs/spec/indexer.md` section 6.6: interval 20, voters X, Y and Z,
    /// after the payments of the example. What is left is Y's 0.0197 and Z's 0.7049 ROOT.
    #[test]
    fn the_worked_example_pays_the_shortfall_of_each_voter() {
        let milli = ROOT / 10_000; // 0.0001 ROOT
        let k = interval(1_000, State::Settling, P, 10_640 * milli, 3_394 * milli);
        let lines = [
            line("tice1x", 1_000, 2_394 * milli, 2_394 * milli),
            line("tice1y", 1_000, 1_197 * milli, 1_000 * milli),
            line("tice1z", 1_000, 7_049 * milli, 0),
        ];
        let owed = owed(P, &[k], &[], &lines, 0).unwrap();
        assert_eq!(owed.payments, vec![("tice1y".to_owned(), 197 * milli), ("tice1z".to_owned(), 7_049 * milli)]);
        assert_eq!(owed.total(), 7_246 * milli); // the example's shortfall_k
    }

    #[test]
    fn two_settling_intervals_add_up_per_voter() {
        let a = interval(1_000, State::Settling, P, 300, 100);
        let b = interval(2_000, State::Settling, P, 500, 0);
        let lines = [
            line("tice1x", 1_000, 200, 100),
            line("tice1y", 1_000, 100, 0),
            line("tice1x", 2_000, 400, 0),
            line("tice1y", 2_000, 100, 0),
        ];
        let owed = owed(P, &[a, b], &[], &lines, 0).unwrap();
        assert_eq!(owed.payments, vec![("tice1x".to_owned(), 500), ("tice1y".to_owned(), 200)]);
    }

    #[test]
    fn a_missing_voter_is_reported_and_a_contradiction_stops_the_run() {
        let k = interval(1_000, State::Settling, P, 300, 0);
        let found = owed(P, std::slice::from_ref(&k), &[], &[line("tice1x", 1_000, 200, 0)], 0).unwrap();
        assert_eq!(found.payments, vec![("tice1x".to_owned(), 200)]);
        assert_eq!(found.missing, vec![(1_000, 100)]);
        // More than the total, or credits that nobody has, cannot be a missing voter.
        assert!(owed(P, &[k], &[], &[line("tice1x", 1_000, 301, 0)], 0).is_err());
        let credited = interval(1_000, State::Settling, P, 300, 50);
        assert!(owed(P, &[credited], &[], &[line("tice1x", 1_000, 300, 0)], 0).is_err());
    }

    #[test]
    fn dust_and_the_payout_address_are_set_apart() {
        let k = interval(1_000, State::Settling, P, 1_105, 0);
        let lines = [line("tice1x", 1_000, 1_000, 0), line("tice1y", 1_000, 5, 0), line(P, 1_000, 100, 0)];
        let owed = owed(P, &[k], &[], &lines, 10).unwrap();
        assert_eq!(owed.payments, vec![("tice1x".to_owned(), 1_000)]);
        assert_eq!(owed.below_minimum, vec![("tice1y".to_owned(), 5)]);
        assert_eq!(owed.unpayable, vec![(P.to_owned(), 100)]);
        assert_eq!(owed.paid_by_interval[&1_000], 1_000);
        assert_eq!(owed.left_by_interval[&1_000], 105);
    }

    #[test]
    fn only_settling_intervals_of_this_address_with_a_shortfall_are_open() {
        let all = [
            interval(1_000, State::Closed, P, 10, 0),
            interval(2_000, State::Settling, P, 10, 10),
            interval(3_000, State::Settling, P, 10, 4),
            interval(4_000, State::Settling, "tice1other", 10, 0),
        ];
        let (ours, foreign) = open_intervals(P, &all);
        assert_eq!(ours.iter().map(|i| i.start_ms).collect::<Vec<_>>(), vec![3_000]);
        assert_eq!(foreign.iter().map(|i| i.start_ms).collect::<Vec<_>>(), vec![4_000]);
    }

    #[test]
    fn more_than_256_voters_make_several_transfers() {
        let payments: Vec<(String, u128)> = (0..600).map(|n| (format!("tice1v{n:04}"), 1)).collect();
        let split = batches(&payments, &BTreeMap::new(), 256);
        assert_eq!(split.iter().map(Vec::len).collect::<Vec<_>>(), vec![256, 256, 88]);
        assert_eq!(batches(&payments, &BTreeMap::new(), 1_000)[0].len(), 256);
        assert_eq!(split.concat(), payments);
    }

    #[test]
    fn voters_with_many_assets_make_smaller_transfers_and_the_heaviest_come_last() {
        let payments: Vec<(String, u128)> = (0..5).map(|n| (format!("tice1v{n}"), 1)).collect();
        let rows =
            [3_000, 1_000, 1_000, 1_000, 48].iter().enumerate().map(|(n, r)| (format!("tice1v{n}"), *r)).collect();
        let names: Vec<Vec<String>> =
            batches(&payments, &rows, 256).iter().map(|b| b.iter().map(|(v, _)| v[6..].to_owned()).collect()).collect();
        assert_eq!(names, [vec!["1", "2"], vec!["3", "4"], vec!["0"]]);
        assert!(can_be_paid(PLANNED_ROWS, usize::MAX) && can_be_paid(4_095, 1) && !can_be_paid(4_096, 1));
    }

    #[test]
    fn a_wrong_first_declaration_is_seen_until_the_second_takes_over() {
        // The mistake this check exists for: the first declaration named the validator account,
        // the second the payout address, and the day between them was never paid.
        let terms = |address: &str, from: u64| Terms {
            payout_address: address.to_owned(),
            share_basis_points: 5_000,
            interval_days: 1,
            effective_from_ms: from,
        };
        let declared = [terms("tice1validator", 1_000), terms(P, 2_000)];
        let wrong = wrong_addresses(P, &declared, 500);
        assert_eq!(
            wrong,
            vec![WrongAddress { payout_address: "tice1validator".to_owned(), from_ms: 1_000, until_ms: Some(2_000) }]
        );
        assert_eq!(wrong_addresses(P, &declared, 2_000), vec![]);
        // A newest declaration with another address never ends by itself.
        assert_eq!(wrong_addresses(P, &[terms(P, 1_000), terms("tice1x", 2_000)], 9_000)[0].until_ms, None);
        // A later declaration that takes effect first (weekly, then daily) wins from then on.
        assert_eq!(wrong_addresses(P, &[terms("tice1x", 7_000), terms(P, 3_000)], 0), vec![]);
    }

    #[test]
    fn the_highest_share_in_a_stretch_of_time_counts() {
        let terms = |share: u32, from: u64| Terms {
            payout_address: P.to_owned(),
            share_basis_points: share,
            interval_days: 1,
            effective_from_ms: from,
        };
        let declared = [terms(9_000, 1_000), terms(2_000, 5_000)];
        assert_eq!(highest_share(&declared, 0, 500), 0);
        assert_eq!(highest_share(&declared, 0, 1_000), 9_000);
        assert_eq!(highest_share(&declared, 4_000, 6_000), 9_000);
        assert_eq!(highest_share(&declared, 5_000, 6_000), 2_000);
    }

    #[test]
    fn terms_take_effect_as_in_the_specification() {
        // Section 6.6: daily at second 100,000 -> 259,200; weekly at 264,200 -> 604,800.
        assert_eq!(effective_from_ms(0, 100_000_000, 1), 259_200_000);
        assert_eq!(effective_from_ms(0, 264_200_000, 7), 604_800_000);
        assert_eq!(effective_from_ms(5_000, 100_005_000, 1), 259_205_000);
    }

    #[test]
    fn a_voter_that_left_before_the_interval_carries_no_weight() {
        assert!(may_carry_weight(Some((true, 0)), 5_000));
        assert!(may_carry_weight(Some((false, 5_000)), 5_000));
        assert!(!may_carry_weight(Some((false, 4_999)), 5_000));
        assert!(!may_carry_weight(None, 5_000));
    }

    #[test]
    fn the_receipt_window_is_one_interval_after_the_end() {
        let k = interval(86_400_000, State::Settling, P, 1, 0);
        assert_eq!(k.window_end_ms(), 3 * 86_400_000);
    }
}
