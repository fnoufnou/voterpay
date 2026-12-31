//! Whole runs against an in-memory relay and indexer: the transfers are really signed and are
//! decoded again by the fake relay, and the fake indexer measures them by the rules of
//! `docs/spec/indexer.md` section 6.5 (receipt window, oldest interval first).

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use heartwood_crypto::transactions::Transaction;
use heartwood_crypto::transactions::types::Operation;
use heartwood_primitives::hex;
use serde_json::{Value, json};
use voterpay::Result;
use voterpay::api::{Api, Transport};
use voterpay::chain::{Chain, PayoutKey, signed_transfer, tx_rules};
use voterpay::config::Config;
use voterpay::journal::Journal;
use voterpay::mnemonic;
use voterpay::run::{Context, Level, Report, now_ms};

const W0: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon art";
const DAY: u64 = 86_400_000;
const HOUR: u64 = 3_600_000;
const ROOT: u128 = 1_000_000_000_000_000_000;
const TIP: u64 = 500_000;

#[derive(Clone)]
struct Tx {
    id: String,
    sender: String,
    nonce: u64,
    fee: u128,
    outputs: Vec<(String, u128)>,
    height: u64,
}

struct Interval {
    start: u64,
    payout: String,
    share: u32,
    /// Expected share by voter.
    voters: BTreeMap<String, u128>,
    /// The payouts of the validator's blocks.
    blocks: Vec<u128>,
}

struct Node {
    chain: Chain,
    zero_ms: u64,
    epoch: u64,
    days: u64,
    tip: u64,
    final_lag: u64,
    validator: String,
    intervals: Vec<Interval>,
    /// Declarations: block time, share, payout address.
    terms: Vec<(u64, u32, String)>,
    balances: BTreeMap<String, u128>,
    pool: Vec<Tx>,
    ledger: Vec<Tx>,
    /// Refuse transfers under this fee.
    fee_floor: u128,
    /// Refuse the transfer with this nonce with this code.
    refuse: Option<(u64, &'static str)>,
    /// How many assets other than ROOT an account holds. The pool counts them.
    assets: BTreeMap<String, usize>,
    /// The indexer claims that nothing was credited.
    forgetful: bool,
    /// The indexer's list of votes leaves this voter out.
    hidden: Option<String>,
    /// Voters that voted for the first time after the interval.
    late: Vec<String>,
    /// How many questions about one voter were answered, and after how many the indexer stops.
    asked: usize,
    stops_after: usize,
    /// Someone pays by hand from the same wallet, once this many voters were asked for.
    paid_by_hand_after: usize,
    submissions: usize,
    /// Every look at the status makes a block.
    mines_itself: bool,
}

impl Node {
    fn time(&self, height: u64) -> u64 {
        self.zero_ms + height * 8_000
    }
    fn block_id(height: u64) -> Value {
        json!({ "index": height, "hash": format!("{height:064x}") })
    }
    fn confirmed(&self, address: &str) -> u64 {
        self.ledger.iter().filter(|t| t.sender == address).map(|t| t.nonce).max().unwrap_or(0)
    }
    /// Whether the pool refuses a transfer for the balances of its accounts (`assets.md` section 13).
    fn too_heavy(&self, tx: &Tx) -> bool {
        let held = |address: &str| 1 + self.assets.get(address).copied().unwrap_or(0);
        let own = held(&tx.sender) * (1 + tx.outputs.iter().filter(|(to, _)| *to == tx.sender).count());
        let others: usize = tx.outputs.iter().filter(|(to, _)| *to != tx.sender).map(|(to, _)| held(to)).sum();
        own.min(2_048) + others > 4_096
    }
    /// A block that includes every transaction of the pool whose nonce is next.
    fn mine(&mut self) {
        self.tip += 1;
        self.pool.sort_by_key(|t| t.nonce);
        for mut tx in std::mem::take(&mut self.pool) {
            if tx.nonce != self.confirmed(&tx.sender) + 1 {
                continue;
            }
            tx.height = self.tip;
            let spent = tx.fee + tx.outputs.iter().map(|(_, v)| v).sum::<u128>();
            *self.balances.get_mut(&tx.sender).unwrap() -= spent;
            for (to, value) in &tx.outputs {
                *self.balances.entry(to.clone()).or_default() += value;
            }
            self.ledger.push(tx);
        }
    }
    fn end(&self, interval: &Interval) -> u64 {
        interval.start + self.days * DAY
    }
    /// The credits by interval and voter of the payments up to `height`.
    fn credits(&self, height: u64) -> BTreeMap<(u64, String), u128> {
        let mut out: BTreeMap<(u64, String), u128> = BTreeMap::new();
        for tx in self.ledger.iter().filter(|t| t.height <= height && !self.forgetful) {
            let at = self.time(tx.height);
            for (voter, amount) in &tx.outputs {
                let mut left = *amount;
                for i in &self.intervals {
                    let end = self.end(i);
                    if i.payout != tx.sender || !(end..end + self.days * DAY).contains(&at) {
                        continue;
                    }
                    let expected = i.voters.get(voter).copied().unwrap_or(0);
                    let credit = out.entry((i.start, voter.clone())).or_default();
                    let part = left.min(expected - *credit);
                    *credit += part;
                    left -= part;
                }
            }
        }
        out
    }
    fn produced(&self) -> Vec<(u64, u128)> {
        let mut out = Vec::new();
        for i in &self.intervals {
            for (n, payout) in i.blocks.iter().enumerate() {
                out.push(((i.start - self.zero_ms).div_ceil(8_000) + n as u64 * 53, *payout));
            }
        }
        out
    }
    fn page(request: &Value, key: &str, items: Vec<Value>) -> Value {
        let offset = request["offset"].as_u64().unwrap_or(0) as usize;
        let limit = request["limit"].as_u64().unwrap_or(100) as usize;
        let next = (offset + limit < items.len()).then_some(offset + limit);
        json!({ key: items.into_iter().skip(offset).take(limit).collect::<Vec<_>>(), "next_offset": next })
    }
    fn tx_row(tx: &Tx) -> Value {
        json!({ "block_identifier": Node::block_id(tx.height), "transaction": {
            "transaction_identifier": { "hash": tx.id },
            "metadata": { "sender": tx.sender, "nonce": tx.nonce.to_string() } } })
    }

