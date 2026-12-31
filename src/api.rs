//! The relay's and the indexer's API as the tool uses them (`docs/spec/api.md`,
//! `docs/spec/indexer.md`): every call is a `POST` of a JSON object that names the network, over
//! plain HTTP/1.1 to an address the operator controls (the loopback or a private network), or, for
//! a public indexer only, over HTTPS with the system's `curl`.
//!
//! The transport is the [`Transport`] trait, so that the tests put an in-memory node behind it.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::process::{Command, Stdio};
use std::time::Duration;

use heartwood_primitives::hex;
use serde_json::{Value, json};

use crate::plan::{Interval, State, Terms, VoterLine};
use crate::{Error, Result, err, fail};

/// The most bytes of one reply that are read: 64 MiB.
const MAX_REPLY: u64 = 64 * 1024 * 1024;
/// The most transactions one submission may carry (`api.md` 4.13).
pub const SUBMIT_LIMIT: usize = 40;
/// The page size of the searches.
const PAGE: u64 = 100;
/// How often a retriable answer (503 `unavailable` of a heavy read, 429) is asked again.
const RETRIES: u32 = 6;
/// How often a call is made again after a connection that failed.
const RECONNECTS: u32 = 3;

/// A `POST` to a route under `/api`; returns the status and the body.
pub trait Transport {
    /// Post `body` to `route` (such as `/network/status`).
    fn post(&self, route: &str, body: &str) -> Result<(u16, String)>;
}

/// HTTP/1.1 over a plain socket.
#[derive(Debug, Clone)]
pub struct Http {
    /// The API's address.
    pub address: SocketAddr,
    /// How long each step of a call may take.
    pub timeout: Duration,
}

impl Transport for Http {
    fn post(&self, route: &str, body: &str) -> Result<(u16, String)> {
        let what = format!("calling {} {route}", self.address);
        let mut stream = TcpStream::connect_timeout(&self.address, self.timeout).map_err(fail(&what))?;
        stream.set_read_timeout(Some(self.timeout)).map_err(fail(&what))?;
        stream.set_write_timeout(Some(self.timeout)).map_err(fail(&what))?;
        let request = format!(
            "POST /api{route} HTTP/1.1\r\nHost: {}\r\nContent-Type: application/json\r\n\
             Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            self.address,
            body.len()
        );
        stream.write_all(request.as_bytes()).map_err(fail(&what))?;
        let mut raw = Vec::new();
        (&mut stream).take(MAX_REPLY).read_to_end(&mut raw).map_err(fail(&what))?;
        parse_reply(&raw).map_err(|reason| Error(format!("{what}: {reason}")))
    }
}

/// HTTPS through the system's `curl`, which checks the certificate. It is only for a public
/// indexer: the relay is always the operator's own, because it is what the indexer is checked with.
#[derive(Debug, Clone)]
pub struct Https {
    /// The address before `/api`, such as `https://api.example.org/indexer`.
    pub base: String,
    /// How long a call may take.
    pub timeout: Duration,
}

impl Transport for Https {
    fn post(&self, route: &str, body: &str) -> Result<(u16, String)> {
        let url = format!("{}/api{route}", self.base);
        let what = format!("calling {url}");
        let mut child = Command::new("curl")
            .args(["-q", "-sS", "--proto", "=https", "--user-agent", "voterpay"])
            .args(["--max-time", &self.timeout.as_secs().max(1).to_string()])
            .args(["--max-filesize", &MAX_REPLY.to_string()])
            .args(["-H", "Content-Type: application/json", "-H", "Expect:"])
            .args(["--data-binary", "@-", "-w", "\n%{http_code}", "--", &url])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(fail("starting curl"))?;
        // curl reads all of its input before it writes, so this cannot block on a full pipe.
        let sent = child.stdin.take().map(|mut input| input.write_all(body.as_bytes()));
        let output = child.wait_with_output().map_err(fail(&what))?;
        if !output.status.success() {
            return err(format!("{what}: {}", String::from_utf8_lossy(&output.stderr).trim()));
        }
        sent.transpose().map_err(fail(&what))?;
        let text = String::from_utf8_lossy(&output.stdout);
        let (reply, code) = text.rsplit_once('\n').ok_or_else(|| Error(format!("{what}: no answer")))?;
        Ok((code.parse().map_err(fail(&what))?, reply.to_owned()))
    }
}

