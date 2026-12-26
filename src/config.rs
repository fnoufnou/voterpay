//! The operator's configuration file (JSON).
//!
//! ```json
//! {
//!   "validator": "myvalidator",
//!   "relay": "127.0.0.1:17669",
//!   "indexer": "127.0.0.1:17670",
//!   "crypto_dir": "/etc/voterpay/network",
//!   "key_file": "/etc/voterpay/payout.key",
//!   "passphrase_file": "/etc/voterpay/payout.pass",
//!   "state_dir": "/var/lib/voterpay",
//!   "memo": "myvalidator reward share",
//!   "min_payout": "0",
//!   "fee_percent": 100,
//!   "max_outputs": 256,
//!   "reserve": "1000000000000000000",
//!   "confirmations": 120,
//!   "confirm_timeout_seconds": 900,
//!   "runway_intervals": 3,
//!   "deadline_warning_hours": 12,
//!   "max_indexer_lag_blocks": 30
//! }
//! ```
//!
//! Amounts are decimal strings of base units (1 ROOT = 10^18). Only `validator`, `relay`,
//! `indexer`, `crypto_dir`, `key_file`, `passphrase_file` and `state_dir` are required.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::{Error, Result, fail};

/// The configuration.
#[derive(Debug, Clone)]
pub struct Config {
    /// The validator's registered name.
    pub validator: String,
    /// The relay's API (submissions, nonces, balance, pool).
    pub relay: SocketAddr,
    /// The indexer's API (measurements, searches).
    pub indexer: SocketAddr,
    /// The directory of the release's `network.json` and `milestones.json`.
    pub crypto_dir: PathBuf,
    /// The payout account's encrypted key file.
    pub key_file: PathBuf,
    /// The file that holds its passphrase.
    pub passphrase_file: PathBuf,
    /// The tool's state directory.
    pub state_dir: PathBuf,
    /// The memo of each transfer (at most 255 bytes).
    pub memo: String,
    /// A voter owed less than this is not paid (and the indexer counts it as a shortfall).
    pub min_payout: u128,
    /// The fee as a percentage of the floor, at least 100.
    pub fee_percent: u32,
    /// The most outputs of one transfer (1 to 256).
    pub max_outputs: usize,
    /// ROOT that stays on the payout account after a batch and its fees.
    pub reserve: u128,
    /// On a network without finality: the confirmations after which a block counts as final.
    pub confirmations: u64,
    /// How long a run waits for its batch to be included and final.
    pub confirm_timeout_seconds: u64,
    /// The check warns when the balance covers fewer intervals than this.
    pub runway_intervals: u32,
    /// The check warns when an interval still owes and its window ends within this many hours.
    pub deadline_warning_hours: u64,
    /// The most blocks the indexer may be behind the relay.
    pub max_indexer_lag_blocks: u64,
    /// Optional: the encrypted key file of the account that tops the payout account up (the
    /// validator account). When set, a run that finds the payout account short sends the
    /// difference from this account and pays in the next run. The payout account then never
    /// needs a manual top-up, and the voters are paid by an address the validator account did
    /// not fund (indexer.md, section 7).
    pub top_up_key_file: Option<PathBuf>,
    /// The file that holds the top-up key's passphrase.
    pub top_up_passphrase_file: Option<PathBuf>,
    /// ROOT sent on top of what a batch is short, so that the next batches need no top-up.
    pub top_up_extra: u128,
    /// Optional: the most ROOT one batch may pay to voters. A batch above it is not signed. It
    /// comes on top of the check of every interval against the relay's blocks.
    pub max_batch: Option<u128>,
    /// The payout account is a wallet that its owner also uses, such as the validator account. A
    /// transaction of the owner is then normal: a run waits for it, and closes a batch that lost
    /// its nonce to it without help.
    pub shared_wallet: bool,
    /// Optional: the address that gets what is left in the validator account once a day, after the
    /// voters are paid. It needs a key of that account: `shared_wallet` or `top_up_key_file`.
    pub vault_address: Option<String>,
    /// ROOT that stays in the validator account, on top of the voters' part of the running interval.
    pub vault_keep: u128,
    /// Optional: payout addresses of other declarations that the operator pays from elsewhere,
    /// such as the old address during a change of payout address. They raise no finding.
    pub other_payout_addresses: Vec<String>,
}