    fn answer(&mut self, route: &str, q: &Value) -> (u16, Value) {
        let ok = |v: Value| (200, v);
        let address = q.pointer("/account_identifier/address").and_then(Value::as_str).unwrap_or("").to_owned();
        match route {
            "/network/status" if self.mines_itself => {
                self.mine();
                self.mines_itself = false;
                let answer = self.answer(route, q);
                self.mines_itself = true;
                answer
            }
            "/network/status" => ok(json!({
                "current_block_identifier": Node::block_id(self.tip), "current_block_timestamp": self.time(self.tip),
                "sync_status": { "synced": true },
                "metadata": { "finalized_height": self.tip - self.final_lag, "chain_id": self.chain.chain_id() } })),
            "/indexer/status" => ok(json!({ "state": "following", "chain_id": self.chain.chain_id(),
                "genesis_hash": self.chain.genesis_hash(), "indexed_block_identifier": Node::block_id(self.tip) })),
            "/block" => {
                let index = q["block_identifier"]["index"].as_u64().unwrap();
                let mine = self.produced().into_iter().find(|(h, _)| *h == index);
                ok(
                    json!({ "block": { "block_identifier": Node::block_id(index), "timestamp": self.time(index), "metadata": {
                    "producer": if mine.is_some() { self.validator.clone() } else { "tice1other".to_owned() },
                    "forger_payout": mine.map_or(ROOT, |m| m.1).to_string() } } }),
                )
            }
            "/account/details" => {
                let nonce = self.confirmed(&address);
                let pooled = self.pool.iter().filter(|t| t.sender == address).map(|t| t.nonce).max().unwrap_or(nonce);
                ok(json!({ "nonce": nonce.to_string(), "mempool_nonce": pooled.to_string() }))
            }
            "/account/balance" => {
                let mut list = vec![json!({ "value": self.balances.get(&address).copied().unwrap_or(0).to_string(),
                    "currency": { "symbol": "ROOT" } })];
                let assets = self.assets.get(&address).copied().unwrap_or(0);
                list.extend((0..assets).map(|n| json!({ "value": "1", "currency": { "symbol": format!("A{n}") } })));
                ok(json!({ "balances": list }))
            }
            "/validator/list" => {
                let latest = self.terms.last().map(|(at, share, payout)| {
                    json!({ "share_basis_points": share, "interval_days": self.days,
                    "payout_address": payout, "change_height": (at - self.zero_ms) / 8_000 })
                });
                ok(Node::page(
                    q,
                    "validators",
                    vec![json!({ "name": "myvalidator", "address": self.validator, "status": "active",
                    "registration_height": 1, "terms": latest })],
                ))
            }
            "/validator/terms" => {
                let rows = self
                    .terms
                    .iter()
                    .map(|(at, share, payout)| {
                        json!({ "payout_address": payout, "share_basis_points": share, "interval_days": self.days,
                    "effective_from_ms": voterpay::plan::effective_from_ms(self.epoch, *at, self.days as u32) })
                    })
                    .collect();
                ok(Node::page(q, "terms", rows))
            }
            "/validator/sharing" => {
                if q["voter"].is_string() {
                    if self.asked >= self.stops_after {
                        return (500, json!({ "message": "stopped", "retriable": false }));
                    }
                    self.asked += 1;
                }
                let height = q["block_identifier"]["index"].as_u64().unwrap();
                let (at, credits) = (self.time(height), self.credits(height));
                let mut rows = Vec::new();
                for i in self.intervals.iter().rev().filter(|i| self.end(i) <= at) {
                    let expected: u128 = i.voters.values().sum();
                    let credited: u128 = credits.iter().filter(|((s, _), _)| *s == i.start).map(|(_, v)| v).sum();
                    let credited = credited + if self.asked >= self.paid_by_hand_after { 5 } else { 0 };
                    let closed = self.end(i) + self.days * DAY <= at;
                    let mut row = json!({ "state": if closed { "closed" } else { "settling" }, "start_ms": i.start,
                        "start_seconds": (i.start - self.epoch) / 1000, "end_ms": self.end(i),
                        "terms": { "payout_address": i.payout, "share_basis_points": i.share, "interval_days": self.days },
                        "owed": expected.to_string(), "expected": expected.to_string(), "credited": credited.to_string(),
                        "shortfall": (expected - credited).to_string() });
                    if let Some(voter) = q["voter"].as_str() {
                        row["voter"] = json!({ "expected": i.voters.get(voter).copied().unwrap_or(0).to_string(),
                            "credited": credits.get(&(i.start, voter.to_owned())).copied().unwrap_or(0).to_string() });
                    }
                    rows.push(row);
                }
                ok(Node::page(q, "intervals", rows))
            }
            "/search/blocks" => {
                let (from, to) = (q["min_time_ms"].as_u64().unwrap(), q["max_time_ms"].as_u64().unwrap());
                let rows = self
                    .produced()
                    .iter()
                    .filter(|(h, _)| (from..=to).contains(&self.time(*h)))
                    .map(|(h, _)| json!({ "block_identifier": Node::block_id(*h) }))
                    .collect();
                ok(Node::page(q, "blocks", rows))
            }
            "/search/votes" => {
                let mut voters: Vec<&String> = self.intervals.iter().flat_map(|i| i.voters.keys()).collect();
                voters.sort();
                voters.dedup();
                voters.retain(|v| self.hidden.as_ref() != Some(*v));
                let rows = voters
                    .into_iter()
                    .filter(|v| q["voter"].as_str().is_none_or(|w| w == *v))
                    .map(|v| (v, self.epoch))
                    .chain(self.late.iter().map(|v| (v, self.time(self.tip))))
                    .map(|(v, at)| json!({ "voter": v, "timestamp": at, "votes": [{ "validator": "myvalidator" }] }))
                    .collect();
                ok(Node::page(q, "votes", rows))
            }
            "/validator/voters" => {
                let mut voters: Vec<&String> = self.intervals.iter().flat_map(|i| i.voters.keys()).collect();
                voters.sort();
                voters.dedup();
                ok(Node::page(q, "voters", voters.into_iter().map(|v| json!({ "address": v })).collect()))
            }
            "/search/transactions" => {
                let id = q.pointer("/transaction_identifier/hash").and_then(Value::as_str);
                let rows = self
                    .ledger
                    .iter()
                    .rev()
                    .filter(|t| {
                        id.map_or(t.sender == address || t.outputs.iter().any(|(a, _)| *a == address), |id| t.id == id)
                    })
                    .map(Node::tx_row)
                    .collect();
                ok(Node::page(q, "transactions", rows))
            }
            "/mempool/transaction" => {
                let id = q.pointer("/transaction_identifier/hash").and_then(Value::as_str).unwrap();
                if self.pool.iter().any(|t| t.id == id) {
                    ok(json!({}))
                } else {
                    (500, json!({ "message": "transaction_not_found", "retriable": false }))
                }
            }
            "/transaction/submit" => {
                self.submissions += 1;
                let mut invalid = Vec::new();
                for (index, item) in q["transactions"].as_array().unwrap().iter().enumerate() {
                    let bytes = hex::decode(item["signed_transaction"].as_str().unwrap()).unwrap();
                    let params = self.chain.params(u32::try_from(self.tip + 1).unwrap());
                    let tx = Transaction::<Operation>::decode(&bytes, &tx_rules(params))
                        .expect("a transaction the network reads");
                    let Operation::Transfer(transfer) = &tx.unsigned().operation else {
                        panic!("only transfers are sent")
                    };
                    let hrp = self.chain.hrp();
                    let text = |a| heartwood_primitives::Address::from_bytes(a).to_text(hrp);
                    let tx = Tx {
                        id: tx.id().to_hex(),
                        sender: text(tx.unsigned().sender),
                        nonce: tx.unsigned().nonce,
                        fee: tx.unsigned().fee,
                        outputs: transfer.lines.iter().map(|l| (text(l.recipient), l.amount)).collect(),
                        height: 0,
                    };
                    let next = self
                        .pool
                        .iter()
                        .filter(|t| t.sender == tx.sender)
                        .map(|t| t.nonce)
                        .max()
                        .unwrap_or(self.confirmed(&tx.sender))
                        + 1;
                    let code = if self.ledger.iter().any(|t| t.id == tx.id) {
                        "already_confirmed"
                    } else if self.pool.iter().any(|t| t.id == tx.id) {
                        "already_in_pool"
                    } else if tx.fee < self.fee_floor {
                        "fee_too_low"
                    } else if let Some((_, code)) = self.refuse.filter(|(nonce, _)| *nonce == tx.nonce) {
                        code
                    } else if self.too_heavy(&tx) {
                        "too_many_balance_rows"
                    } else if tx.nonce != next {
                        "bad_nonce"
                    } else {
                        self.pool.push(tx);
                        continue;
                    };
                    invalid.push(json!({ "index": index, "error": { "details": { "refusal": code } } }));
                }
                (
                    if invalid.is_empty() { 200 } else { 422 },
                    json!({ "accepted": [], "excess": [], "invalid": invalid }),
                )
            }
            other => (404, json!({ "message": format!("route_not_found {other}") })),
        }
    }
}

struct Wire(RefCell<Node>);

impl Transport for Wire {
    fn post(&self, route: &str, body: &str) -> Result<(u16, String)> {
        let (status, answer) = self.0.borrow_mut().answer(route, &serde_json::from_str(body).unwrap());
        Ok((status, answer.to_string()))
    }
}

struct World {
    wire: Wire,
    chain: Chain,
    config: Config,
    key: PayoutKey,
    our: String,
    /// The validator account, when it refills the payout account.
    refill: Option<PayoutKey>,
    dir: PathBuf,
}

fn load_chain() -> Chain {
    Chain::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("network/testnet")).unwrap()
}