/// Where the indexer is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Endpoint {
    /// The operator's own, over plain HTTP.
    Private(SocketAddr),
    /// A public one, over HTTPS.
    Public(String),
}

impl std::str::FromStr for Endpoint {
    type Err = Error;

    fn from_str(text: &str) -> Result<Endpoint> {
        let Some(rest) = text.strip_prefix("https://") else {
            return text.parse().map(Endpoint::Private).map_err(|_| {
                Error(format!("{text:?} is not an IP address and port, and not an address with https://"))
            });
        };
        let plain = |c: char| c.is_ascii_alphanumeric() || "./:-_".contains(c);
        if rest.is_empty() || !rest.chars().all(plain) {
            return err(format!("{text:?} is not a plain https:// address"));
        }
        Ok(Endpoint::Public(text.trim_end_matches('/').to_owned()))
    }
}

impl Endpoint {
    /// The transport to it.
    pub fn transport(&self, timeout: Duration) -> Box<dyn Transport> {
        match self {
            Endpoint::Private(address) => Box::new(Http { address: *address, timeout }),
            Endpoint::Public(base) => Box::new(Https { base: base.clone(), timeout }),
        }
    }
}

/// The status and body of an HTTP/1.1 answer, a chunked body put together.
fn parse_reply(raw: &[u8]) -> std::result::Result<(u16, String), String> {
    let text = String::from_utf8_lossy(raw);
    let (head, body) = text.split_once("\r\n\r\n").ok_or("the answer has no header")?;
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse().ok())
        .ok_or("the answer has no status")?;
    let chunked = head
        .lines()
        .any(|line| line.to_ascii_lowercase().starts_with("transfer-encoding:") && line.contains("chunked"));
    let body = if chunked { dechunk(body)? } else { body.to_owned() };
    Ok((status, body))
}

fn dechunk(mut rest: &str) -> std::result::Result<String, String> {
    let mut out = String::new();
    loop {
        let (size, after) = rest.split_once("\r\n").ok_or("a chunk has no size line")?;
        let size = usize::from_str_radix(size.split(';').next().unwrap_or("").trim(), 16)
            .map_err(|_| "a chunk size is not hexadecimal".to_owned())?;
        if size == 0 {
            return Ok(out);
        }
        out.push_str(after.get(..size).ok_or("a chunk is cut short")?);
        rest = after.get(size..).and_then(|tail| tail.strip_prefix("\r\n")).ok_or("a chunk has no end")?;
    }
}

/// A block: its height, id and time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    /// The height.
    pub index: u64,
    /// The block id.
    pub hash: String,
    /// Milliseconds since 1970.
    pub timestamp_ms: u64,
}

impl Block {
    /// The block as a `BlockIdentifier`.
    pub fn identifier(&self) -> Value {
        json!({ "index": self.index, "hash": self.hash })
    }
}

/// What `/network/status` says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    /// The tip.
    pub tip: Block,
    /// The highest finalized height, on a network that enforces finality.
    pub finalized_height: Option<u64>,
    /// Whether the node calls itself synced.
    pub synced: bool,
    /// The chain id.
    pub chain_id: Option<u64>,
}

/// What `/indexer/status` says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexerStatus {
    /// `following`, `catching_up`, `chain_mismatch` or `halted`.
    pub state: String,
    /// The chain the indexer is bound to.
    pub chain_id: u64,
    /// Its genesis hash.
    pub genesis_hash: String,
    /// The relay's tip as the indexer last saw it, and whether that relay is synced.
    pub relay: Option<(u64, bool)>,
    /// The indexed tip.
    pub indexed: u64,
}

/// The confirmed and pooled nonce of an account, and its liquid ROOT balance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    /// The confirmed nonce.
    pub nonce: u64,
    /// The highest nonce in the relay's pool, or `nonce`.
    pub mempool_nonce: u64,
    /// The liquid ROOT balance at the tip.
    pub balance: u128,
}

/// The answer of `/transaction/submit`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Submitted {
    /// The ids admitted to the pool.
    pub accepted: Vec<String>,
    /// The ids that were valid but not admitted (`pool_full`, `sender_pool_limit`).
    pub excess: Vec<String>,
    /// The position and refusal code of each refused submission.
    pub invalid: Vec<(usize, String)>,
}

