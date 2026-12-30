//! The steps of a run.
//!
//! 1. **Health.** The indexer is bound to this chain and following, the relay is synced and of
//!    the same chain, and the indexer is close behind the relay. Otherwise nothing is paid.
//! 2. **The batch in flight.** If `pending.json` holds a batch, it is finished first: its
//!    transactions are looked up, the missing ones are submitted again (the same bytes), and the
//!    batch is closed once every transaction is in a final block. No new batch is planned while
//!    one is in flight, so the figures of the next plan include every payment made.
//! 3. **What is owed**, read at the last final block: the settling intervals of this payout
//!    address that show a shortfall, every voter that can have carried weight in them, and each
//!    voter's own shortfall. The voters must add up to the indexer's totals (section [`plan`]).
//! 4. **Verify.** The indexer's figures are held against the relay's blocks before anything is
//!    signed: what an interval pays, with what earlier batches paid for it, may not be more than
//!    the declared share of what the validator's blocks of that interval paid out.
//! 5. **Pay.** One `TRANSFER` per 256 voters (or `max_outputs`), with successive nonces, priced
//!    at the fee floor; recorded, then submitted, then followed until final.
//!    With a refill key, what the payout account is short comes from the validator account first,
//!    and the voters are paid once that transfer is final.
//! 6. **Check.** The report: closed intervals with a new shortfall, a window about to end, the
//!    balance's runway, terms that name another payout address. The exit code says whether
//!    anything needs the operator.
//!
//! [`plan`]: crate::plan

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use heartwood_primitives::hex;
use serde_json::{Value, json};

use crate::api::{Api, Block};
use crate::chain::{Chain, PayoutKey, Signed, signed_transfer};
use crate::config::Config;
use crate::journal::{Entry, Journal, Pending, accepted_shortfalls};
use crate::plan::{self, Owed, State};
use crate::reading::Reading;
use crate::{Error, Result, err};

/// How many intervals of `/validator/sharing` are read: more than can be settling at once.
const INTERVALS: u64 = 8;
/// How often a run looks at a batch in flight.
const POLL: Duration = Duration::from_secs(10);

/// How serious the outcome of a run is; the exit code is its number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    /// Nothing needs the operator.
    Ok = 0,
    /// Something needs a look soon.
    Warn = 1,
    /// Voters are, or will be, short; or the tool cannot work.
    Critical = 2,
}

/// The outcome of a run.
#[derive(Debug, Default)]
pub struct Report {
    findings: Vec<(Level, String)>,
    facts: serde_json::Map<String, Value>,
}

impl Report {
    /// Add a finding.
    pub fn add(&mut self, level: Level, text: impl Into<String>) {
        self.findings.push((level, text.into()));
    }

    /// Add a finding unless the report already holds it (a run looks at its batch many times).
    pub fn add_once(&mut self, level: Level, text: impl Into<String>) {
        let finding = (level, text.into());
        if !self.findings.contains(&finding) {
            self.findings.push(finding);
        }
    }

    /// The findings so far.
    pub fn findings(&self) -> &[(Level, String)] {
        &self.findings
    }

    /// Record a fact.
    pub fn fact(&mut self, key: &str, value: Value) {
        self.facts.insert(key.to_owned(), value);
    }

    /// The most serious level.
    pub fn level(&self) -> Level {
        self.findings.iter().map(|(l, _)| *l).max().unwrap_or(Level::Ok)
    }

    /// The report for a person at a terminal.
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        for (level, text) in &self.findings {
            let mark = match level {
                Level::Ok => "OK      ",
                Level::Warn => "WARNING ",
                Level::Critical => "ACTION  ",
            };
            out.push_str(&format!("{mark}{text}\n"));
        }
        let amount =
            |key: &str| self.facts.get(key).and_then(Value::as_str).and_then(|v| v.parse::<u128>().ok()).map(root);
        let text = |key: &str| self.facts.get(key).and_then(Value::as_str).map(str::to_owned);
        let lines = [
            ("Wallet address", text("address")),
            ("Payout address", text("payout_address")),
            ("Owed now", text("owed_total")),
            ("Voters to pay", self.facts.get("payments").and_then(Value::as_array).map(|p| p.len().to_string())),
            ("Payout balance", amount("payout_balance")),
            ("Validator wallet", amount("validator_balance")),
            ("Ready for your vault", amount("vault_next")),
        ];
        for (name, value) in lines {
            if let Some(value) = value {
                out.push_str(&format!("{name}: {value}\n"));
            }
        }
        if self.level() == Level::Ok && self.findings.is_empty() {
            out.push_str("Everything is in order.\n");
        }
        out
    }

    /// The report as JSON.
    pub fn to_json(&self) -> Value {
        let level = match self.level() {
            Level::Ok => "ok",
            Level::Warn => "warn",
            Level::Critical => "critical",
        };
        json!({
            "level": level,
            "at_ms": now_ms(),
            "findings": self.findings.iter().map(|(l, t)| json!({ "level": format!("{l:?}").to_lowercase(), "text": t })).collect::<Vec<_>>(),
            "facts": Value::Object(self.facts.clone()),
        })
    }
}

/// Milliseconds since 1970.
pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX)).unwrap_or(0)
}

/// ROOT with 18 decimals, for people.
pub fn root(units: u128) -> String {
    let whole = units / 1_000_000_000_000_000_000;
    let frac = units % 1_000_000_000_000_000_000;
    let frac = format!("{frac:018}");
    let frac = frac.trim_end_matches('0');
    if frac.is_empty() { format!("{whole} ROOT") } else { format!("{whole}.{frac} ROOT") }
}