fn account(chain: &Chain, index: u32) -> String {
    mnemonic::account(W0, index).1.to_text(chain.hrp())
}

fn voter(chain: &Chain, n: usize) -> String {
    let mut bytes = [7u8; 32];
    bytes[..8].copy_from_slice(&(n as u64).to_be_bytes());
    heartwood_primitives::Address::from_bytes(bytes).to_text(chain.hrp())
}

impl World {
    /// `count` voters and one interval of `days` days that ended `age` ms ago.
    fn new(name: &str, count: usize, days: u64, age: u64) -> World {
        let chain = load_chain();
        let key = PayoutKey::from_secret(mnemonic::account(W0, 1).0);
        let our = key.address.to_text(chain.hrp());
        let now = now_ms() / 1000 * 1000;
        let zero_ms = now - TIP * 8_000;
        let end = now - age;
        let epoch = end - 3 * days * DAY;
        let interval = |start: u64| Interval {
            start,
            payout: our.clone(),
            share: 5_000,
            voters: (0..count).map(|n| (voter(&chain, n), ROOT / 1000 + n as u128)).collect(),
            blocks: Vec::new(),
        };
        let mut intervals = vec![interval(end - days * DAY)];
        for i in &mut intervals {
            // 203 blocks a day, whose declared half is exactly what the voters are owed.
            let owed: u128 = i.voters.values().sum();
            let blocks = 203 * days as u128;
            i.blocks = vec![owed * 2 / blocks; blocks as usize];
            i.blocks[0] += owed * 2 - i.blocks.iter().sum::<u128>();
        }
        let dir = std::env::temp_dir().join(format!("voterpay-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let config = Config::parse(
            &json!({ "validator": "myvalidator", "relay": "127.0.0.1:1", "indexer": "127.0.0.1:2",
            "crypto_dir": "/none", "key_file": "/none", "passphrase_file": "/none", "state_dir": dir.to_str().unwrap(),
            "confirm_timeout_seconds": 0, "runway_intervals": 0 })
            .to_string(),
        )
        .unwrap();
        let node = Node {
            chain: load_chain(),
            zero_ms,
            epoch,
            days,
            tip: TIP,
            final_lag: 0,
            validator: account(&chain, 0),
            intervals,
            terms: vec![(epoch - 2 * DAY, 5_000, our.clone())],
            balances: BTreeMap::from([(our.clone(), 1_000 * ROOT)]),
            pool: Vec::new(),
            ledger: Vec::new(),
            fee_floor: 0,
            refuse: None,
            assets: BTreeMap::new(),
            forgetful: false,
            hidden: None,
            late: Vec::new(),
            asked: 0,
            stops_after: usize::MAX,
            paid_by_hand_after: usize::MAX,
            submissions: 0,
            mines_itself: false,
        };
        World { wire: Wire(RefCell::new(node)), chain, config, key, our, refill: None, dir }
    }
    fn api(&self) -> Api<'_> {
        let mut api = Api::new(&self.wire, &self.chain.name);
        api.sleep = |_: Duration| {};
        api
    }
    fn act(&self, f: impl FnOnce(&Context<'_>, &Journal, &mut Report) -> Result<()>) -> Report {
        let ctx = Context {
            config: &self.config,
            chain: &self.chain,
            relay: self.api(),
            indexer: self.api(),
            refill: self.refill.as_ref(),
        };
        let mut report = Report::default();
        let journal = Journal::open(&self.config.state_dir).unwrap();
        if let Err(error) = f(&ctx, &journal, &mut report) {
            report.add(Level::Critical, error.0);
        }
        report
    }
    fn run(&self) -> Report {
        self.act(|ctx, journal, report| ctx.run(journal, &self.key, report))
    }
    fn mine(&self) {
        self.wire.0.borrow_mut().mine();
    }
    fn pending(&self) -> bool {
        self.dir.join("pending.json").exists()
    }
    /// What each voter holds, against what it was owed over all intervals.
    fn assert_paid_once(&self) {
        let node = self.wire.0.borrow();
        let mut owed: BTreeMap<&String, u128> = BTreeMap::new();
        for (voter, amount) in node.intervals.iter().flat_map(|i| &i.voters) {
            *owed.entry(voter).or_default() += amount;
        }
        for (voter, amount) in owed {
            assert_eq!(node.balances.get(voter).copied().unwrap_or(0), amount, "{voter}");
        }
    }
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[track_caller]
fn has(report: &Report, level: Level, text: &str) {
    assert!(
        report.findings().iter().any(|(l, t)| *l == level && t.contains(text)),
        "no {level:?} {text:?} in {:?}",
        report.findings()
    );
}

#[test]
fn six_hundred_voters_are_paid_exactly_once_in_three_transfers() {
    let w = World::new("many", 600, 1, 2 * HOUR);
    let first = w.run();
    assert_eq!(first.level(), Level::Ok, "{:?}", first.findings());
    assert!(w.pending());
    w.mine();
    has(&w.run(), Level::Ok, "batch of 3 paid and final");
    assert!(!w.pending());
    assert_eq!(w.run().level(), Level::Ok);
    w.assert_paid_once();
    let sizes: Vec<usize> = w.wire.0.borrow().ledger.iter().map(|t| t.outputs.len()).collect();
    assert_eq!(sizes, [256, 256, 88]);
}

#[test]
fn a_weekly_interval_is_paid() {
    let w = World::new("weekly", 3, 7, 2 * HOUR);
    w.run();
    w.mine();
    assert_eq!(w.run().level(), Level::Ok);
    w.assert_paid_once();
}

#[test]
fn a_block_that_is_not_final_keeps_the_batch_open() {
    let w = World::new("final", 3, 1, 2 * HOUR);
    w.run();
    w.wire.0.borrow_mut().final_lag = 2;
    w.mine();
    has(&w.run(), Level::Ok, "1 of 1 transactions not yet in a final block");
    w.mine();
    w.mine();
    has(&w.run(), Level::Ok, "paid and final");
    w.assert_paid_once();
}

#[test]
fn a_dropped_pool_is_filled_again_with_the_same_transfers() {
    let w = World::new("dropped", 300, 1, 2 * HOUR);
    w.run();
    let before: Vec<String> = w.wire.0.borrow().pool.iter().map(|t| t.id.clone()).collect();
    w.wire.0.borrow_mut().pool.clear();
    w.run();
    let after: Vec<String> = w.wire.0.borrow().pool.iter().map(|t| t.id.clone()).collect();
    assert_eq!(before, after);
    w.mine();
    w.run();
    w.assert_paid_once();
}

#[test]
fn a_half_paid_batch_is_signed_again_and_completed() {
    // The first transfer is in the chain, the second is refused for good: the case that had no way out.
    let w = World::new("resign", 300, 1, 2 * HOUR);
    w.wire.0.borrow_mut().refuse = Some((2, "fee_too_low"));
    has(&w.run(), Level::Critical, "signs it again at the present fee");
    w.mine();
    has(&w.run(), Level::Critical, "nonce 2: fee_too_low");
    has(&w.act(|ctx, j, r| ctx.abandon(j, &w.our, r)), Level::Critical, "can still be included");
    w.wire.0.borrow_mut().refuse = None;
    // Signing again under the same fee gives the same transfer; at a higher fee a new id.
    let mut dearer = w.config.clone();
    dearer.fee_percent = 150;
    let old_id = std::fs::read_to_string(w.dir.join("pending.json")).unwrap();
    let ctx = Context { config: &dearer, chain: &w.chain, relay: w.api(), indexer: w.api(), refill: None };
    let mut report = Report::default();
    ctx.resign(&Journal::open(&w.dir).unwrap(), &w.key, &mut report).unwrap();
    has(&report, Level::Ok, "signed again with nonce(s) [2]");
    assert_ne!(old_id, std::fs::read_to_string(w.dir.join("pending.json")).unwrap());
    w.mine();
    has(&w.run(), Level::Ok, "batch of 2 paid and final");
    assert_eq!(w.run().level(), Level::Ok);
    w.assert_paid_once();
}

#[test]
fn a_rise_of_the_fee_floor_is_repaired_by_the_next_run() {
    let mut w = World::new("fees", 300, 1, 2 * HOUR);
    let paid = w.run();
    assert_eq!(paid.level(), Level::Ok);
    // The transfers fall out of the pool and the floor rises above their fee. A higher
    // fee_percent stands for the new milestones of an updated release.
    let fee = {
        let mut node = w.wire.0.borrow_mut();
        let fee = node.pool.iter().map(|t| t.fee).max().unwrap();
        node.pool.clear();
        node.fee_floor = fee + 1;
        fee
    };
    has(&w.run(), Level::Critical, "fee_too_low");
    w.config.fee_percent = 1_000;
    let repaired = w.run();
    has(&repaired, Level::Ok, "signed again with nonce(s) [1, 2]");
    assert_eq!(repaired.level(), Level::Ok, "{:?}", repaired.findings());
    assert!(w.wire.0.borrow().pool.iter().all(|t| t.fee > fee));
    w.mine();
    has(&w.run(), Level::Ok, "batch of 2 paid and final");
    w.assert_paid_once();
}

#[test]
fn a_voter_that_is_not_found_is_reported_and_the_others_are_paid() {
    let w = World::new("hidden", 5, 1, 2 * HOUR);
    w.wire.0.borrow_mut().hidden = Some(voter(&w.chain, 2));
    has(&w.run(), Level::Critical, "does not show. All other voters are paid");
    w.mine();
    has(&w.run(), Level::Critical, "does not show");
    assert_eq!(w.wire.0.borrow().ledger[0].outputs.len(), 4);
    // The indexer is repaired: only the missing voter is paid.
    w.wire.0.borrow_mut().hidden = None;
    w.run();
    w.mine();
    assert_eq!(w.run().level(), Level::Ok);
    assert_eq!(w.wire.0.borrow().ledger[1].outputs.len(), 1);
    w.assert_paid_once();
}

#[test]
fn an_interrupted_reading_goes_on_where_it_was() {
    let w = World::new("interrupted", 250, 1, 2 * HOUR);
    w.wire.0.borrow_mut().stops_after = 180;
    has(&w.run(), Level::Critical, "stopped");
    assert!(!w.pending(), "nothing is paid from half a reading");
    // The last line was cut off when the machine stopped: that voter is asked again.
    let file = w.dir.join("reading.jsonl");
    let text = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, &text[..text.len() - 9]).unwrap();
    w.wire.0.borrow_mut().stops_after = usize::MAX;
    w.run();
    assert_eq!(w.wire.0.borrow().asked, 180 + 71);
    w.mine();
    assert_eq!(w.run().level(), Level::Ok);
    w.assert_paid_once();
}

#[test]
fn a_kept_figure_that_is_wrong_pays_nobody_and_is_read_again() {
    let w = World::new("wrong", 5, 1, 2 * HOUR);
    w.wire.0.borrow_mut().stops_after = 3;
    w.run();
    let file = w.dir.join("reading.jsonl");
    let text = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, text.replace("\"1000000000000000\"", "\"9000000000000000\"")).unwrap();
    assert_ne!(std::fs::read_to_string(&file).unwrap(), text);
    w.wire.0.borrow_mut().stops_after = usize::MAX;
    assert_eq!(w.run().level(), Level::Critical);
    assert!(!w.pending());
    w.run();
    w.mine();
    assert_eq!(w.run().level(), Level::Ok);
    w.assert_paid_once();
}