/// One validator of `/validator/list`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatorEntry {
    /// Its name.
    pub name: String,
    /// Its account address.
    pub address: String,
    /// `active`, `resigned_temporary` or `resigned_permanent`.
    pub status: String,
    /// The height of its registration (1 for a genesis validator).
    pub registration_height: u64,
    /// Whether the relay would refuse a vote naming it as offline (absent: unknown).
    pub vote_offline: Option<bool>,
    /// Its current terms as consensus stores them.
    pub terms: Option<StoredTerms>,
}

/// The reward-sharing terms of a validator's record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredTerms {
    /// The share, in basis points.
    pub share_basis_points: u32,
    /// The interval's length in days.
    pub interval_days: u32,
    /// The payout address.
    pub payout_address: String,
    /// The height of the declaration.
    pub change_height: u64,
}

/// What a produced block paid its producer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Produced {
    /// The block.
    pub block: Block,
    /// The producer's address.
    pub producer: String,
    /// The producer's payout.
    pub forger_payout: u128,
}

/// One API (the relay's or the indexer's) of one network.
pub struct Api<'a> {
    transport: &'a dyn Transport,
    network: Value,
    /// Waits between retries; the tests pass a function that does not sleep.
    pub sleep: fn(Duration),
}

fn number(value: Option<&Value>, what: &str) -> Result<u64> {
    match value {
        Some(Value::Number(n)) => n.as_u64().ok_or_else(|| Error(format!("{what} is not a whole number"))),
        Some(Value::String(s)) => s.parse().map_err(fail(what)),
        _ => err(format!("the answer has no {what}")),
    }
}

fn small(value: Option<&Value>, what: &str) -> Result<u32> {
    u32::try_from(number(value, what)?).map_err(fail(what))
}

/// A decimal string of base units.
pub fn units(value: Option<&Value>, what: &str) -> Result<u128> {
    match value {
        Some(Value::String(s)) => s.parse().map_err(fail(what)),
        _ => err(format!("the answer has no {what}")),
    }
}

/// Whether an amount is of ROOT: its asset id is all zeros. Only a node without the asset layer
/// leaves the id out, and there ROOT is the only asset.
fn is_root(amount: &Value) -> bool {
    match amount.pointer("/currency/metadata/asset_id").and_then(Value::as_str) {
        Some(id) => !id.is_empty() && id.bytes().all(|c| c == b'0'),
        None => amount.pointer("/currency/symbol").and_then(Value::as_str) == Some("ROOT"),
    }
}

fn text<'v>(value: Option<&'v Value>, what: &str) -> Result<&'v str> {
    value.and_then(Value::as_str).ok_or_else(|| Error(format!("the answer has no {what}")))
}

fn block_of(value: Option<&Value>, timestamp: Option<&Value>) -> Result<Block> {
    let value = value.ok_or_else(|| Error("the answer has no block identifier".to_owned()))?;
    Ok(Block {
        index: number(value.get("index"), "block index")?,
        hash: text(value.get("hash"), "block hash")?.to_owned(),
        timestamp_ms: number(timestamp, "timestamp")?,
    })
}

