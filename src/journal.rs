//! The tool's state on disk, in its state directory:
//!
//! - `lock`: held for the length of a run, so two runs never sign with the same nonces;
//! - `pending.json`: the signed transactions of the batch in flight. It is written (to a
//!   temporary file, synced, then renamed) **before** anything is submitted, and removed only once
//!   every transaction of it is final on the chain. A run that finds it submits the very same
//!   bytes again instead of planning anew, so a crash at any point can neither lose a payment nor
//!   pay twice: the same nonce and the same id can be included once only;
//! - `reading.jsonl`: what each voter is owed, while a run reads it (`reading.rs`);
//! - `payouts.jsonl`: one line per finished batch, for the record;
//! - `accepted-shortfalls.json`: final shortfalls the operator knows of, which raise no alarm;
//! - `last-run.json`: the outcome of the last run, which the check reads.

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::{Error, Result, fail};

/// One transaction of a pending batch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// The id (hex).
    pub id: String,
    /// The nonce.
    pub nonce: u64,
    /// The fee.
    pub fee: u128,
    /// The signed bytes (hex).
    pub hex: String,
    /// The outputs: address and amount.
    pub outputs: Vec<(String, u128)>,
    /// The height of the block that holds it, once seen.
    pub included_at: Option<u64>,
    /// The ids of earlier signings of the same payment (`resign`): the same nonce and the same
    /// outputs under another fee, so at most one of them can ever be in the chain.
    pub former: Vec<String>,
}

/// The batch in flight.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pending {
    /// When it was signed (ms since 1970).
    pub created_ms: u64,
    /// The as-of block the amounts were read at.
    pub as_of: u64,
    /// The starts of the intervals it pays.
    pub intervals: Vec<u64>,
    /// What it pays for each of them.
    pub paid_by_interval: BTreeMap<u64, u128>,
    /// The transactions, by nonce.
    pub entries: Vec<Entry>,
}

impl Pending {
    fn to_json(&self) -> Value {
        json!({
            "created_ms": self.created_ms,
            "as_of": self.as_of,
            "intervals": self.intervals,
            "paid_by_interval": self.paid_by_interval.iter().map(|(s, v)| json!([s, v.to_string()])).collect::<Vec<_>>(),
            "entries": self.entries.iter().map(|e| json!({
                "id": e.id, "nonce": e.nonce, "fee": e.fee.to_string(), "hex": e.hex,
                "outputs": e.outputs.iter().map(|(a, v)| json!([a, v.to_string()])).collect::<Vec<_>>(),
                "included_at": e.included_at, "former": e.former,
            })).collect::<Vec<_>>(),
        })
    }

    fn from_json(value: &Value) -> Result<Pending> {
        let bad = || Error("pending.json is not a batch this tool wrote".to_owned());
        let u = |v: Option<&Value>| v.and_then(Value::as_u64).ok_or_else(bad);
        let big = |v: Option<&Value>| -> Result<u128> {
            v.and_then(Value::as_str).ok_or_else(bad)?.parse().map_err(|_| bad())
        };
        let mut entries = Vec::new();
        for e in value.get("entries").and_then(Value::as_array).ok_or_else(bad)? {
            let mut outputs = Vec::new();
            for o in e.get("outputs").and_then(Value::as_array).ok_or_else(bad)? {
                let address = o.get(0).and_then(Value::as_str).ok_or_else(bad)?.to_owned();
                outputs.push((address, big(o.get(1))?));
            }
            entries.push(Entry {
                id: e.get("id").and_then(Value::as_str).ok_or_else(bad)?.to_owned(),
                nonce: u(e.get("nonce"))?,
                fee: big(e.get("fee"))?,
                hex: e.get("hex").and_then(Value::as_str).ok_or_else(bad)?.to_owned(),
                outputs,
                included_at: e.get("included_at").and_then(Value::as_u64),
                former: e
                    .get("former")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|f| f.as_str().map(str::to_owned))
                    .collect(),
            });
        }
        let intervals = value.get("intervals").and_then(Value::as_array).ok_or_else(bad)?;
        Ok(Pending {
            created_ms: u(value.get("created_ms"))?,
            as_of: u(value.get("as_of"))?,
            intervals: intervals.iter().map(|i| u(Some(i))).collect::<Result<_>>()?,
            paid_by_interval: amounts(value.get("paid_by_interval"))?,
            entries,
        })
    }

    /// Note that `amount` of the batch is not paid by it after all. Which intervals it was for is not
    /// kept, so it comes off each of them: the record may say too little was paid, never too much,
    /// and what is still owed can be paid later.
    pub fn leave_out(&mut self, amount: u128) {
        for paid in self.paid_by_interval.values_mut() {
            *paid = paid.saturating_sub(amount);
        }
    }

    /// The sum of the outputs.
    pub fn total(&self) -> u128 {
        self.entries.iter().flat_map(|e| e.outputs.iter()).fold(0u128, |sum, (_, v)| sum.saturating_add(*v))
    }
}