#[test]
fn a_payment_by_hand_during_the_reading_stops_this_run() {
    let w = World::new("byhand", 5, 1, 2 * HOUR);
    w.wire.0.borrow_mut().paid_by_hand_after = 4;
    has(&w.run(), Level::Warn, "changed while they were read");
    assert!(!w.pending());
    w.wire.0.borrow_mut().paid_by_hand_after = usize::MAX;
    w.run();
    w.mine();
    assert_eq!(w.run().level(), Level::Ok);
    w.assert_paid_once();
}

#[test]
fn voters_that_came_after_the_interval_are_not_asked_for() {
    let w = World::new("late", 5, 1, 2 * HOUR);
    let late = (1000..1300).map(|n| voter(&w.chain, n)).collect();
    w.wire.0.borrow_mut().late = late;
    w.run();
    assert_eq!(w.wire.0.borrow().asked, 5);
    w.mine();
    assert_eq!(w.run().level(), Level::Ok);
    w.assert_paid_once();
}

#[test]
fn the_first_signing_counts_when_it_is_included_after_all() {
    let w = World::new("former", 3, 1, 2 * HOUR);
    w.run();
    // The transfer sits in another node's pool while this relay lost it.
    let first = std::mem::take(&mut w.wire.0.borrow_mut().pool);
    let mut dearer = w.config.clone();
    dearer.fee_percent = 150;
    let ctx = Context { config: &dearer, chain: &w.chain, relay: w.api(), indexer: w.api(), refill: None };
    ctx.resign(&Journal::open(&w.dir).unwrap(), &w.key, &mut Report::default()).unwrap();
    assert_ne!(w.wire.0.borrow().pool[0].id, first[0].id);
    w.wire.0.borrow_mut().pool = first;
    w.mine();
    has(&w.run(), Level::Ok, "paid and final");
    assert_eq!(w.run().level(), Level::Ok);
    w.assert_paid_once();
}

