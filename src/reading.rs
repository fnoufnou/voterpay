//! The voters' lines of the open intervals, kept while they are read.
//!
//! The indexer answers for one voter at a time, so reading them all takes a while: more than a
//! second for each voter. Every line is written to `reading.jsonl` as soon as it is known, and a
//! run that was interrupted goes on from there.
//!
//! A line stays true for as long as the interval's totals are the same. The interval has ended, so
//! what its voters expect is fixed, and a credit to one of them would raise the total credited.
//! Hence the first line of the file names the intervals with their totals, and a file whose totals
//! differ from the indexer's present ones is thrown away.

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::plan::{Interval, VoterLine};
use crate::{Result, fail};

/// The name of the file in the state directory.
const NAME: &str = "reading.jsonl";

/// What is known so far.
pub struct Reading {
    path: PathBuf,
    file: Option<File>,
    known: BTreeMap<String, Vec<VoterLine>>,
}

impl Reading {
    /// Take up what `dir` holds for these `intervals` of `validator`. Only a run that holds the
    /// lock may `write`; a plan reads what is there.
    pub fn open(dir: &Path, validator: &str, intervals: &[Interval], write: bool) -> Result<Reading> {
        let path = dir.join(NAME);
        let head = head(validator, intervals);
        let text = fs::read_to_string(&path).unwrap_or_default();
        let mut lines = text.lines();
        let same = lines.next() == Some(head.as_str());
        let mut known = BTreeMap::new();
        if same {
            // A line that was cut off by a crash is not read, and so its voter is asked again.
            known.extend(lines.filter_map(entry));
        }
        let mut file = None;
        if write {
            // Written anew, so that nothing follows a line that was cut off.
            let mut new = OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .open(&path)
                .map_err(fail("writing reading.jsonl"))?;
            let mut out = head + "\n";
            for (voter, of_voter) in &known {
                out.push_str(&line(voter, of_voter));
            }
            new.write_all(out.as_bytes()).map_err(fail("writing reading.jsonl"))?;
            file = Some(new);
        }
        Ok(Reading { path, file, known })
    }

    /// The lines of `voter`, if they were read before.
    pub fn get(&self, voter: &str) -> Option<&[VoterLine]> {
        self.known.get(voter).map(Vec::as_slice)
    }

    /// How many voters are known.
    pub fn len(&self) -> usize {
        self.known.len()
    }

    /// Whether no voter is known.
    pub fn is_empty(&self) -> bool {
        self.known.is_empty()
    }

    /// Keep the lines of `voter`.
    pub fn keep(&mut self, voter: &str, lines: &[VoterLine]) -> Result<()> {
        match &mut self.file {
            Some(file) => file.write_all(line(voter, lines).as_bytes()).map_err(fail("writing reading.jsonl")),
            None => Ok(()),
        }
    }

    /// Forget everything: the lines contradict each other, so the next run asks them all again.
    pub fn forget(self) {
        if self.file.is_some() {
            let _ = fs::remove_file(self.path);
        }
    }
}

fn head(validator: &str, intervals: &[Interval]) -> String {
    let of =
        |i: &Interval| json!([i.start_ms, i.end_ms, i.payout_address, i.expected.to_string(), i.credited.to_string()]);
    json!({ "validator": validator, "intervals": intervals.iter().map(of).collect::<Vec<_>>() }).to_string()
}

fn line(voter: &str, lines: &[VoterLine]) -> String {
    let of = |l: &VoterLine| json!([l.start_ms, l.expected.to_string(), l.credited.to_string()]);
    json!([voter, lines.iter().map(of).collect::<Vec<_>>()]).to_string() + "\n"
}

fn entry(text: &str) -> Option<(String, Vec<VoterLine>)> {
    let value: Value = serde_json::from_str(text).ok()?;
    let voter = value.get(0)?.as_str()?;
    let amount = |v: Option<&Value>| v?.as_str()?.parse().ok();
    let lines = value.get(1)?.as_array()?.iter().map(|l| {
        Some(VoterLine {
            voter: voter.to_owned(),
            start_ms: l.get(0)?.as_u64()?,
            expected: amount(l.get(1))?,
            credited: amount(l.get(2))?,
        })
    });
    Some((voter.to_owned(), lines.collect::<Option<_>>()?))
}
