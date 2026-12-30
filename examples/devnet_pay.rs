//! A check against real nodes on a local development network (`heartwood devnet` and an indexer):
//! the halves of a run that a devnet can reach without waiting two days for an interval.
//!
//! 1. The verification reads the validator's real blocks from the indexer and the relay.
//! 2. 600 recipients are paid distinct amounts in 3 transfers; every balance is checked.
//! 3. A batch of 2 transfers of which only the first reached the relay is signed again (`resign`)
//!    and completed; nobody is paid twice.
//! 4. A batch whose nonce another transaction used is closed (`abandon`).
//!
//! ```text
//! cargo run --release --example devnet_pay -- CRYPTO_DIR RELAY INDEXER VALIDATOR SEED_HEX STATE_DIR
//! ```

use std::collections::BTreeMap;
use std::time::Duration;

use heartwood_primitives::{Address, AnySecretKey, MlDsaSeed, hex};
use serde_json::json;
use voterpay::api::{Api, Http};
use voterpay::chain::{Chain, PayoutKey, signed_transfer};
use voterpay::config::Config;
use voterpay::journal::Journal;
use voterpay::plan::{Interval, Owed, State};
use voterpay::run::{Context, Level, Report, now_ms};
use zeroize::Zeroizing;

fn recipient(chain: &Chain, series: u8, n: usize) -> String {
    let mut bytes = [series; 32];
    bytes[..8].copy_from_slice(&(n as u64).to_be_bytes());
    Address::from_bytes(bytes).to_text(chain.hrp())
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let config = |fee: u32, wait: u64| {
        Config::parse(
            &json!({ "crypto_dir": args[1], "relay": args[2], "indexer": args[3], "validator": args[4], "key_file": "/none",
                "passphrase_file": "/none", "state_dir": args[6], "fee_percent": fee, "confirm_timeout_seconds": wait, "confirmations": 5 })
            .to_string(),
        )
        .expect("config")
    };
    let (normal, quick, dearer) = (config(100, 1800), config(100, 0), config(150, 0));
    let chain = Chain::load(&normal.crypto_dir).expect("chain");
    assert!(chain.name.starts_with("devnet"), "for a development network only");
    let relay_http = Http { address: normal.relay, timeout: Duration::from_secs(30) };
    let indexer_http = normal.indexer.transport(Duration::from_secs(30));
    let context = |config| Context {
        config,
        chain: &chain,
        relay: Api::new(&relay_http, &chain.name),
        indexer: Api::new(indexer_http.as_ref(), &chain.name),
        refill: None,
    };
    let ctx = context(&normal);
    let seed = Zeroizing::new(hex::decode_array::<32>(&args[5]).expect("seed"));
    let key = PayoutKey::from_secret(AnySecretKey::MlDsa65(MlDsaSeed::from_bytes(seed)));
    let our = key.address.to_text(chain.hrp());
    let journal = Journal::open(&normal.state_dir).expect("journal");
    let mut report = Report::default();
    let at = ctx.health(&mut report).expect("health");
    let balance = |address: &str| ctx.relay.account(address).expect("account").balance;
    let owed = |series: u8, count: usize| Owed {
        payments: (0..count).map(|n| (recipient(&chain, series, n), 1_000_000_000_000_000 + n as u128)).collect(),
        ..Owed::default()
    };
    let settle = |report: &mut Report| {
        for _ in 0..180 {
            if ctx.settle_pending(&journal, &our, report).expect("settle") {
                return;
            }
            std::thread::sleep(Duration::from_secs(10));
        }
        panic!("not final within 30 minutes");
    };
    let paid_exactly = |owed: &Owed| {
        for (address, amount) in &owed.payments {
            assert_eq!(balance(address), *amount, "{address}");
        }
    };

    // 1. The verification over the blocks so far.
    let start_ms = ctx.indexer.block(2).expect("block 2").timestamp_ms;
    let mut interval = Interval {
        start_ms,
        epoch_ms: start_ms,
        end_ms: at.timestamp_ms,
        state: State::Settling,
        payout_address: our.clone(),
        share_basis_points: 10_000,
        interval_days: 1,
        owed: 0,
        expected: 0,
        credited: 0,
    };
    let heights = ctx.indexer.produced(&normal.validator, start_ms, at.timestamp_ms).expect("blocks");
    let pool: u128 = heights.iter().map(|h| ctx.relay.produced_block(*h).expect("block").forger_payout).sum();
    assert!(!heights.is_empty() && pool > 0, "the validator has produced blocks");
    interval.expected = pool;
    let mut claim = Owed { intervals: vec![interval], ..Owed::default() };
    ctx.verify(&claim, &BTreeMap::new(), &mut report).expect("the exact pool passes");
    claim.intervals[0].expected = pool + 1;
    ctx.verify(&claim, &BTreeMap::new(), &mut report).expect_err("one unit more does not");
    println!("1. verified {} blocks", heights.len());

    // 2. 600 recipients.
    let many = owed(1, 600);
    ctx.pay(&journal, &key, &many, &at, &mut report).expect("pay");
    assert!(journal.pending().expect("pending").is_none(), "final and recorded");
    paid_exactly(&many);
    println!("2. paid {} recipients exactly", many.payments.len());

    // 3. Half a batch. The two transfers are signed by a run that cannot reach the relay's pool.
    let half = owed(2, 300);
    let nonce = ctx.relay.account(&our).expect("account").nonce;
    let height = u32::try_from(ctx.relay.status().expect("status").tip.index + 1).expect("height");
    let outputs = |part: &[(String, u128)]| {
        part.iter().map(|(a, v)| (chain.address(a).expect("address"), *v)).collect::<Vec<_>>()
    };
    let sign = |n: u64, part: &[(String, u128)]| {
        signed_transfer(&chain, height, &key, n, &outputs(part), "", 100).expect("sign")
    };
    let record = |signed: Vec<(voterpay::chain::Signed, Vec<(String, u128)>)>| {
        journal
            .save_pending(&voterpay::journal::Pending {
                created_ms: now_ms(),
                as_of: at.index,
                intervals: vec![],
                paid_by_interval: BTreeMap::new(),
                entries: signed
                    .into_iter()
                    .map(|(s, outputs)| voterpay::journal::Entry {
                        id: s.id,
                        nonce: s.nonce,
                        fee: s.fee,
                        hex: hex::encode(&s.bytes),
                        outputs,
                        included_at: None,
                        former: vec![],
                    })
                    .collect(),
            })
            .expect("save");
    };
    let (a, b) = half.payments.split_at(256);
    let (first, second) = (sign(nonce + 1, a), sign(nonce + 2, b));
    ctx.relay.submit(std::slice::from_ref(&first.bytes)).expect("submit");
    record(vec![(first, a.to_vec()), (second.clone(), b.to_vec())]);
    context(&dearer).resign(&journal, &key, &mut report).expect("resign");
    let entry = &journal.pending().expect("pending").expect("a batch").entries[1];
    assert!(entry.id != second.id && entry.former == [second.id.clone()], "the second transfer has a new id");
    settle(&mut report);
    paid_exactly(&half);
    println!("3. half a batch was signed again and completed");

    // 4. A nonce used by another transaction.
    let nonce = ctx.relay.account(&our).expect("account").nonce;
    let foreign = sign(nonce + 1, &owed(3, 1).payments);
    ctx.relay.submit(&[foreign.bytes]).expect("submit");
    let lost = owed(4, 2);
    record(vec![(sign(nonce + 1, &lost.payments), lost.payments.clone())]);
    let mut closed = Report::default();
    for _ in 0..180 {
        if context(&quick).abandon(&journal, &our, &mut closed).is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_secs(10));
    }
    assert_eq!(closed.level(), Level::Warn, "closed once the foreign transaction is final");
    assert!(journal.pending().expect("pending").is_none());
    assert!(lost.payments.iter().all(|(a, _)| balance(a) == 0), "nobody of the lost batch was paid");
    println!("4. a lost batch was closed");
}