impl Config {
    /// The configuration in the file `path`.
    pub fn load(path: &Path) -> Result<Config> {
        let text = std::fs::read_to_string(path).map_err(fail(&format!("reading {}", path.display())))?;
        Config::parse(&text)
    }

    /// The configuration of the text `text`.
    pub fn parse(text: &str) -> Result<Config> {
        let value: Value = serde_json::from_str(text).map_err(fail("the configuration"))?;
        let known = [
            "validator",
            "relay",
            "indexer",
            "crypto_dir",
            "key_file",
            "passphrase_file",
            "state_dir",
            "memo",
            "min_payout",
            "fee_percent",
            "max_outputs",
            "reserve",
            "confirmations",
            "confirm_timeout_seconds",
            "runway_intervals",
            "deadline_warning_hours",
            "max_indexer_lag_blocks",
            "top_up_key_file",
            "top_up_passphrase_file",
            "top_up_extra",
            "max_batch",
            "shared_wallet",
            "vault_address",
            "vault_keep",
            "other_payout_addresses",
        ];
        if let Some(map) = value.as_object()
            && let Some(unknown) = map.keys().find(|k| !known.contains(&k.as_str()))
        {
            return Err(Error(format!("the configuration has an unknown key {unknown:?}")));
        }
        let text = |key: &str| -> Result<String> {
            value
                .get(key)
                .and_then(Value::as_str)
                .map(str::to_owned)
                .ok_or_else(|| Error(format!("the configuration has no {key}")))
        };
        let addr = |key: &str| -> Result<SocketAddr> { text(key)?.parse().map_err(fail(key)) };
        let units = |key: &str, default: u128| -> Result<u128> {
            match value.get(key) {
                None => Ok(default),
                Some(Value::String(s)) => s.parse().map_err(fail(key)),
                Some(_) => Err(Error(format!("{key} must be a decimal string of base units"))),
            }
        };
        let num = |key: &str, default: u64| -> Result<u64> {
            match value.get(key) {
                None => Ok(default),
                Some(v) => v.as_u64().ok_or_else(|| Error(format!("{key} must be a whole number"))),
            }
        };
        let memo = value.get("memo").and_then(Value::as_str).unwrap_or("").to_owned();
        if memo.len() > 255 {
            return Err(Error("the memo is longer than 255 bytes".to_owned()));
        }
        let shared_wallet = match value.get("shared_wallet") {
            None => false,
            Some(flag) => flag.as_bool().ok_or_else(|| Error("shared_wallet must be true or false".to_owned()))?,
        };
        let config = Config {
            validator: text("validator")?,
            relay: addr("relay")?,
            indexer: addr("indexer")?,
            crypto_dir: text("crypto_dir")?.into(),
            key_file: text("key_file")?.into(),
            passphrase_file: text("passphrase_file")?.into(),
            state_dir: text("state_dir")?.into(),
            memo,
            min_payout: units("min_payout", 0)?,
            fee_percent: u32::try_from(num("fee_percent", 100)?).map_err(fail("fee_percent"))?,
            max_outputs: usize::try_from(num("max_outputs", 256)?).map_err(fail("max_outputs"))?,
            reserve: units("reserve", 0)?,
            confirmations: num("confirmations", 120)?,
            confirm_timeout_seconds: num("confirm_timeout_seconds", 900)?,
            runway_intervals: u32::try_from(num("runway_intervals", if shared_wallet { 1 } else { 3 })?)
                .map_err(fail("runway_intervals"))?,
            deadline_warning_hours: num("deadline_warning_hours", 12)?,
            max_indexer_lag_blocks: num("max_indexer_lag_blocks", 30)?,
            top_up_key_file: value.get("top_up_key_file").and_then(Value::as_str).map(PathBuf::from),
            top_up_passphrase_file: value.get("top_up_passphrase_file").and_then(Value::as_str).map(PathBuf::from),
            top_up_extra: units("top_up_extra", 0)?,
            max_batch: if value.get("max_batch").is_some() { Some(units("max_batch", 0)?) } else { None },
            shared_wallet,
            vault_address: value.get("vault_address").and_then(Value::as_str).map(str::to_owned),
            vault_keep: units("vault_keep", 1_000_000_000_000_000_000)?,
            other_payout_addresses: match value.get("other_payout_addresses") {
                None => Vec::new(),
                Some(Value::Array(list)) if list.iter().all(Value::is_string) => {
                    list.iter().filter_map(Value::as_str).map(str::to_owned).collect()
                }
                Some(_) => {
                    return Err(Error("other_payout_addresses must be a list of addresses".to_owned()));
                }
            },
        };
        if config.top_up_key_file.is_some() != config.top_up_passphrase_file.is_some() {
            return Err(Error("top_up_key_file and top_up_passphrase_file go together".to_owned()));
        }
        if config.top_up_key_file.is_some() && config.top_up_key_file.as_deref() == Some(config.key_file.as_path()) {
            return Err(Error("top_up_key_file must be another account than key_file".to_owned()));
        }
        if config.shared_wallet && config.top_up_key_file.is_some() {
            return Err(Error("shared_wallet and top_up_key_file exclude each other".to_owned()));
        }
        if config.vault_address.is_some() && !config.shared_wallet && config.top_up_key_file.is_none() {
            return Err(Error(
                "vault_address needs the key of the validator wallet: shared_wallet or top_up_key_file".to_owned(),
            ));
        }
        if config.fee_percent < 100 {
            return Err(Error("fee_percent must be at least 100: a fee under the floor is refused".to_owned()));
        }
        if !(1..=256).contains(&config.max_outputs) {
            return Err(Error("max_outputs must be 1 to 256".to_owned()));
        }
        Ok(config)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINIMAL: &str = r#"{ "validator": "v", "relay": "127.0.0.1:1", "indexer": "127.0.0.1:2",
        "crypto_dir": "/c", "key_file": "/k", "passphrase_file": "/p", "state_dir": "/s" }"#;