#[test]
fn a_nonce_used_by_another_transaction_is_abandoned_and_paid_in_a_new_batch() {
    let w = World::new("foreign", 300, 1, 2 * HOUR);
    w.run();
    // Another program pays with the same key: the nonce 2 is gone.
    let to = w.chain.address(&account(&w.chain, 5)).unwrap();
    let foreign = signed_transfer(&w.chain, TIP as u32, &w.key, 2, &[(to, 7)], "", 100).unwrap();
    {
        let mut node = w.wire.0.borrow_mut();
        node.pool.retain(|t| t.nonce == 1);
        node.pool.push(Tx {
            id: foreign.id,
            sender: w.our.clone(),
            nonce: 2,
            fee: foreign.fee,
            outputs: vec![(account(&w.chain, 5), 7)],
            height: 0,
        });
        node.mine();
    }
    let report = w.run();
    has(&report, Level::Critical, "which this tool did not make");
    has(&w.act(|ctx, j, r| ctx.abandon(j, &w.our, r)), Level::Warn, "was closed");
    w.run();
    w.mine();
    assert_eq!(w.run().level(), Level::Ok);
    w.assert_paid_once();
}

#[test]
fn an_indexer_that_claims_too_much_is_not_paid() {
    let w = World::new("inflated", 3, 1, 2 * HOUR);
    *w.wire.0.borrow_mut().intervals[0].voters.get_mut(&voter(&w.chain, 1)).unwrap() += 1;
    has(&w.run(), Level::Critical, "nothing is paid. Check the indexer");
    assert_eq!(w.wire.0.borrow().submissions, 0);
}

#[test]
fn an_indexer_that_forgets_the_payments_is_not_paid_twice() {
    let w = World::new("forgetful", 3, 1, 2 * HOUR);
    w.run();
    w.mine();
    w.wire.0.borrow_mut().forgetful = true;
    has(&w.run(), Level::Critical, "paid before");
    assert_eq!(w.wire.0.borrow().ledger.len(), 1);
    assert!(w.wire.0.borrow().pool.is_empty());
}

#[test]
fn terms_that_differ_from_the_relays_and_a_batch_above_the_maximum_are_not_paid() {
    let mut w = World::new("terms", 3, 1, 2 * HOUR);
    w.wire.0.borrow_mut().terms[0].1 = 4_000;
    has(&w.run(), Level::Critical, "not those of the relay");
    w.wire.0.borrow_mut().terms[0].1 = 5_000;
    w.config.max_batch = Some(1);
    has(&w.run(), Level::Critical, "above max_batch");
    assert_eq!(w.wire.0.borrow().submissions, 0);
}

