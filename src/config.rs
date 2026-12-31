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
//!   "closing_margin_minutes": 15,
//!   "max_indexer_lag_blocks": 30
//! }
//! ```
//!
//! Amounts are decimal strings of base units (1 ROOT = 10^18). Only `validator`, `relay`,
//! `indexer`, `crypto_dir`, `key_file`, `passphrase_file` and `state_dir` are required.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::api::Endpoint;
use crate::{Error, Result, fail};

/// The configuration.
#[derive(Debug, Clone)]
pub struct Config {
    /// The validator's registered name.
    pub validator: String,
    /// The relay's API (submissions, nonces, balance, pool).
    pub relay: SocketAddr,
    /// The indexer's API (measurements, searches).
    pub indexer: Endpoint,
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
    /// Start no payment for an interval whose window ends within this time: it might arrive too
    /// late to count. Twice as long when the payout wallet is refilled first.
    pub closing_margin_minutes: u64,
    /// The most blocks the indexer may be behind the relay.
    pub max_indexer_lag_blocks: u64,
    /// Optional: the most ROOT one batch may pay to voters. A batch above it is not signed. It
    /// comes on top of the check of every interval against the relay's blocks.
    pub max_batch: Option<u128>,
    /// The payout account is a wallet that its owner also uses, such as the validator account. A
    /// transaction of the owner is then normal: a run waits for it, and closes a batch that lost
    /// its nonce to it without help.
    pub shared_wallet: bool,
    /// Optional: the encrypted key file of the validator account, under the passphrase of
    /// `passphrase_file`. What the payout account is short for a payout is then sent from there.
    pub refill_key_file: Option<PathBuf>,
    /// Optional: the address that gets what is left in the validator account once a day, after the
    /// voters are paid. It needs `shared_wallet` or `refill_key_file`.
    pub vault_address: Option<String>,
    /// ROOT that stays in the validator account, on top of the voters' part of the running interval.
    pub vault_keep: u128,
    /// Optional: an address that `voterpay-notify` calls after every run, so that a monitoring
    /// service can tell when the runs stop.
    pub heartbeat_url: Option<String>,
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
            "closing_margin_minutes",
            "max_indexer_lag_blocks",
            "max_batch",
            "shared_wallet",
            "refill_key_file",
            "vault_address",
            "vault_keep",
            "other_payout_addresses",
            "heartbeat_url",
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
        let refill_key_file: Option<PathBuf> = match value.get("refill_key_file") {
            None => None,
            Some(Value::String(path)) => Some(path.into()),
            Some(_) => return Err(Error("refill_key_file must be a path".to_owned())),
        };
        let filled_by_rewards = shared_wallet || refill_key_file.is_some();
        let config = Config {
            validator: text("validator")?,
            relay: addr("relay")?,
            indexer: text("indexer")?.parse().map_err(fail("indexer"))?,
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
            runway_intervals: u32::try_from(num("runway_intervals", if filled_by_rewards { 1 } else { 3 })?)
                .map_err(fail("runway_intervals"))?,
            deadline_warning_hours: num("deadline_warning_hours", 12)?,
            closing_margin_minutes: num("closing_margin_minutes", 15)?,
            max_indexer_lag_blocks: num("max_indexer_lag_blocks", 30)?,
            max_batch: if value.get("max_batch").is_some() { Some(units("max_batch", 0)?) } else { None },
            shared_wallet,
            refill_key_file,
            vault_address: value.get("vault_address").and_then(Value::as_str).map(str::to_owned),
            vault_keep: units("vault_keep", 1_000_000_000_000_000_000)?,
            heartbeat_url: match value.get("heartbeat_url") {
                None => None,
                Some(Value::String(url))
                    if url.starts_with("https://")
                        && !url.contains(|c: char| c.is_whitespace() || c == '"' || c == '\\') =>
                {
                    Some(url.clone())
                }
                Some(_) => return Err(Error("heartbeat_url must be an https:// address".to_owned())),
            },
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
        if config.shared_wallet && config.refill_key_file.is_some() {
            return Err(Error(
                "shared_wallet and refill_key_file exclude each other: the validator wallet pays the voters, or it refills \
                 the wallet that does"
                    .to_owned(),
            ));
        }
        if config.refill_key_file.as_ref() == Some(&config.key_file) {
            return Err(Error("refill_key_file must be another key than key_file".to_owned()));
        }
        if config.vault_address.is_some() && !filled_by_rewards {
            return Err(Error(
                "vault_address works only when Voterpay has the key of your validator wallet (shared_wallet or refill_key_file)"
                    .to_owned(),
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
    fn a_refill_needs_another_key_and_no_shared_wallet() {
        let with = |text: &str| Config::parse(&MINIMAL.replacen('{', &format!("{{ {text},"), 1));
        let refill = with(r#""refill_key_file": "/r", "vault_address": "tice1x""#).unwrap();
        assert_eq!((refill.refill_key_file, refill.runway_intervals), (Some("/r".into()), 1));
        assert!(with(r#""refill_key_file": "/k""#).is_err());
        assert!(with(r#""refill_key_file": true"#).is_err());
        assert!(with(r#""refill_key_file": "/r", "shared_wallet": true"#).is_err());
    }

    #[test]
    fn only_the_indexer_may_be_public_and_only_over_https() {
        let with = |key: &str, old: &str, new: &str| {
            Config::parse(&MINIMAL.replace(&format!("\"{key}\": \"{old}\""), &format!("\"{key}\": \"{new}\"")))
        };
        let public = with("indexer", "127.0.0.1:2", "https://api.example.org/indexer/").unwrap();
        assert_eq!(public.indexer, Endpoint::Public("https://api.example.org/indexer".to_owned()));
        assert!(with("indexer", "127.0.0.1:2", "http://api.example.org/indexer").is_err());
        assert!(with("indexer", "127.0.0.1:2", "https://a b").is_err());
        assert!(with("relay", "127.0.0.1:1", "https://api.example.org").is_err());
    }

    #[test]
    fn a_misspelt_key_is_refused() {
        let text = MINIMAL.replace("\"validator\"", "\"validtor\": \"x\", \"validator\"");
        assert!(Config::parse(&text).unwrap_err().0.contains("validtor"));
    }

    #[test]
    fn a_fee_under_the_floor_is_refused() {
        let text = MINIMAL.replace("}", ", \"fee_percent\": 90 }");
        assert!(Config::parse(&text).is_err());
    }
}