    #[test]
    fn the_defaults_fill_what_the_file_leaves_out() {
        let config = Config::parse(MINIMAL).unwrap();
        assert_eq!(config.max_outputs, 256);
        assert_eq!(config.fee_percent, 100);
        assert_eq!(config.min_payout, 0);
        assert_eq!((config.shared_wallet, config.runway_intervals), (false, 3));
        let shared = Config::parse(&MINIMAL.replacen('{', r#"{ "shared_wallet": true,"#, 1)).unwrap();
        assert_eq!((shared.shared_wallet, shared.runway_intervals), (true, 1));
        assert!(Config::parse(&MINIMAL.replacen('{', r#"{ "vault_address": "tice1x","#, 1)).is_err());
    }

    #[test]
    fn a_misspelt_key_is_refused() {
        let text = MINIMAL.replace("\"validator\"", "\"validtor\": \"x\", \"validator\"");
        assert!(Config::parse(&text).unwrap_err().0.contains("validtor"));
    }

    #[test]
    fn a_top_up_key_needs_its_passphrase_and_another_account() {
        let half = MINIMAL.replace("}", ", \"top_up_key_file\": \"/t\" }");
        assert!(Config::parse(&half).is_err());
        let same = MINIMAL.replace("}", ", \"top_up_key_file\": \"/k\", \"top_up_passphrase_file\": \"/tp\" }");
        assert!(Config::parse(&same).is_err());
        let good = MINIMAL.replace(
            "}",
            ", \"top_up_key_file\": \"/t\", \"top_up_passphrase_file\": \"/tp\", \"top_up_extra\": \"5\" }",
        );
        let config = Config::parse(&good).unwrap();
        assert_eq!(config.top_up_extra, 5);
    }

    #[test]
    fn a_fee_under_the_floor_is_refused() {
        let text = MINIMAL.replace("}", ", \"fee_percent\": 90 }");
        assert!(Config::parse(&text).is_err());
    }
}