/// Pairs of an interval's start and an amount; absent in the files of earlier versions.
fn amounts(value: Option<&Value>) -> Result<BTreeMap<u64, u128>> {
    let bad = || Error("the state directory holds amounts this tool did not write".to_owned());
    let mut out = BTreeMap::new();
    for pair in value.and_then(Value::as_array).into_iter().flatten() {
        let start = pair.get(0).and_then(Value::as_u64).ok_or_else(bad)?;
        let amount = pair.get(1).and_then(Value::as_str).and_then(|v| v.parse().ok()).ok_or_else(bad)?;
        out.insert(start, amount);
    }
    Ok(out)
}

/// The batch in flight as `dir` holds it, if there is one. Read without the lock.
pub fn pending(dir: &Path) -> Result<Option<Pending>> {
    match fs::read_to_string(dir.join("pending.json")) {
        Ok(text) => Pending::from_json(&serde_json::from_str(&text).map_err(fail("pending.json"))?).map(Some),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(Error(format!("reading pending.json: {e}"))),
    }
}

/// The finished batches of the record, oldest first, each as the JSON line that was written. Read
/// without the lock.
pub fn payouts(dir: &Path) -> Result<Vec<Value>> {
    match fs::read_to_string(dir.join("payouts.jsonl")) {
        Ok(text) => text
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(|line| serde_json::from_str(line).map_err(fail("payouts.jsonl")))
            .collect(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(Error(format!("reading payouts.jsonl: {e}"))),
    }
}

/// The final shortfalls the operator knows of, by interval start: those left unpaid on purpose
/// (`min_payout`) and those of `acknowledge`. Read without the lock.
pub fn accepted_shortfalls(dir: &Path) -> Result<BTreeMap<u64, u128>> {
    match fs::read_to_string(dir.join("accepted-shortfalls.json")) {
        Ok(text) => amounts(Some(&serde_json::from_str(&text).map_err(fail("accepted-shortfalls.json"))?)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(e) => Err(Error(format!("reading accepted-shortfalls.json: {e}"))),
    }
}

/// The state directory.
pub struct Journal {
    dir: PathBuf,
    _lock: File,
}

impl Journal {
    /// Open the state directory `dir` (made if missing, mode 0700) and take its lock; a second
    /// run while one is going is refused.
    pub fn open(dir: &Path) -> Result<Journal> {
        fs::create_dir_all(dir).map_err(fail(&format!("making {}", dir.display())))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).map_err(fail("the state directory's mode"))?;
        }
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join("lock"))
            .map_err(fail("the lock file"))?;
        lock.try_lock().map_err(|_| Error("another run holds the lock; this run stops".to_owned()))?;
        Ok(Journal { dir: dir.to_path_buf(), _lock: lock })
    }

    fn write_atomic(&self, name: &str, text: &str) -> Result<()> {
        let path = self.dir.join(name);
        let temporary = self.dir.join(format!(".{name}.tmp"));
        let mut file = File::create(&temporary).map_err(fail(&format!("writing {name}")))?;
        file.write_all(text.as_bytes()).map_err(fail(&format!("writing {name}")))?;
        file.sync_all().map_err(fail(&format!("syncing {name}")))?;
        fs::rename(&temporary, &path).map_err(fail(&format!("renaming {name}")))?;
        File::open(&self.dir).and_then(|d| d.sync_all()).map_err(fail("syncing the state directory"))?;
        Ok(())
    }

    /// The batch in flight, if there is one.
    pub fn pending(&self) -> Result<Option<Pending>> {
        pending(&self.dir)
    }

    /// Record `pending` as the batch in flight (durably, before it is submitted).
    pub fn save_pending(&self, pending: &Pending) -> Result<()> {
        self.write_atomic("pending.json", &serde_json::to_string_pretty(&pending.to_json()).unwrap_or_default())
    }

    /// The batch is final: add it to the record and clear it.
    pub fn finish(&self, pending: &Pending, finalized_at: u64) -> Result<()> {
        self.record(pending, finalized_at)?;
        fs::remove_file(self.dir.join("pending.json")).map_err(fail("removing pending.json"))
    }

    fn record(&self, pending: &Pending, finalized_at: u64) -> Result<()> {
        let mut line = pending.to_json();
        if let Value::Object(map) = &mut line {
            map.insert("finalized_at".to_owned(), json!(finalized_at));
            map.insert("total".to_owned(), json!(pending.total().to_string()));
            if let Some(entries) = map.remove("entries") {
                // The record keeps the ids and outputs, not the signed bytes.
                let slim: Vec<Value> = entries
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|e| json!({ "id": e["id"], "nonce": e["nonce"], "fee": e["fee"], "outputs": e["outputs"], "included_at": e["included_at"] }))
                    .collect();
                map.insert("entries".to_owned(), Value::Array(slim));
            }
        }
        let mut record = OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.dir.join("payouts.jsonl"))
            .map_err(fail("payouts.jsonl"))?;
        writeln!(record, "{line}").map_err(fail("payouts.jsonl"))?;
        record.sync_all().map_err(fail("payouts.jsonl"))
    }

    /// What finished batches paid for each interval, from the record.
    pub fn paid_by_interval(&self) -> Result<BTreeMap<u64, u128>> {
        let mut out: BTreeMap<u64, u128> = BTreeMap::new();
        for value in payouts(&self.dir)? {
            for (start, amount) in amounts(value.get("paid_by_interval"))? {
                let sum = out.entry(start).or_insert(0);
                *sum = sum.saturating_add(amount);
            }
        }
        Ok(out)
    }

    /// Record shortfalls the operator knows of (see [`accepted_shortfalls`]).
    pub fn accept_shortfalls(&self, add: &BTreeMap<u64, u128>) -> Result<()> {
        let mut all = accepted_shortfalls(&self.dir)?;
        let before = all.clone();
        for (start, amount) in add {
            let entry = all.entry(*start).or_insert(0);
            *entry = (*entry).max(*amount);
        }
        if all == before {
            return Ok(());
        }
        let list: Vec<Value> = all.iter().map(|(s, v)| json!([s, v.to_string()])).collect();
        self.write_atomic("accepted-shortfalls.json", &Value::Array(list).to_string())
    }

    /// The day of the last transfer to the vault (see [`crate::run::Context::to_vault`]).
    pub fn vault_day(&self) -> Option<u64> {
        let text = fs::read_to_string(self.dir.join("last-vault.json")).ok()?;
        serde_json::from_str::<Value>(&text).ok()?.get("day")?.as_u64()
    }

    /// Record a transfer to the vault.
    pub fn save_vault(&self, day: u64, amount: u128, id: &str) -> Result<()> {
        self.write_atomic("last-vault.json", &json!({ "day": day, "amount": amount.to_string(), "id": id }).to_string())
    }

    /// Close the batch in flight although not all of it was paid (an operator's decision, after
    /// checking that the rest can never be included). The transactions that were paid go to the
    /// record; what they paid for each interval is not known, so the record does not claim it.
    pub fn abandon(&self, finalized_at: u64) -> Result<()> {
        if let Some(pending) = self.pending()? {
            let mut paid = pending.clone();
            paid.entries.retain(|e| e.included_at.is_some());
            paid.paid_by_interval.clear();
            if !paid.entries.is_empty() {
                self.record(&paid, finalized_at)?;
            }
            let name = format!("abandoned-{}.json", pending.created_ms);
            fs::rename(self.dir.join("pending.json"), self.dir.join(name)).map_err(fail("moving pending.json"))?;
        }
        Ok(())
    }

    /// Write the outcome of this run.
    pub fn save_report(&self, report: &Value) -> Result<()> {
        self.write_atomic("last-run.json", &serde_json::to_string_pretty(report).unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("payout-journal-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    fn sample() -> Pending {
        Pending {
            created_ms: 7,
            as_of: 100,
            intervals: vec![86_400_000],
            paid_by_interval: BTreeMap::from([(86_400_000, 40)]),
            entries: vec![Entry {
                id: "ab".repeat(32),
                nonce: 3,
                fee: 12,
                hex: "00ff".to_owned(),
                outputs: vec![("tice1x".to_owned(), u128::MAX), ("tice1y".to_owned(), 1)],
                included_at: None,
                former: vec!["cd".repeat(32)],
            }],
        }
    }

    #[test]
    fn a_pending_batch_survives_a_restart_and_is_recorded_once_final() {
        let dir = scratch("roundtrip");
        {
            let journal = Journal::open(&dir).unwrap();
            journal.save_pending(&sample()).unwrap();
        }
        let journal = Journal::open(&dir).unwrap();
        assert_eq!(journal.pending().unwrap(), Some(sample()));
        journal.finish(&sample(), 120).unwrap();
        assert_eq!(journal.pending().unwrap(), None);
        let record = fs::read_to_string(dir.join("payouts.jsonl")).unwrap();
        assert_eq!(record.lines().count(), 1);
        assert!(!record.contains("00ff"), "the record keeps no signed bytes");
        assert_eq!(journal.paid_by_interval().unwrap()[&86_400_000], 40);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_second_run_is_refused_while_the_first_holds_the_lock() {
        let dir = scratch("lock");
        let first = Journal::open(&dir).unwrap();
        assert!(Journal::open(&dir).is_err());
        drop(first);
        assert!(Journal::open(&dir).is_ok());
        let _ = fs::remove_dir_all(&dir);
    }
}