#[test]
fn a_wrong_payout_address_is_reported_before_the_first_payment_day() {
    let mut w = World::new("address", 3, 1, 2 * HOUR);
    let other = account(&w.chain, 0);
    let now = now_ms();
    w.wire.0.borrow_mut().terms.push((now - HOUR, 5_000, other.clone()));
    has(
        &w.act(|ctx, _, r| {
            let at = ctx.health(r)?;
            ctx.check(&w.our, &at, None, r)
        }),
        Level::Critical,
        "Send a new SHARE_DECLARE",
    );
    w.config.other_payout_addresses.push(other);
    let quiet = w.act(|ctx, _, r| {
        let at = ctx.health(r)?;
        ctx.check(&w.our, &at, None, r)
    });
    assert_eq!(quiet.level(), Level::Ok, "{:?}", quiet.findings());
    w.wire.0.borrow_mut().terms.clear();
    has(
        &w.act(|ctx, _, r| {
            let at = ctx.health(r)?;
            ctx.check(&w.our, &at, None, r)
        }),
        Level::Warn,
        "has not declared",
    );
}

#[test]
fn a_final_shortfall_alarms_until_it_is_acknowledged() {
    // The interval ended 25 hours ago, so its window is over.
    let w = World::new("closed", 3, 1, 25 * HOUR);
    has(&w.run(), Level::Critical, "was not paid in full");
    w.act(|ctx, j, r| {
        let at = ctx.health(r)?;
        ctx.acknowledge(j, &at, r)
    });
    assert_eq!(w.run().level(), Level::Ok);
    // A larger shortfall is news again.
    *w.wire.0.borrow_mut().intervals[0].voters.get_mut(&voter(&w.chain, 1)).unwrap() += 1;
    has(&w.run(), Level::Critical, "was not paid in full");
}

#[test]
fn amounts_under_the_minimum_raise_no_alarm() {
    let mut w = World::new("minimum", 3, 1, 23 * HOUR);
    w.config.min_payout = ROOT / 1000 + 1;
    w.run();
    w.mine();
    has(&w.run(), Level::Ok, "under min_payout");
    // Two hours later the window is over.
    w.wire.0.borrow_mut().tip += 2 * 450;
    let after = w.run();
    assert_eq!(after.level(), Level::Ok, "{:?}", after.findings());
}

#[test]
fn a_short_balance_pays_nobody() {
    let w = World::new("balance", 3, 1, 2 * HOUR);
    w.wire.0.borrow_mut().balances.insert(w.our.clone(), 5);
    has(&w.run(), Level::Critical, "Top it up");
    assert_eq!(w.wire.0.borrow().submissions, 0);
    assert!(!w.pending());
}

#[test]
fn in_a_shared_wallet_the_owners_own_transaction_needs_no_help() {
    let mut w = World::new("shared", 300, 1, 2 * HOUR);
    w.config.shared_wallet = true;
    let own = |nonce: u64| {
        let to = w.chain.address(&account(&w.chain, 5)).unwrap();
        let signed = signed_transfer(&w.chain, TIP as u32, &w.key, nonce, &[(to, 7)], "", 100).unwrap();
        Tx {
            id: signed.id,
            sender: w.our.clone(),
            nonce,
            fee: signed.fee,
            outputs: vec![(account(&w.chain, 5), 7)],
            height: 0,
        }
    };
    // A transaction that is on its way is waited for.
    w.wire.0.borrow_mut().pool.push(own(1));
    let waiting = w.run();
    has(&waiting, Level::Ok, "is on its way");
    assert_eq!((waiting.level(), w.wire.0.borrow().submissions), (Level::Ok, 0));
    w.mine();
    // One that takes the place of a transfer is made good, and nobody is paid twice.
    w.run();
    {
        let mut node = w.wire.0.borrow_mut();
        node.pool.retain(|t| t.nonce == 2);
        node.pool.push(own(3));
        node.mine();
    }
    let report = w.run();
    has(&report, Level::Ok, "that part is paid again");
    assert_eq!(report.level(), Level::Ok);
    w.mine();
    assert_eq!(w.run().level(), Level::Ok);
    w.assert_paid_once();
}

#[test]
fn a_validator_that_votes_for_itself_is_told_and_gets_no_deadline_alarm() {
    let w = World::new("selfvote", 3, 1, 20 * HOUR);
    {
        let mut node = w.wire.0.borrow_mut();
        let share = node.intervals[0].voters.remove(&voter(&w.chain, 1)).unwrap();
        node.intervals[0].voters.insert(w.our.clone(), share);
    }
    w.run();
    w.mine();
    let report = w.run();
    has(&report, Level::Warn, "Vote from another wallet");
    assert_eq!(report.level(), Level::Warn);
}

/// A validator that pays from its own wallet and has a vault, with blocks in the running interval.
fn with_vault(name: &str) -> (World, String) {
    let mut w = World::new(name, 300, 1, 2 * HOUR);
    let vault = account(&w.chain, 9);
    w.config.shared_wallet = true;
    w.config.vault_address = Some(vault.clone());
    w.config.vault_keep = ROOT;
    w.config.runway_intervals = 1_000_000;
    let mut node = w.wire.0.borrow_mut();
    let start = node.intervals[0].start + DAY;
    node.intervals.push(Interval {
        start,
        payout: w.our.clone(),
        share: 5_000,
        voters: BTreeMap::new(),
        blocks: vec![2 * ROOT; 10],
    });
    drop(node);
    (w, vault)
}

#[test]
fn the_vault_gets_what_is_left_after_the_voters_and_once_a_day() {
    let (w, vault) = with_vault("vault");
    let held = |a: &String| w.wire.0.borrow().balances.get(a).copied().unwrap_or(0);
    w.run();
    w.mine();
    assert_eq!(held(&vault), 0, "the voters come first");
    has(&w.run(), Level::Ok, "to your vault");
    w.mine();
    // Half of the ten blocks of 2 ROOT is the voters', and 1 ROOT always stays.
    assert_eq!(held(&w.our), 11 * ROOT);
    assert!(held(&vault) > 980 * ROOT);
    let before = w.wire.0.borrow().submissions;
    *w.wire.0.borrow_mut().balances.get_mut(&w.our).unwrap() += 50 * ROOT;
    assert_eq!(w.run().level(), Level::Ok);
    assert_eq!(w.wire.0.borrow().submissions, before, "once a day");
    w.assert_paid_once();
}