impl<'a> Api<'a> {
    /// The API behind `transport` for the network named `network` (as `network.json` names it).
    pub fn new(transport: &'a dyn Transport, network: &str) -> Api<'a> {
        Api { transport, network: json!({ "blockchain": "iceroot", "network": network }), sleep: std::thread::sleep }
    }

    /// One call: the request is `fields` with the network identifier added. A retriable error
    /// (the 503 of a busy heavy read, a 429) is asked again after a growing wait.
    pub fn call(&self, route: &str, fields: Value) -> Result<Value> {
        let mut request = fields;
        if let Value::Object(map) = &mut request {
            map.insert("network_identifier".to_owned(), self.network.clone());
        }
        let body = request.to_string();
        let mut wait = Duration::from_secs(1);
        for attempt in 0..=RETRIES {
            let (status, reply) = match self.transport.post(route, &body) {
                Ok(answer) => answer,
                // Every call may be repeated: a transaction that arrived already is not taken twice.
                Err(error) if attempt >= RECONNECTS => return Err(error),
                Err(_) => {
                    (self.sleep)(wait);
                    wait = wait.saturating_mul(2);
                    continue;
                }
            };
            let answer: Value = serde_json::from_str(&reply)
                .map_err(|e| Error(format!("{route} answered {status} with no JSON ({e}): {reply:.200}")))?;
            if status == 200 {
                return Ok(answer);
            }
            let retriable =
                answer.get("retriable").and_then(Value::as_bool) == Some(true) || status == 503 || status == 429;
            if !retriable || attempt == RETRIES {
                let message = answer.get("message").and_then(Value::as_str).unwrap_or("error");
                let refusal = answer.pointer("/details/refusal").and_then(Value::as_str);
                return err(format!(
                    "{route} answered {status} {message}{}",
                    refusal.map(|r| format!(" ({r})")).unwrap_or_default()
                ));
            }
            let asked = answer.pointer("/details/retry_after_seconds").and_then(Value::as_u64);
            (self.sleep)(asked.map_or(wait, Duration::from_secs).min(Duration::from_secs(60)));
            wait = wait.saturating_mul(2);
        }
        err(format!("{route}: no answer"))
    }

    /// `/network/status`.
    pub fn status(&self) -> Result<Status> {
        let answer = self.call("/network/status", json!({}))?;
        Ok(Status {
            tip: block_of(answer.get("current_block_identifier"), answer.get("current_block_timestamp"))?,
            finalized_height: answer.pointer("/metadata/finalized_height").and_then(Value::as_u64),
            synced: answer.pointer("/sync_status/synced").and_then(Value::as_bool).unwrap_or(false),
            chain_id: answer.pointer("/metadata/chain_id").and_then(Value::as_u64),
        })
    }

    /// `/indexer/status`.
    pub fn indexer_status(&self) -> Result<IndexerStatus> {
        let answer = self.call("/indexer/status", json!({}))?;
        let relay = answer
            .get("relay")
            .and_then(|relay| Some((relay.get("tip_index")?.as_u64()?, relay.get("synced")?.as_bool()?)));
        Ok(IndexerStatus {
            state: text(answer.get("state"), "state")?.to_owned(),
            chain_id: number(answer.get("chain_id"), "chain id")?,
            genesis_hash: text(answer.get("genesis_hash"), "genesis hash")?.to_owned(),
            relay,
            indexed: number(answer.pointer("/indexed_block_identifier/index"), "indexed tip")?,
        })
    }

    /// The block at `index` (`/block`).
    pub fn block(&self, index: u64) -> Result<Block> {
        let answer = self.call("/block", json!({ "block_identifier": { "index": index } }))?;
        block_of(answer.pointer("/block/block_identifier"), answer.pointer("/block/timestamp"))
    }

    /// The account's nonces (`/account/details`) and liquid ROOT balance (`/account/balance`),
    /// from the relay.
    pub fn account(&self, address: &str) -> Result<Account> {
        let id = json!({ "account_identifier": { "address": address } });
        let details = self.call("/account/details", id.clone())?;
        let balance = self.call("/account/balance", id)?;
        let root =
            balance.get("balances").and_then(Value::as_array).into_iter().flatten().find(|amount| is_root(amount));
        Ok(Account {
            nonce: number(details.get("nonce"), "nonce")?,
            mempool_nonce: number(details.get("mempool_nonce"), "pool nonce")?,
            balance: match root {
                Some(amount) => units(amount.get("value"), "ROOT balance")?,
                None => 0,
            },
        })
    }

    /// How many balances the account holds: ROOT and each asset (`/account/balance` of the relay).
    /// The pool counts these for every account a transfer pays.
    pub fn balance_rows(&self, address: &str) -> Result<usize> {
        let answer = self.call("/account/balance", json!({ "account_identifier": { "address": address } }))?;
        match answer.get("balances").and_then(Value::as_array) {
            Some(balances) => Ok(balances.len()),
            None => err("the answer has no balances"),
        }
    }

    /// The intervals of `/validator/sharing` as of `at`, newest first, and with `voter` that
    /// voter's line of each interval.
    pub fn sharing(
        &self,
        validator: &str,
        voter: Option<&str>,
        at: &Block,
        limit: u64,
    ) -> Result<(Vec<Interval>, Vec<VoterLine>)> {
        let mut request = json!({
            "validator_identifier": { "name": validator },
            "block_identifier": at.identifier(),
            "limit": limit,
        });
        if let (Some(voter), Value::Object(map)) = (voter, &mut request) {
            map.insert("voter".to_owned(), Value::String(voter.to_owned()));
        }
        let answer = self.call("/validator/sharing", request)?;
        let mut intervals = Vec::new();
        let mut lines = Vec::new();
        for item in answer.get("intervals").and_then(Value::as_array).into_iter().flatten() {
            let state = match text(item.get("state"), "interval state")? {
                "settling" => State::Settling,
                "closed" => State::Closed,
                other => return err(format!("an interval has the unknown state {other:?}")),
            };
            let start_ms = number(item.get("start_ms"), "start_ms")?;
            intervals.push(Interval {
                start_ms,
                epoch_ms: start_ms
                    .saturating_sub(number(item.get("start_seconds"), "start_seconds")?.saturating_mul(1000)),
                end_ms: number(item.get("end_ms"), "end_ms")?,
                state,
                payout_address: text(item.pointer("/terms/payout_address"), "payout address")?.to_owned(),
                share_basis_points: small(item.pointer("/terms/share_basis_points"), "share")?,
                interval_days: small(item.pointer("/terms/interval_days"), "interval days")?,
                owed: units(item.get("owed"), "owed")?,
                expected: units(item.get("expected"), "expected")?,
                credited: units(item.get("credited"), "credited")?,
            });
            if let (Some(voter), Some(line)) = (voter, item.get("voter")) {
                lines.push(VoterLine {
                    voter: voter.to_owned(),
                    start_ms,
                    expected: units(line.get("expected"), "voter's expected")?,
                    credited: units(line.get("credited"), "voter's credited")?,
                });
            }
        }
        Ok((intervals, lines))
    }

    /// Every declaration of the validator (`/validator/terms`), in block order.
    pub fn terms(&self, validator: &str) -> Result<Vec<Terms>> {
        let mut out = Vec::new();
        let mut offset = 0;
        loop {
            let answer = self.call(
                "/validator/terms",
                json!({ "validator_identifier": { "name": validator }, "offset": offset, "limit": PAGE }),
            )?;
            let list = answer.get("terms").and_then(Value::as_array).cloned().unwrap_or_default();
            for item in &list {
                out.push(Terms {
                    payout_address: text(item.get("payout_address"), "payout address")?.to_owned(),
                    share_basis_points: u32::try_from(number(item.get("share_basis_points"), "share")?)
                        .map_err(fail("share"))?,
                    interval_days: small(item.get("interval_days"), "interval days")?,
                    effective_from_ms: number(item.get("effective_from_ms"), "effective_from_ms")?,
                });
            }
            match answer.get("next_offset").and_then(Value::as_u64) {
                Some(next) if !list.is_empty() => offset = next,
                _ => return Ok(out),
            }
        }
    }

    /// The closed intervals that ended in the 30 days before `at` and show a shortfall.
    pub fn closed_short(&self, validator: &str, at: &Block) -> Result<Vec<(u64, u128)>> {
        let answer = self.call(
            "/validator/sharing",
            json!({ "validator_identifier": { "name": validator }, "block_identifier": at.identifier(),
                    "window_days": 30, "limit": PAGE }),
        )?;
        let mut out = Vec::new();
        for item in answer.get("intervals").and_then(Value::as_array).into_iter().flatten() {
            let short = units(item.get("shortfall"), "shortfall")?;
            if item.get("state").and_then(Value::as_str) == Some("closed") && short > 0 {
                out.push((number(item.get("start_ms"), "start_ms")?, short));
            }
        }
        Ok(out)
    }

    /// The heights of the blocks `validator` produced from `from_ms` up to, not including, `to_ms`
    /// (`/search/blocks` of the indexer).
    pub fn produced(&self, validator: &str, from_ms: u64, to_ms: u64) -> Result<Vec<u64>> {
        let mut out = Vec::new();
        let mut offset = 0;
        loop {
            let answer = self.call(
                "/search/blocks",
                json!({ "validator_identifier": { "name": validator }, "min_time_ms": from_ms,
                        "max_time_ms": to_ms.saturating_sub(1), "offset": offset, "limit": PAGE }),
            )?;
            let blocks = answer.get("blocks").and_then(Value::as_array).cloned().unwrap_or_default();
            for block in &blocks {
                out.push(number(block.pointer("/block_identifier/index"), "block index")?);
            }
            match answer.get("next_offset").and_then(Value::as_u64) {
                Some(next) if !blocks.is_empty() => offset = next,
                _ => return Ok(out),
            }
        }
    }

    /// The producer and the producer's payout of the block at `index` (`/block`).
    pub fn produced_block(&self, index: u64) -> Result<Produced> {
        let answer = self.call("/block", json!({ "block_identifier": { "index": index } }))?;
        Ok(Produced {
            block: block_of(answer.pointer("/block/block_identifier"), answer.pointer("/block/timestamp"))?,
            producer: text(answer.pointer("/block/metadata/producer"), "producer")?.to_owned(),
            forger_payout: units(answer.pointer("/block/metadata/forger_payout"), "producer's payout")?,
        })
    }

    /// The transaction with which the account `address` used `nonce`: its id and block height.
    pub fn transaction_with_nonce(&self, address: &str, nonce: u64) -> Result<Option<(String, u64)>> {
        let mut offset = 0;
        loop {
            let answer = self.call(
                "/search/transactions",
                json!({ "account_identifier": { "address": address }, "offset": offset, "limit": PAGE }),
            )?;
            let list = answer.get("transactions").and_then(Value::as_array).cloned().unwrap_or_default();
            for item in &list {
                let metadata = item.pointer("/transaction/metadata");
                let sender = metadata.and_then(|m| m.get("sender")).and_then(Value::as_str);
                if sender != Some(address) || number(metadata.and_then(|m| m.get("nonce")), "nonce")? != nonce {
                    continue;
                }
                let id = text(item.pointer("/transaction/transaction_identifier/hash"), "transaction id")?.to_owned();
                return Ok(Some((id, number(item.pointer("/block_identifier/index"), "block index")?)));
            }
            match answer.get("next_offset").and_then(Value::as_u64) {
                Some(next) if !list.is_empty() => offset = next,
                _ => return Ok(None),
            }
        }
    }

    /// Every account that has ever cast a vote naming `validator`, up to `max_block`, with the time
    /// of the first of those votes in milliseconds since 1970 (`/search/votes` with
    /// `validator_identifier`, a key field, so not a heavy read).
    pub fn voters_ever(&self, validator: &str, max_block: u64) -> Result<BTreeMap<String, u64>> {
        let mut voters = BTreeMap::new();
        let mut offset = 0;
        loop {
            let answer = self.call(
                "/search/votes",
                json!({ "validator_identifier": { "name": validator }, "max_block": max_block,
                        "offset": offset, "limit": PAGE }),
            )?;
            let votes = answer.get("votes").and_then(Value::as_array).cloned().unwrap_or_default();
            for vote in &votes {
                let cast = number(vote.get("timestamp"), "vote time")?;
                let first = voters.entry(text(vote.get("voter"), "voter")?.to_owned()).or_insert(cast);
                *first = cast.min(*first);
            }
            match answer.get("next_offset").and_then(Value::as_u64) {
                Some(next) if !votes.is_empty() => offset = next,
                _ => return Ok(voters),
            }
        }
    }

    /// The accounts whose vote names `validator` now (`/validator/voters` of the relay).
    pub fn voters_now(&self, validator: &str) -> Result<BTreeSet<String>> {
        let mut out = BTreeSet::new();
        let mut offset = 0;
        loop {
            let answer = self.call(
                "/validator/voters",
                json!({ "validator_identifier": { "name": validator }, "offset": offset, "limit": PAGE }),
            )?;
            let voters = answer.get("voters").and_then(Value::as_array).cloned().unwrap_or_default();
            for voter in &voters {
                out.insert(text(voter.get("address"), "voter")?.to_owned());
            }
            match answer.get("next_offset").and_then(Value::as_u64) {
                Some(next) if !voters.is_empty() => offset = next,
                _ => return Ok(out),
            }
        }
    }

    /// The latest vote of `voter` up to `max_block`: whether it names `validator`, and when it
    /// was cast (milliseconds since 1970).
    pub fn latest_vote(&self, voter: &str, validator: &str, max_block: u64) -> Result<Option<(bool, u64)>> {
        let answer = self.call("/search/votes", json!({ "voter": voter, "max_block": max_block, "limit": 1 }))?;
        let Some(vote) = answer.get("votes").and_then(Value::as_array).and_then(|v| v.first()) else {
            return Ok(None);
        };
        let names = vote
            .get("votes")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .any(|entry| entry.get("validator").and_then(Value::as_str) == Some(validator));
        Ok(Some((names, number(vote.get("timestamp"), "vote time")?)))
    }

    /// Every registered validator (`/validator/list` of the relay): name, status, registration
    /// height, and whether this relay would refuse a vote for it as offline.
    pub fn validators(&self) -> Result<Vec<ValidatorEntry>> {
        let mut out = Vec::new();
        let mut offset = 0;
        loop {
            let answer = self.call("/validator/list", json!({ "offset": offset, "limit": PAGE }))?;
            let list = answer.get("validators").and_then(Value::as_array).cloned().unwrap_or_default();
            for v in &list {
                out.push(ValidatorEntry {
                    name: text(v.get("name"), "validator name")?.to_owned(),
                    address: text(v.get("address"), "validator address")?.to_owned(),
                    status: text(v.get("status"), "validator status")?.to_owned(),
                    registration_height: number(v.get("registration_height"), "registration height")?,
                    vote_offline: v.get("vote_offline").and_then(Value::as_bool),
                    terms: match v.get("terms") {
                        Some(terms) if !terms.is_null() => Some(StoredTerms {
                            share_basis_points: small(terms.get("share_basis_points"), "share")?,
                            interval_days: small(terms.get("interval_days"), "interval days")?,
                            payout_address: text(terms.get("payout_address"), "payout address")?.to_owned(),
                            change_height: number(terms.get("change_height"), "change height")?,
                        }),
                        _ => None,
                    },
                });
            }
            match answer.get("next_offset").and_then(Value::as_u64) {
                Some(next) if !list.is_empty() => offset = next,
                _ => return Ok(out),
            }
        }
    }

    /// The height of the block that holds the transaction `id`, if the indexer has it.
    pub fn find_transaction(&self, id: &str) -> Result<Option<u64>> {
        let answer =
            self.call("/search/transactions", json!({ "transaction_identifier": { "hash": id }, "limit": 1 }))?;
        let found = answer.get("transactions").and_then(Value::as_array).and_then(|t| t.first());
        match found {
            Some(entry) => Ok(Some(number(entry.pointer("/block_identifier/index"), "block index")?)),
            None => Ok(None),
        }
    }

    /// Whether the relay's pool holds the transaction `id`.
    pub fn in_pool(&self, id: &str) -> Result<bool> {
        match self.call("/mempool/transaction", json!({ "transaction_identifier": { "hash": id } })) {
            Ok(_) => Ok(true),
            Err(Error(text)) if text.contains("transaction_not_found") => Ok(false),
            Err(other) => Err(other),
        }
    }

    /// Submit signed transactions (at most [`SUBMIT_LIMIT`]) as bytes.
    pub fn submit(&self, transactions: &[Vec<u8>]) -> Result<Submitted> {
        if transactions.len() > SUBMIT_LIMIT {
            return err(format!("a submission holds at most {SUBMIT_LIMIT} transactions"));
        }
        let entries: Vec<Value> =
            transactions.iter().map(|bytes| json!({ "signed_transaction": hex::encode(bytes) })).collect();
        let mut request = json!({ "transactions": entries });
        if let Value::Object(map) = &mut request {
            map.insert("network_identifier".to_owned(), self.network.clone());
        }
        // The body is the same at 200 and at 422 (none accepted), so it is read here, not by
        // `call`, which treats 422 as an error.
        let (status, reply) = self.transport.post("/transaction/submit", &request.to_string())?;
        if status != 200 && status != 422 {
            return err(format!("/transaction/submit answered {status}: {reply:.300}"));
        }
        let answer: Value = serde_json::from_str(&reply).map_err(fail("the submission's answer"))?;
        let ids = |key: &str, inner: &str| -> Vec<String> {
            answer
                .get(key)
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|item| item.pointer(inner).and_then(Value::as_str).map(str::to_owned))
                .collect()
        };
        let invalid = answer
            .get("invalid")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|item| {
                let index = usize::try_from(item.get("index")?.as_u64()?).ok()?;
                let code = item
                    .pointer("/error/details/refusal")
                    .or_else(|| item.pointer("/error/message"))
                    .and_then(Value::as_str)
                    .unwrap_or("unknown");
                Some((index, code.to_owned()))
            })
            .collect();
        Ok(Submitted {
            accepted: ids("accepted", "/hash"),
            excess: ids("excess", "/transaction_identifier/hash"),
            invalid,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_asset_that_is_named_root_is_not_root() {
        let amount =
            |symbol: &str, id: &str| json!({ "currency": { "symbol": symbol, "metadata": { "asset_id": id } } });
        assert!(is_root(&amount("ROOT", &"0".repeat(64))));
        assert!(!is_root(&amount("ROOT", &"0a".repeat(32))));
        assert!(is_root(&json!({ "currency": { "symbol": "ROOT" } })));
    }
}