/// Where a transaction of the batch in flight stands.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Standing {
    /// In a final block.
    Paid,
    /// In a block that is not final yet.
    Included,
    /// Its nonce was used by another transaction in a final block: it can never be included.
    Dead(String),
    /// Its nonce is used, but by which transaction is not certain yet.
    Unclear,
    /// It can still be included.
    Open,
}

/// UTC time for people, from milliseconds since 1970.
pub fn utc(ms: u64) -> String {
    let (days, minutes) = (ms / 86_400_000, ms % 86_400_000 / 60_000);
    // The civil date of a day count (the proleptic Gregorian calendar, eras of 400 years).
    let z = days + 719_468;
    let (era, doe) = (z / 146_097, z % 146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02} {:02}:{:02} UTC", minutes / 60, minutes % 60)
}

/// What a run works with.
pub struct Context<'a> {
    /// The configuration.
    pub config: &'a Config,
    /// The chain.
    pub chain: &'a Chain,
    /// The relay's API.
    pub relay: Api<'a>,
    /// The indexer's API.
    pub indexer: Api<'a>,
    /// The validator account's key, when it refills the payout account.
    pub refill: Option<&'a PayoutKey>,
}

impl Context<'_> {
    /// Step 1: the two nodes are healthy and of this chain. Returns the last final block.
    pub fn health(&self, report: &mut Report) -> Result<Block> {
        let indexer = self.indexer.indexer_status()?;
        if indexer.chain_id != self.chain.chain_id() || indexer.genesis_hash != self.chain.genesis_hash() {
            return err(format!(
                "the indexer is bound to chain {} ({}), the configuration names chain {} ({})",
                indexer.chain_id,
                indexer.genesis_hash,
                self.chain.chain_id(),
                self.chain.genesis_hash()
            ));
        }
        // `catching_up` alternates with `following` on a healthy indexer (the state reads the
        // relay's last ping); what counts is that it is bound to this chain, not halted, and
        // close behind the relay, which the lag below judges against the relay's own tip.
        if indexer.state == "halted" || indexer.state == "chain_mismatch" {
            return err(format!("the indexer is {}", indexer.state));
        }
        let relay = self.relay.status()?;
        if relay.chain_id.is_some_and(|id| id != self.chain.chain_id()) {
            return err("the relay is of another chain");
        }
        if !relay.synced {
            return err("the relay is not synced");
        }
        let lag = relay.tip.index.saturating_sub(indexer.indexed);
        report.fact("relay_tip", json!(relay.tip.index));
        report.fact("indexed_tip", json!(indexer.indexed));
        if lag > self.config.max_indexer_lag_blocks {
            return err(format!("the indexer is {lag} blocks behind the relay"));
        }
        let indexed = self.indexer.status()?;
        let final_height =
            indexed.finalized_height.unwrap_or(indexed.tip.index.saturating_sub(self.config.confirmations));
        if final_height < 1 {
            return err("no block is final yet");
        }
        let block = self.indexer.block(final_height)?;
        report.fact("final_block", json!(block.index));
        Ok(block)
    }

    /// The settling intervals and their figures at `at`, and the payout address of the newest
    /// terms (the address the plan pays from when no key is given).
    fn intervals(&self, at: &Block) -> Result<Vec<plan::Interval>> {
        Ok(self.indexer.sharing(&self.config.validator, None, at, INTERVALS)?.0)
    }

    /// Step 3: what `our_address` owes at `at`. With the `journal` of a run, the figures are kept
    /// while they are read, so that an interrupted run goes on where it was.
    pub fn owed(&self, our_address: &str, at: &Block, journal: Option<&Journal>, report: &mut Report) -> Result<Owed> {
        let all = self.intervals(at)?;
        let (ours, foreign) = plan::open_intervals(our_address, &all);
        if ours.is_empty() {
            return plan::owed(our_address, &[], &foreign, &[], self.config.min_payout);
        }
        let earliest = ours.iter().map(|i| i.start_ms).min().unwrap_or(0);
        let last = ours.iter().map(|i| i.end_ms).max().unwrap_or(0);
        let mut candidates = self.indexer.voters_ever(&self.config.validator, at.index)?;
        report.fact("voters_ever", json!(candidates.len()));
        // Who voted for the first time after the last interval has no weight in any of them.
        candidates.retain(|_, first_ms| *first_ms < last);
        // Saves a question for each of them. A relay that cannot tell costs time, nothing else.
        let now = self.relay.voters_now(&self.config.validator).unwrap_or_default();
        let mut reading = Reading::open(&self.config.state_dir, &self.config.validator, &ours, journal.is_some())?;
        let kept = reading.len();
        let mut lines = Vec::new();
        let mut asked = 0usize;
        for (n, voter) in candidates.keys().enumerate() {
            if n > 0 && n.is_multiple_of(100) {
                eprintln!("Reading what each voter is owed: {n} of {}", candidates.len());
            }
            if let Some(known) = reading.get(voter) {
                lines.extend_from_slice(known);
                continue;
            }
            let mut mine = Vec::new();
            if now.contains(voter)
                || plan::may_carry_weight(self.indexer.latest_vote(voter, &self.config.validator, at.index)?, earliest)
            {
                asked += 1;
                mine = self.indexer.sharing(&self.config.validator, Some(voter), at, INTERVALS)?.1;
                mine.retain(|l| ours.iter().any(|i| i.start_ms == l.start_ms));
            }
            reading.keep(voter, &mine)?;
            lines.append(&mut mine);
        }
        report.fact("voters_read", json!(asked));
        report.fact("voters_kept", json!(kept));
        let owed = plan::owed(our_address, &ours, &foreign, &lines, self.config.min_payout);
        if owed.as_ref().map_or(true, |owed| !owed.missing.is_empty()) {
            reading.forget();
        }
        owed
    }

    /// The checks of the indexer's figures against the relay's blocks, before anything is signed.
    /// `already` is what earlier batches paid for each interval.
    ///
    /// The relay follows consensus, the indexer is a separate program and database: a fault in the
    /// indexer, or a false answer in its name, must not empty the payout account.
    pub fn verify(&self, owed: &Owed, already: &BTreeMap<u64, u128>, report: &mut Report) -> Result<()> {
        if let Some(most) = self.config.max_batch
            && owed.total() > most
        {
            return err(format!(
                "the batch pays {}, above max_batch ({}); nothing is paid",
                root(owed.total()),
                root(most)
            ));
        }
        let Some(me) = self.relay.validators()?.into_iter().find(|v| v.name == self.config.validator) else {
            return err(format!("the relay knows no validator named {}", self.config.validator));
        };
        let current = match &me.terms {
            Some(terms) => Some((terms, self.relay.block(terms.change_height)?.timestamp_ms)),
            None => None,
        };
        let mut pools = serde_json::Map::new();
        for interval in &owed.intervals {
            let when = utc(interval.start_ms);
            // The relay stores the newest terms only, so older intervals cannot be compared.
            if let Some((terms, declared_ms)) = &current
                && plan::effective_from_ms(interval.epoch_ms, *declared_ms, terms.interval_days) <= interval.start_ms
                && (terms.share_basis_points, terms.interval_days, terms.payout_address.as_str())
                    != (interval.share_basis_points, interval.interval_days, interval.payout_address.as_str())
            {
                return err(format!(
                    "the indexer's terms for the interval of {when} are not those of the relay; nothing is paid"
                ));
            }
            let heights: BTreeSet<u64> = self
                .indexer
                .produced(&self.config.validator, interval.start_ms, interval.end_ms)?
                .into_iter()
                .collect();
            let mut pool: u128 = 0;
            for height in &heights {
                let block = self.relay.produced_block(*height)?;
                let inside = (interval.start_ms..interval.end_ms).contains(&block.block.timestamp_ms);
                if block.producer != me.address || block.block.index != *height || !inside {
                    return err(format!(
                        "the relay does not confirm that block {height} is the validator's, in the interval of {when}; nothing is paid"
                    ));
                }
                pool = pool.saturating_add(block.forger_payout);
            }
            let limit = plan::share_of(pool, interval.share_basis_points)?;
            let before = already.get(&interval.start_ms).copied().unwrap_or(0);
            let now = owed.paid_by_interval.get(&interval.start_ms).copied().unwrap_or(0);
            if interval.expected > limit || before.saturating_add(now) > limit {
                return err(format!(
                    "the interval of {when} would cost {} ({} paid before), but the declared share of the {} blocks the relay confirms \
                     is {}; nothing is paid. Check the indexer",
                    root(before.saturating_add(now).max(interval.expected)),
                    root(before),
                    heights.len(),
                    root(limit)
                ));
            }
            pools
                .insert(when, json!({ "blocks": heights.len(), "pool": pool.to_string(), "limit": limit.to_string() }));
        }
        report.fact("verified_intervals", Value::Object(pools));
        Ok(())
    }

    /// Look up every transaction of `pending` and say where it stands; the block heights (and the
    /// id that was included, after a `resign`) are noted in it. Returns the final height too.
    fn standings(&self, pending: &mut Pending, key_address: &str) -> Result<(Vec<Standing>, u64)> {
        // The indexer's tip is read first: a transaction included after this look then makes the
        // relay's tip the higher one, and its nonce is not taken for a foreign one's.
        let indexed = self.indexer.status()?;
        let final_height =
            indexed.finalized_height.unwrap_or_else(|| indexed.tip.index.saturating_sub(self.config.confirmations));
        for entry in &mut pending.entries {
            entry.included_at = self.indexer.find_transaction(&entry.id)?;
            if entry.included_at.is_none() {
                for n in 0..entry.former.len() {
                    if let Some(height) = self.indexer.find_transaction(&entry.former[n])? {
                        std::mem::swap(&mut entry.id, &mut entry.former[n]);
                        entry.included_at = Some(height);
                        break;
                    }
                }
            }
        }
        let account = self.relay.account(key_address)?;
        let level = indexed.tip.index >= self.relay.status()?.tip.index;
        let mut out = Vec::new();
        for entry in &pending.entries {
            out.push(match entry.included_at {
                Some(height) if height <= final_height => Standing::Paid,
                Some(_) => Standing::Included,
                None if account.nonce < entry.nonce => Standing::Open,
                None if !level => Standing::Unclear,
                None => match self.indexer.transaction_with_nonce(key_address, entry.nonce)? {
                    Some((id, height)) if height <= final_height && id != entry.id && !entry.former.contains(&id) => {
                        Standing::Dead(id)
                    }
                    _ => Standing::Unclear,
                },
            });
        }
        Ok((out, final_height))
    }

    /// Step 2: bring the batch in flight forward. Returns `true` when no batch is in flight any
    /// more (there was none, or it is final now).
    pub fn settle_pending(&self, journal: &Journal, key_address: &str, report: &mut Report) -> Result<bool> {
        let Some(mut pending) = journal.pending()? else {
            return Ok(true);
        };
        let (standings, final_height) = self.standings(&mut pending, key_address)?;
        if standings.iter().all(|s| *s == Standing::Paid) {
            journal.finish(&pending, final_height)?;
            report.add(
                Level::Ok,
                format!(
                    "batch of {} paid and final: {} to {} voters",
                    pending.entries.len(),
                    root(pending.total()),
                    pending.entries.iter().map(|e| e.outputs.len()).sum::<usize>()
                ),
            );
            return Ok(true);
        }
        journal.save_pending(&pending)?;
        // Every part is settled for good, one way or the other: what the owner's own transaction
        // displaced is still owed, and is planned anew from the indexer's figures.
        if self.config.shared_wallet && standings.iter().all(|s| matches!(s, Standing::Paid | Standing::Dead(_))) {
            journal.abandon(final_height)?;
            report.add(Level::Ok, "a transaction of your own took the place of a transfer; that part is paid again");
            return Ok(true);
        }
        for (entry, standing) in pending.entries.iter().zip(&standings) {
            if let Standing::Dead(id) = standing
                && !self.config.shared_wallet
            {
                report.add_once(
                    Level::Critical,
                    format!(
                        "nonce {} of the batch in flight was used by transaction {id}, which this tool did not make: that part of the \
                         batch can never be paid. Check who else uses the payout key, then run `abandon`; the next run pays what is \
                         still owed",
                        entry.nonce
                    ),
                );
            }
        }
        let open: Vec<&Entry> =
            pending.entries.iter().zip(&standings).filter(|(_, s)| **s == Standing::Open).map(|(e, _)| e).collect();
        self.submit_batch(&open, report)?;
        let waiting = standings.iter().filter(|s| **s != Standing::Paid).count();
        report.add_once(
            Level::Ok,
            format!("batch in flight: {waiting} of {} transactions not yet in a final block", pending.entries.len()),
        );
        Ok(false)
    }

    /// Submit transactions of the batch in flight and report what the relay refuses. The batch
    /// stays recorded, so nothing is lost and the next run tries again.
    fn submit_batch(&self, entries: &[&Entry], report: &mut Report) -> Result<()> {
        for (nonce, code) in self.submit(entries)? {
            let advice = if code == "fee_too_low" {
                "the next run signs it again at the present fee. If the refusal stays, update Voterpay"
            } else {
                "the next run submits it again; if the refusal stays, run `resign`"
            };
            report.add_once(
                Level::Critical,
                format!("the relay refused the transfer with nonce {nonce}: {code}. The batch is kept: {advice}"),
            );
        }
        Ok(())
    }

    /// Submit `entries` (in nonce order, at most 40 at a time) and return the refusals, by nonce.
    /// A transaction already in the pool or the chain is fine; one the pool has no room for is
    /// submitted again on the next look.
    fn submit(&self, entries: &[&Entry]) -> Result<Vec<(u64, String)>> {
        let mut sorted: Vec<&&Entry> = entries.iter().collect();
        sorted.sort_by_key(|e| e.nonce);
        let mut refused = Vec::new();
        for group in sorted.chunks(crate::api::SUBMIT_LIMIT) {
            let bytes: Vec<Vec<u8>> = group
                .iter()
                .map(|e| hex::decode(&e.hex).map_err(|_| Error("pending.json holds bytes that are not hex".to_owned())))
                .collect::<Result<_>>()?;
            let answer = self.relay.submit(&bytes)?;
            for (index, code) in answer.invalid {
                if code != "already_in_pool" && code != "already_confirmed" {
                    refused.push((group.get(index).map_or(0, |e| e.nonce), code));
                }
            }
            if !answer.excess.is_empty() || !refused.is_empty() {
                // The pool's share for this sender is full, or a nonce is missing: the rest waits
                // for the next look.
                break;
            }
        }
        Ok(refused)
    }

    /// Sign the open transactions of the batch in flight again, with the same nonces and the same
    /// outputs, at the present rules and fee: for a batch the relay refuses for good, such as
    /// after a rise of the fee floor. Of all signings of one payment at most one can be included,
    /// because they share the nonce, and the run looks for each of them.
    /// Returns whether anything was signed again.
    pub fn resign(&self, journal: &Journal, key: &PayoutKey, report: &mut Report) -> Result<bool> {
        let our = key.address.to_text(self.chain.hrp());
        let Some(mut pending) = journal.pending()? else {
            report.add(Level::Ok, "no batch is in flight");
            return Ok(false);
        };
        let (standings, _) = self.standings(&mut pending, &our)?;
        let height = self.next_height()?;
        let mut changed = Vec::new();
        for (entry, standing) in pending.entries.iter_mut().zip(&standings) {
            if *standing != Standing::Open || self.relay.in_pool(&entry.id)? {
                continue;
            }
            let signed = self.sign(key, height, entry.nonce, &entry.outputs)?;
            if signed.id == entry.id {
                continue;
            }
            if let Some(n) = entry.former.iter().position(|id| *id == signed.id) {
                entry.former.remove(n);
            }
            entry.former.push(std::mem::replace(&mut entry.id, signed.id));
            entry.fee = signed.fee;
            entry.hex = hex::encode(&signed.bytes);
            changed.push(entry.nonce);
        }
        journal.save_pending(&pending)?;
        if changed.is_empty() {
            report
                .add(Level::Ok, "no transaction of the batch needs a new signature: each is in the pool or a block, or would be the same");
            return Ok(false);
        }
        report.add(Level::Ok, format!("signed again with nonce(s) {changed:?}; the next run follows the batch"));
        let open: Vec<&Entry> =
            pending.entries.iter().zip(&standings).filter(|(_, s)| **s == Standing::Open).map(|(e, _)| e).collect();
        self.submit_batch(&open, report)?;
        Ok(true)
    }

    /// Close a batch of which a part can never be included. Refused while any transaction of it
    /// can still be included, because the next run would then pay the same voters again.
    pub fn abandon(&self, journal: &Journal, our_address: &str, report: &mut Report) -> Result<()> {
        let Some(mut pending) = journal.pending()? else {
            report.add(Level::Ok, "no batch is in flight");
            return Ok(());
        };
        let (standings, final_height) = self.standings(&mut pending, our_address)?;
        for (entry, standing) in pending.entries.iter().zip(&standings) {
            match standing {
                Standing::Paid | Standing::Dead(_) => {}
                Standing::Included | Standing::Unclear => {
                    return err(format!(
                        "the transfer with nonce {} is not in a final block yet; try again later. Nothing is abandoned",
                        entry.nonce
                    ));
                }
                Standing::Open => {
                    return err(format!(
                        "the transfer with nonce {} can still be included, and the voters would then be paid twice; nothing is abandoned. \
                         Run `run` to submit it again, or `resign` to sign it again at the present fee",
                        entry.nonce
                    ));
                }
            }
        }
        journal.save_pending(&pending)?;
        journal.abandon(final_height)?;
        report.add(Level::Warn, "the batch in flight was closed; the next run plans anew from the indexer's figures");
        Ok(())
    }

    /// Accept the final shortfalls of the last 30 days, so that they no longer raise the alarm.
    /// It pays nothing: a closed interval cannot be repaired.
    pub fn acknowledge(&self, journal: &Journal, at: &Block, report: &mut Report) -> Result<()> {
        let short: BTreeMap<u64, u128> = self.indexer.closed_short(&self.config.validator, at)?.into_iter().collect();
        journal.accept_shortfalls(&short)?;
        for (start, amount) in &short {
            report.add(
                Level::Ok,
                format!(
                    "the shortfall of {} for the interval of {} is acknowledged; it stays visible to voters",
                    root(*amount),
                    utc(*start)
                ),
            );
        }
        if short.is_empty() {
            report.add(Level::Ok, "no closed interval of the last 30 days shows a shortfall");
        }
        Ok(())
    }

    /// Everything the hourly run does, in order: health, the batch in flight, the plan, the
    /// verification, the payment and the check.
    pub fn run(&self, journal: &Journal, key: &PayoutKey, report: &mut Report) -> Result<()> {
        let our = key.address.to_text(self.chain.hrp());
        report.fact("payout_address", json!(our));
        let at = self.health(report)?;
        if !self.settle_pending(journal, &our, report)? {
            self.resign_if_too_cheap(journal, key, report)?;
            return self.check(&our, &at, None, report);
        }
        // The batch just finished may be in blocks above `at`: read again.
        let at = self.health(report)?;
        let owed = self.owed(&our, &at, Some(journal), report)?;
        // Reading thousands of voters takes a while: whoever was paid in the meantime, for example
        // by hand from the same wallet, must not be paid again.
        let at = self.health(report)?;
        if plan::open_intervals(&our, &self.intervals(&at)?).0 != owed.intervals {
            report.add(
                Level::Warn,
                "the figures changed while they were read; nothing is paid now, the next run reads them again",
            );
            return self.check(&our, &at, None, report);
        }
        journal.accept_shortfalls(&owed.left_by_interval)?;
        if owed.payments.is_empty() {
            report.add(Level::Ok, "nothing is owed");
        } else {
            // A refusal to pay does not keep the check from running: its findings say how long
            // there is to repair it.
            let paid = self
                .verify(&owed, &journal.paid_by_interval()?, report)
                .and_then(|()| self.pay(journal, key, &owed, &at, report));
            if let Err(error) = paid {
                report.add(Level::Critical, error.0);
            }
        }
        self.check(&our, &at, Some(&owed), report)?;
        if self.config.vault_address.is_some() && owed.payments.is_empty() {
            self.to_vault(Some(journal), key, &our, &at, &owed, report)?;
        }
        Ok(())
    }

    /// Once a day, when the voters are paid: send what is left in the validator account to the
    /// vault. The voters' part of the running interval stays, because the next payout needs it.
    /// Without a `journal` it only reports what it would send now.
    pub fn to_vault(
        &self,
        journal: Option<&Journal>,
        key: &PayoutKey,
        our: &str,
        at: &Block,
        owed: &Owed,
        report: &mut Report,
    ) -> Result<()> {
        const DAY: u64 = 86_400_000;
        const LEAST: u128 = 1_000_000_000_000_000_000;
        let Some(vault) = &self.config.vault_address else { return Ok(()) };
        let to = self.chain.address(vault).map_err(|e| Error(format!("vault_address: {}", e.0)))?;
        // The vault gets what is left in the validator account, whichever account pays the voters.
        let key = self.refill.unwrap_or(key);
        let from = key.address.to_text(self.chain.hrp());
        if *vault == from || vault == our {
            return err("vault_address must be another wallet than the one that Voterpay pays from");
        }
        let declared = self.indexer.terms(&self.config.validator)?;
        let intervals = self.intervals(at)?;
        // The running interval starts where the last one ended, or where the first terms begin.
        let start = intervals
            .iter()
            .map(|i| i.end_ms)
            .max()
            .or_else(|| declared.iter().map(|d| d.effective_from_ms).min())
            .unwrap_or(0);
        let day = at.timestamp_ms.saturating_sub(start % DAY) / DAY;
        if journal.and_then(Journal::vault_day).is_some_and(|last| last >= day) {
            return Ok(());
        }
        // Money that voters still wait for, from whatever address, is not left over.
        let waiting = !owed.missing.is_empty()
            || owed.foreign.iter().any(|i| i.shortfall() > 0)
            || plan::wrong_addresses(our, &declared, now_ms())
                .iter()
                .any(|w| !self.config.other_payout_addresses.contains(&w.payout_address));
        if waiting {
            report.add(Level::Ok, "nothing goes to the vault while voters are not paid in full");
            return Ok(());
        }
        // The balance is read before the blocks, so that no reward in it is missed below.
        let tip = self.relay.status()?.tip;
        let account = self.relay.account(&from)?;
        if account.mempool_nonce != account.nonce {
            return Ok(());
        }
        let level = self.relay.status()?.tip.index;
        if self.indexer.status()?.tip.index < level {
            report.add(Level::Ok, "the vault gets its part in the next run, when the indexer is up to date");
            return Ok(());
        }
        let share = plan::highest_share(&declared, start, tip.timestamp_ms.max(start));
        let mut pool: u128 = 0;
        if share > 0 {
            for height in self.indexer.produced(&self.config.validator, start, tip.timestamp_ms.saturating_add(DAY))? {
                pool = pool.saturating_add(self.relay.produced_block(height)?.forger_payout);
            }
        }
        let keep = plan::share_of(pool, share)?.saturating_add(self.config.vault_keep.max(self.config.reserve));
        let height = self.next_height()?;
        let sign = |amount: u128| {
            signed_transfer(
                self.chain,
                height,
                key,
                account.nonce + 1,
                &[(to, amount)],
                "to the vault",
                self.config.fee_percent,
            )
        };
        let left = account.balance.saturating_sub(keep);
        if left < LEAST {
            return Ok(());
        }
        // The fee does not depend on the amount, which has a fixed width.
        let amount = left.saturating_sub(sign(left)?.fee);
        let signed = sign(amount)?;
        if amount == 0 || amount.saturating_add(signed.fee) > left {
            return Ok(());
        }
        let Some(journal) = journal else {
            report.fact("vault_next", json!(amount.to_string()));
            return Ok(());
        };
        let entry = Entry {
            id: signed.id.clone(),
            nonce: signed.nonce,
            fee: signed.fee,
            hex: hex::encode(&signed.bytes),
            outputs: Vec::new(),
            included_at: None,
            former: Vec::new(),
        };
        if let Some((_, code)) = self.submit(&[&entry])?.first() {
            report.add(
                Level::Warn,
                format!("the relay refused the transfer to the vault: {code}. The next run tries again"),
            );
            return Ok(());
        }
        journal.save_vault(day, amount, &signed.id)?;
        report.fact(
            "vault",
            json!({ "to": vault, "amount": amount.to_string(), "kept": keep.to_string(), "id": signed.id }),
        );
        report.add(
            Level::Ok,
            format!("sent {} to your vault; {} stays for the next payout", root(amount), root(account.balance - left)),
        );
        Ok(())
    }

    /// After a rise of the fee floor the relay refuses the batch for good, and nothing but a new
    /// signature helps: do that at once.
    fn resign_if_too_cheap(&self, journal: &Journal, key: &PayoutKey, report: &mut Report) -> Result<()> {
        let (refused, other): (Vec<_>, Vec<_>) = std::mem::take(&mut report.findings)
            .into_iter()
            .partition(|(level, text)| *level == Level::Critical && text.contains(": fee_too_low."));
        report.findings = other;
        if !refused.is_empty() && !self.resign(journal, key, report)? {
            report.findings.extend(refused);
        }
        Ok(())
    }

    fn next_height(&self) -> Result<u32> {
        u32::try_from(self.relay.status()?.tip.index.saturating_add(1))
            .map_err(|_| Error("the height is too large".to_owned()))
    }

    fn sign(&self, key: &PayoutKey, height: u32, nonce: u64, outputs: &[(String, u128)]) -> Result<Signed> {
        let outputs = outputs
            .iter()
            .map(|(address, amount)| Ok((self.chain.address(address)?, *amount)))
            .collect::<Result<Vec<_>>>()?;
        signed_transfer(self.chain, height, key, nonce, &outputs, &self.config.memo, self.config.fee_percent)
    }

    /// Step 5: sign `owed` as a batch, record it, submit it and follow it until final or until
    /// the configured wait is over (the next run then finishes it).
    pub fn pay(&self, journal: &Journal, key: &PayoutKey, owed: &Owed, at: &Block, report: &mut Report) -> Result<()> {
        let our = key.address.to_text(self.chain.hrp());
        let account = self.relay.account(&our)?;
        if account.mempool_nonce != account.nonce && self.config.shared_wallet {
            report.add(
                Level::Ok,
                "a transaction of your own is on its way; the voters are paid after it, in the next run",
            );
            return Ok(());
        }
        if account.mempool_nonce != account.nonce {
            return err(format!(
                "the relay's pool holds transactions of the payout account up to nonce {} that this tool did not record; \
                 nothing is paid until they are gone",
                account.mempool_nonce
            ));
        }
        let height = self.next_height()?;
        let mut entries = Vec::new();
        let mut fees: u128 = 0;
        for (n, batch) in plan::batches(&owed.payments, self.config.max_outputs).iter().enumerate() {
            let nonce = account.nonce + 1 + n as u64;
            let signed = self.sign(key, height, nonce, batch)?;
            fees = fees.saturating_add(signed.fee);
            entries.push(Entry {
                id: signed.id,
                nonce,
                fee: signed.fee,
                hex: hex::encode(&signed.bytes),
                outputs: batch.clone(),
                included_at: None,
                former: Vec::new(),
            });
        }
        let needed = owed.total().saturating_add(fees).saturating_add(self.config.reserve);
        report.fact("balance", json!(account.balance.to_string()));
        report.fact("fees", json!(fees.to_string()));
        if account.balance < needed
            && let Some(source) = self.refill
        {
            if self.refill_payout_account(source, key, needed, report)? {
                return self.pay(journal, key, owed, at, report);
            }
            return Ok(());
        }
        if account.balance < needed {
            return err(format!(
                "the payout account holds {}, the batch needs {} ({} to voters, {} in fees, {} reserve). Top it up; \
                 the next run pays",
                root(account.balance),
                root(needed),
                root(owed.total()),
                root(fees),
                root(self.config.reserve)
            ));
        }
        let pending = Pending {
            created_ms: now_ms(),
            as_of: at.index,
            intervals: owed.intervals.iter().map(|i| i.start_ms).collect(),
            paid_by_interval: owed.paid_by_interval.clone(),
            entries,
        };
        journal.save_pending(&pending)?;
        let refs: Vec<&Entry> = pending.entries.iter().collect();
        self.submit_batch(&refs, report)?;
        report.add(
            Level::Ok,
            format!(
                "signed {} transfer(s): {} to {} voters, {} in fees",
                pending.entries.len(),
                root(owed.total()),
                owed.payments.len(),
                root(fees)
            ),
        );
        let deadline = Instant::now() + Duration::from_secs(self.config.confirm_timeout_seconds);
        while Instant::now() < deadline {
            std::thread::sleep(POLL);
            if self.settle_pending(journal, &our, report)? {
                return Ok(());
            }
        }
        report.add(Level::Ok, "the batch is not final yet; the next run follows it");
        Ok(())
    }

    /// Send what the payout account is short of `needed` from the validator account, and wait
    /// until it is there for good. Returns whether the voters can be paid now; if not, the next
    /// run goes on.
    ///
    /// It is never sent twice for one payout: a transfer in the pool is waited for, and one that
    /// was dropped is replaced by one with the same nonce, so at most one of them is included.
    fn refill_payout_account(
        &self,
        source: &PayoutKey,
        payout: &PayoutKey,
        needed: u128,
        report: &mut Report,
    ) -> Result<bool> {
        let (from, our) = (source.address.to_text(self.chain.hrp()), payout.address.to_text(self.chain.hrp()));
        if from == our {
            return err("refill_key_file holds the key of the payout account itself; it must be your validator wallet");
        }
        let account = self.relay.account(&from)?;
        if account.mempool_nonce != account.nonce {
            report.add(
                Level::Ok,
                "a transaction of your validator wallet is on its way; the voters are paid after it, in the next run",
            );
            return Ok(false);
        }
        // Read after the pool: a refill that was included a moment ago counts.
        let amount = needed.saturating_sub(self.relay.account(&our)?.balance);
        if amount > 0 {
            let signed = signed_transfer(
                self.chain,
                self.next_height()?,
                source,
                account.nonce + 1,
                &[(payout.address, amount)],
                "payout wallet refill",
                self.config.fee_percent,
            )?;
            if account.balance < amount.saturating_add(signed.fee) {
                return err(format!(
                    "your validator wallet holds {}, but this payout needs {} from it and {} in fees. Nobody is paid yet; the \
                     next run tries again, for example when new rewards came in",
                    root(account.balance),
                    root(amount),
                    root(signed.fee)
                ));
            }
            let entry = Entry {
                id: signed.id.clone(),
                nonce: signed.nonce,
                fee: signed.fee,
                hex: hex::encode(&signed.bytes),
                outputs: Vec::new(),
                included_at: None,
                former: Vec::new(),
            };
            if let Some((_, code)) = self.submit(&[&entry])?.first() {
                return err(format!(
                    "the relay refused the refill of the payout wallet: {code}. The next run tries again"
                ));
            }
            report.fact(
                "refill",
                json!({ "from": from, "amount": amount.to_string(), "fee": signed.fee.to_string(), "id": signed.id }),
            );
            report
                .add(Level::Ok, format!("refilled the payout wallet with {} from your validator wallet", root(amount)));
        }
        // Paid from a refill that a reorganisation takes back, the batch could get stuck: wait
        // until the money is there in a final block.
        let deadline = Instant::now() + Duration::from_secs(self.config.confirm_timeout_seconds);
        let mut seen: Option<u64> = None;
        loop {
            let tip = self.relay.status()?.tip.index;
            if self.relay.account(&our)?.balance < needed {
                seen = None;
            } else if self.final_height()? >= *seen.get_or_insert(tip) {
                return Ok(true);
            }
            if Instant::now() >= deadline {
                report.add(Level::Ok, "the refill is not final yet; the next run pays the voters");
                return Ok(false);
            }
            std::thread::sleep(POLL);
        }
    }

    /// The last final block of the relay.
    fn final_height(&self) -> Result<u64> {
        let status = self.relay.status()?;
        Ok(status.finalized_height.unwrap_or(status.tip.index.saturating_sub(self.config.confirmations)))
    }

    /// Step 6: the findings an operator must know, as of `at`.
    pub fn check(&self, our: &str, at: &Block, owed: Option<&Owed>, report: &mut Report) -> Result<()> {
        let accepted = accepted_shortfalls(&self.config.state_dir)?;
        let (known, new): (Vec<_>, Vec<_>) = self
            .indexer
            .closed_short(&self.config.validator, at)?
            .into_iter()
            .partition(|(start, amount)| accepted.get(start).is_some_and(|a| amount <= a));
        report.fact(
            "acknowledged_shortfalls_30d",
            json!(known.iter().map(|(s, v)| json!([utc(*s), v.to_string()])).collect::<Vec<_>>()),
        );
        for (start, amount) in new {
            report.add(
                Level::Critical,
                format!(
                    "the closed interval of {} was not paid in full: {} is missing, and that is final. `acknowledge` silences this",
                    utc(start),
                    root(amount)
                ),
            );
        }
        self.check_terms(our, report)?;
        let intervals = self.intervals(at)?;
        for interval in intervals.iter().filter(|i| i.state == State::Settling) {
            if interval.payout_address != our && self.config.other_payout_addresses.contains(&interval.payout_address) {
                continue;
            }
            let left_ms = interval.window_end_ms().saturating_sub(now_ms());
            let short_of_time = left_ms < self.config.deadline_warning_hours * 3_600_000;
            // What no payment settles, or what the operator leaves out, has a message of its own.
            if accepted.get(&interval.start_ms).is_some_and(|left| interval.shortfall() <= *left) {
                continue;
            }
            if interval.shortfall() > 0 && interval.payout_address != our {
                report.add(
                    if short_of_time { Level::Critical } else { Level::Warn },
                    format!(
                        "{} is owed for the interval of {} and only a payment from {} counts for it: this tool does not pay it. Its \
                         window ends at {}",
                        root(interval.shortfall()),
                        utc(interval.start_ms),
                        interval.payout_address,
                        utc(interval.window_end_ms())
                    ),
                );
            } else if interval.shortfall() > 0 && short_of_time {
                report.add(
                    Level::Critical,
                    format!(
                        "{} is still owed for the interval of {} and its window ends in {} min",
                        root(interval.shortfall()),
                        utc(interval.start_ms),
                        left_ms / 60_000
                    ),
                );
            }
        }
        if let Some(owed) = owed {
            for (start, amount) in &owed.missing {
                report.add(
                    Level::Critical,
                    format!(
                        "the interval of {} owes {} to voters that the indexer's list of votes does not show. All other voters are paid. \
                         Check the indexer: the missing voters are paid as soon as it shows them",
                        utc(*start),
                        root(*amount)
                    ),
                );
            }
            for (voter, amount) in &owed.unpayable {
                report.add(
                    Level::Warn,
                    format!(
                        "the payout address {voter} votes for its own validator. A payment to itself does not count, so everyone \
                         sees a shortfall of {}. Vote from another wallet to end this",
                        root(*amount)
                    ),
                );
            }
            if !owed.below_minimum.is_empty() {
                let sum: u128 = owed.below_minimum.iter().map(|(_, v)| *v).sum();
                report.add(
                    Level::Ok,
                    format!(
                        "{} voters owed {} in total are under min_payout and are not paid now",
                        owed.below_minimum.len(),
                        root(sum)
                    ),
                );
            }
        }
        // The runway: the balance against the largest recent interval of these terms.
        let largest = intervals.iter().filter(|i| i.payout_address == our).map(|i| i.owed).max().unwrap_or(0);
        let mut balance = self.relay.account(our)?.balance;
        report.fact("payout_balance", json!(balance.to_string()));
        if let Some(source) = self.refill {
            let left = self.relay.account(&source.address.to_text(self.chain.hrp()))?.balance;
            report.fact("validator_balance", json!(left.to_string()));
            balance = balance.saturating_add(left);
        }
        // With a vault the wallet is emptied every day on purpose, and the rewards fill it again.
        if self.config.vault_address.is_none()
            && largest > 0
            && balance < largest.saturating_mul(u128::from(self.config.runway_intervals))
        {
            report.add(
                Level::Warn,
                format!(
                    "the {} {}, less than {} intervals of up to {}; top it up",
                    if self.refill.is_some() {
                        "payout wallet and your validator wallet hold"
                    } else {
                        "payout account holds"
                    },
                    root(balance),
                    self.config.runway_intervals,
                    root(largest)
                ),
            );
        }
        Ok(())
    }

    /// Whether the declared terms name `our`, now and in every period that is still to come.
    fn check_terms(&self, our: &str, report: &mut Report) -> Result<()> {
        let declared = self.indexer.terms(&self.config.validator)?;
        if declared.is_empty() {
            report.add(
                Level::Warn,
                format!(
                    "the validator has not declared a reward share yet: send SHARE_DECLARE with payout address {our}"
                ),
            );
            return Ok(());
        }
        for wrong in plan::wrong_addresses(our, &declared, now_ms()) {
            if self.config.other_payout_addresses.contains(&wrong.payout_address) {
                continue;
            }
            let address = &wrong.payout_address;
            let from = utc(wrong.from_ms);
            report.add(
                Level::Critical,
                match wrong.until_ms {
                    None => format!(
                        "from {from} the declared terms name payout address {address}, not {our}: this tool cannot pay for it. Send a new \
                         SHARE_DECLARE with payout address {our}, at least 24 hours before that time if it is still to come"
                    ),
                    Some(until) => format!(
                        "from {from} until {} the declared terms name payout address {address}, not {our}. A later declaration does not \
                         change that period: the voters are only paid for it by transfers from {address}, after each interval ends",
                        utc(until)
                    ),
                },
            );
        }
        Ok(())
    }
}