#[test]
fn nothing_goes_to_the_vault_while_a_voter_waits_for_money() {
    let (w, vault) = with_vault("vault-waits");
    w.wire.0.borrow_mut().hidden = Some(voter(&w.chain, 1));
    for _ in 0..3 {
        w.run();
        w.mine();
    }
    has(&w.run(), Level::Ok, "nothing goes to the vault");
    assert_eq!(w.wire.0.borrow().balances.get(&vault), None);
}

#[test]
fn a_wallet_that_was_emptied_pays_as_soon_as_there_is_enough() {
    let (w, _) = with_vault("emptied");
    w.wire.0.borrow_mut().balances.insert(w.our.clone(), ROOT / 10);
    has(&w.run(), Level::Critical, "Top it up; the next run pays");
    assert_eq!(w.wire.0.borrow().submissions, 0);
    w.wire.0.borrow_mut().balances.insert(w.our.clone(), 100 * ROOT);
    w.run();
    w.mine();
    assert_eq!(w.run().level(), Level::Ok);
    w.assert_paid_once();
}

#[test]
fn a_new_machine_without_history_pays_only_what_is_still_owed() {
    let w = World::new("rebuilt", 300, 1, 2 * HOUR);
    w.run();
    // The second transfer never made it, and then the machine is gone.
    w.wire.0.borrow_mut().pool.retain(|t| t.nonce == 1);
    w.mine();
    std::fs::remove_dir_all(&w.dir).unwrap();
    w.run();
    w.mine();
    assert_eq!(w.run().level(), Level::Ok);
    w.assert_paid_once();
}

/// A validator whose wallet refills an almost empty payout wallet.
fn with_refill(name: &str, held: u128) -> (World, String) {
    let mut w = World::new(name, 300, 1, 2 * HOUR);
    let source = account(&w.chain, 0);
    w.refill = Some(PayoutKey::from_secret(mnemonic::account(W0, 0).0));
    w.config.reserve = ROOT;
    let mut node = w.wire.0.borrow_mut();
    node.balances.insert(w.our.clone(), 0);
    node.balances.insert(source.clone(), held);
    drop(node);
    (w, source)
}

#[test]
fn the_validator_wallet_refills_the_payout_wallet_with_what_is_short() {
    let (w, source) = with_refill("refill", 100 * ROOT);
    let held = |a: &String| w.wire.0.borrow().balances.get(a).copied().unwrap_or(0);
    let first = w.run();
    has(&first, Level::Ok, "refilled the payout wallet");
    has(&first, Level::Ok, "the refill is not final yet");
    assert_eq!(first.level(), Level::Ok);
    // While it is on its way, no second one is sent.
    has(&w.run(), Level::Ok, "is on its way");
    assert_eq!(w.wire.0.borrow().pool.len(), 1);
    w.mine();
    w.run();
    w.mine();
    assert_eq!(w.run().level(), Level::Ok);
    w.assert_paid_once();
    assert_eq!(held(&w.our), ROOT, "exactly what was short, and the reserve stays");
    let node = w.wire.0.borrow();
    let from_validator: Vec<&Tx> = node.ledger.iter().filter(|t| t.sender == source).collect();
    assert_eq!(from_validator.len(), 1);
    assert!(from_validator[0].outputs.iter().all(|(to, _)| *to == w.our), "no voter is paid by the validator wallet");
}

#[test]
fn a_refill_that_was_dropped_is_sent_again_with_the_same_nonce() {
    let (w, source) = with_refill("refill-dropped", 100 * ROOT);
    w.run();
    w.wire.0.borrow_mut().pool.clear();
    has(&w.run(), Level::Ok, "refilled the payout wallet");
    assert_eq!(w.wire.0.borrow().pool.iter().map(|t| t.nonce).collect::<Vec<_>>(), [1]);
    w.mine();
    w.run();
    w.mine();
    w.run();
    w.assert_paid_once();
    assert_eq!(w.wire.0.borrow().ledger.iter().filter(|t| t.sender == source).count(), 1);
}

#[test]
fn a_validator_wallet_that_holds_too_little_refills_nothing() {
    let (w, source) = with_refill("refill-short", ROOT / 10);
    has(&w.run(), Level::Critical, "Nobody is paid yet");
    assert_eq!(w.wire.0.borrow().submissions, 0);
    w.wire.0.borrow_mut().balances.insert(source, 100 * ROOT);
    for _ in 0..3 {
        w.run();
        w.mine();
    }
    assert_eq!(w.run().level(), Level::Ok);
    w.assert_paid_once();
}

#[test]
fn an_indexer_that_claims_too_much_gets_no_refill_either() {
    let (w, _) = with_refill("refill-verify", 100 * ROOT);
    w.wire.0.borrow_mut().intervals[0].blocks.truncate(100);
    has(&w.run(), Level::Critical, "nothing is paid");
    assert_eq!(w.wire.0.borrow().submissions, 0);
}

#[test]
fn with_a_refill_the_vault_gets_what_is_left_in_the_validator_wallet() {
    let (mut w, vault) = with_vault("refill-vault");
    let source = account(&w.chain, 0);
    w.config.shared_wallet = false;
    w.refill = Some(PayoutKey::from_secret(mnemonic::account(W0, 0).0));
    {
        let mut node = w.wire.0.borrow_mut();
        node.balances.insert(w.our.clone(), 0);
        node.balances.insert(source.clone(), 100 * ROOT);
    }
    for _ in 0..4 {
        w.run();
        w.mine();
    }
    w.assert_paid_once();
    let node = w.wire.0.borrow();
    // Half of the ten blocks of 2 ROOT is the voters', and 1 ROOT always stays.
    assert_eq!(node.balances[&source], 11 * ROOT);
    assert!(node.balances[&vault] > 80 * ROOT);
    assert!(node.ledger.iter().all(|t| t.sender != w.our || t.outputs.iter().all(|(to, _)| *to != vault)));
}

#[test]
fn one_run_refills_and_pays_when_the_network_is_quick() {
    let (mut w, _) = with_refill("refill-one-run", 100 * ROOT);
    w.config.confirm_timeout_seconds = 30;
    w.wire.0.borrow_mut().mines_itself = true;
    let report = w.run();
    has(&report, Level::Ok, "refilled the payout wallet");
    has(&report, Level::Ok, "paid and final");
    assert_eq!(report.level(), Level::Ok);
    w.assert_paid_once();
}

/// Every voter gets `assets` assets.
fn spam(w: &World, assets: usize) {
    let mut node = w.wire.0.borrow_mut();
    let voters: Vec<String> = node.intervals[0].voters.keys().cloned().collect();
    node.assets.extend(voters.into_iter().map(|v| (v, assets)));
}

