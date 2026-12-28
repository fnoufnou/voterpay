//! `voterpay`: pays a validator's declared reward share to its voters.
//!
//! Consensus stores a validator's terms (`SHARE_DECLARE`) and pays nothing; the indexer measures,
//! for every interval of the terms, what each voter was owed (`expected`) and what the payout
//! address paid it in the interval's receipt window (`credited`, `docs/spec/indexer.md` section
//! 6). This tool reads those figures from the operator's own indexer and pays each voter its
//! **shortfall**: what the indexer still counts as owed. Paying the shortfall, and not a figure of
//! its own, makes every run idempotent: a run after a crash, a second run, or a run after a
//! partial payment pays only what is still missing, and an interval that has been paid in full
//! shows a shortfall of 0 to the tool as it does to the indexer.
//!
//! The parts: [`config`] the operator's file, [`api`] the relay's and the indexer's API,
//! [`chain`] the chain's identity and rules, [`plan`] the pure arithmetic (who is paid what, in
//! which batches), [`journal`] the crash-safe record of signed and submitted transactions, and
//! [`run`] the steps of one run.

pub mod api;
pub mod chain;
pub mod config;
pub mod journal;
pub mod mnemonic;
pub mod plan;
pub mod reading;
pub mod run;

use std::fmt;

/// An error of the tool: a message that says what failed and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(pub String);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

/// The tool's result.
pub type Result<T> = std::result::Result<T, Error>;

/// A function that turns any error into the tool's, prefixed with `what`.
pub fn fail<E: fmt::Display>(what: &str) -> impl Fn(E) -> Error + '_ {
    move |error| Error(format!("{what}: {error}"))
}

/// An error made from `text`.
pub fn err<T>(text: impl Into<String>) -> Result<T> {
    Err(Error(text.into()))
}