/// Hourly runs, with a block after each, until no batch is in flight. Returns the last report.
fn settle(w: &World) -> Report {
    for _ in 0..12 {
        let report = w.run();
        w.mine();
        if !w.pending() {
            return report;
        }
    }
    panic!("the batch is stuck")
}

#[test]
fn a_voter_with_too_many_assets_does_not_hold_up_the_others() {
    let w = World::new("heavy", 600, 1, 2 * HOUR);
    let (heavy, owed) = {
        let mut node = w.wire.0.borrow_mut();
        let first = node.intervals[0].voters.iter().next().map(|(v, a)| (v.clone(), *a)).unwrap();
        node.assets.insert(first.0.clone(), 5_000);
        first
    };
    has(&w.run(), Level::Warn, "holds too many assets");
    w.mine();
    let report = settle(&w);
    has(&report, Level::Ok, "paid and final");
    assert_eq!(report.level(), Level::Warn, "{:?}", report.findings());
    {
        let node = w.wire.0.borrow();
        assert_eq!(node.ledger.iter().map(|t| t.outputs.len()).sum::<usize>(), 599);
        assert_eq!(node.balances.get(&heavy), None);
    }
    // It gets its part as soon as it holds fewer.
    w.wire.0.borrow_mut().assets.clear();
    w.run();
    w.mine();
    assert_eq!(w.run().level(), Level::Ok);
    assert_eq!(w.wire.0.borrow().balances.get(&heavy), Some(&owed));
    w.assert_paid_once();
}

#[test]
fn assets_sent_to_every_voter_only_make_the_transfers_smaller() {
    let w = World::new("spam", 600, 1, 2 * HOUR);
    spam(&w, 16);
    assert_eq!(w.run().level(), Level::Ok);
    w.mine();
    assert_eq!(w.run().level(), Level::Ok);
    w.assert_paid_once();
    assert_eq!(w.wire.0.borrow().ledger.len(), 5);
}

#[test]
fn assets_that_arrive_after_the_signing_make_the_batch_smaller() {
    let w = World::new("spamlate", 600, 1, 2 * HOUR);
    w.run();
    w.wire.0.borrow_mut().pool.clear();
    spam(&w, 40);
    let report = w.run();
    has(&report, Level::Ok, "made the batch smaller");
    assert_eq!(report.level(), Level::Ok, "{:?}", report.findings());
    w.mine();
    settle(&w);
    assert_eq!(w.run().level(), Level::Ok);
    w.assert_paid_once();
}

#[test]
fn the_large_transfer_counts_when_it_is_included_after_all() {
    // Another node still held the first signing, and its block takes it: nobody is paid twice.
    let w = World::new("spamold", 300, 1, 2 * HOUR);
    w.run();
    let old = std::mem::take(&mut w.wire.0.borrow_mut().pool);
    spam(&w, 40);
    has(&w.run(), Level::Ok, "made the batch smaller");
    w.wire.0.borrow_mut().pool = old;
    w.mine();
    settle(&w);
    assert_eq!(w.run().level(), Level::Ok);
    w.assert_paid_once();
}

#[test]
fn a_transfer_with_nobody_left_in_it_makes_way_for_the_rest() {
    let mut w = World::new("filler", 4, 1, 2 * HOUR);
    w.config.max_outputs = 1;
    w.run();
    let heavy = {
        let mut node = w.wire.0.borrow_mut();
        let to = node.pool[0].outputs[0].0.clone();
        node.pool.clear();
        node.assets.insert(to.clone(), 5_000);
        to
    };
    has(&w.run(), Level::Ok, "made the batch smaller");
    w.mine();
    has(&settle(&w), Level::Warn, "holds too many assets");
    let node = w.wire.0.borrow();
    assert_eq!(node.balances.get(&heavy), None);
    assert!(node.intervals[0].voters.iter().all(|(v, a)| *v == heavy || node.balances.get(v) == Some(a)));
}

/// Moves the window of the interval so that it ends `left` ms from now.
fn late_world(name: &str, left: u64) -> World {
    World::new(name, 3, 1, DAY - left)
}

#[test]
fn a_late_payment_raises_no_alarm_about_what_it_just_paid() {
    let mut w = late_world("late-paid", 2 * HOUR);
    w.config.confirm_timeout_seconds = 30;
    w.wire.0.borrow_mut().mines_itself = true;
    let report = w.run();
    has(&report, Level::Ok, "paid and final");
    assert_eq!(report.level(), Level::Ok, "{:?}", report.findings());
    w.assert_paid_once();
}

#[test]
fn a_batch_on_its_way_raises_no_alarm_either() {
    let w = late_world("late-in-flight", 2 * HOUR);
    assert_eq!(w.run().level(), Level::Ok);
    assert!(w.pending());
}

#[test]
fn nothing_is_paid_in_the_last_minutes_of_a_window() {
    let w = late_world("closing", 10 * 60_000);
    let report = w.run();
    has(&report, Level::Critical, "too late to pay");
    assert!(!report.to_text().contains("nothing is owed"));
    assert_eq!(w.wire.0.borrow().submissions, 0);
    assert!(!w.pending());
}

#[test]
fn a_refill_needs_more_time_before_the_window_ends() {
    let mut w = late_world("closing-refill", 25 * 60_000);
    w.refill = Some(PayoutKey::from_secret(mnemonic::account(W0, 2).0));
    w.run();
    assert_eq!(w.wire.0.borrow().submissions, 0);
    w.refill = None;
    w.run();
    assert_eq!(w.wire.0.borrow().submissions, 1);
}

#[test]
fn the_history_shows_what_a_voter_got_and_when_the_next_payout_is() {
    let w = World::new("history", 3, 1, 2 * HOUR);
    w.run();
    w.mine();
    w.run();
    let one = voter(&w.chain, 1);
    let report = w.act(|ctx, _, report| ctx.voter(&one, report));
    let text = report.to_text();
    assert!(text.contains("0.0010 ROOT") && text.contains("in transaction"), "{text}");
    assert!(!text.contains("short"), "{text}");
    let report = w.act(|ctx, _, report| ctx.outlook(report));
    let text = report.to_text();
    assert!(text.contains("50% of your rewards, every day") && text.contains("to 3 voters in 1 transfer(s)"), "{text}");
    assert_eq!(voterpay::journal::payouts(&w.dir).unwrap().len(), 1);
}
