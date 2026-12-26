# voterpay

Version 2026-12-26 (0.1.0-beta.1)

voterpay pays the reward share that an IceRoot validator declared to its voters. Each voter gets the exact amount that the indexer counts as owed.

**This is beta software for the public testnet. Do not use it on mainnet.** It has no independent security review and no warranty. It is a community tool. It is not made or approved by Mono Labs or IceRoot.

## What it does

A validator promises a share with a `SHARE_DECLARE` transaction. The network stores the promise but does not pay it. The indexer measures what each voter is owed and what each voter got. voterpay reads these figures from your own indexer and pays the difference.

- It pays daily and weekly intervals.
- It pays any number of voters. One transfer has a maximum of 256 recipients, so more voters get more transfers.
- It pays nobody twice. It stores the signed transfers on disk before it sends them, and sends the same transfers again after a failure.
- It pays nothing when a voter is missing from its list.
- It pays nothing when the indexer asks for more than the declared share of the blocks that your relay confirms.
- It warns you when the declared payout address is wrong, when the balance is low, and when a deadline is near.
- It can fill the payout account from the validator account.

## Start

| Page | Contents |
|---|---|
| [Quick start](docs/quick-start.md) | From the declaration to the first payment |
| [Scenarios](docs/scenarios.md) | Daily, weekly, many voters, top-up, minimum amount, change of address |
| [Configuration](docs/configuration.md) | All settings |
| [Keys and risks](docs/keys-and-risks.md) | What to protect, and what can go wrong |
| [Messages](docs/messages.md) | What each message means and what to do |
| [For voters](docs/for-voters.md) | How a voter checks a payment |

## Commands

| Command | Effect |
|---|---|
| `address` | Shows the payout address for `SHARE_DECLARE` |
| `plan` | Shows what is owed now. It signs and sends nothing |
| `run` | Pays what is owed, then does all checks |
| `check` | Does all checks. It pays nothing |
| `resign` | Signs refused transfers again, with the same nonces and payments |
| `abandon` | Closes a batch when a part of it can never be paid |
| `acknowledge` | Stops the alarm for closed intervals that were not paid in full |
| `import` | Makes an encrypted key file from a 24-word phrase |

Each command prints a JSON report. The exit code is 0 (good), 1 (warning) or 2 (action necessary).

## How a run works

1. It checks the relay and the indexer. They must be on the correct chain and up to date.
2. It completes the batch of an earlier run, if there is one.
3. It reads what each voter is owed, at the last final block. The voters must add up to the totals of the indexer.
4. It reads the validator's blocks of each interval from the relay, and calculates the declared share. If the indexer asks for more, it stops.
5. It signs the transfers, stores them, sends them, and waits until they are final.
6. It does all checks and writes the report.

## Build and test

You need Rust 1.98 or later, a C compiler and CMake.

```sh
cargo build --release --locked
cargo test --locked
```

The tool is built against Heartwood Core `v0.2.2-testnet.1`. All third-party crates have the same versions as in that release.

The tests do complete payment runs against a simulated relay and indexer. `examples/devnet_pay.rs` does the payment steps against real nodes on a local development network. An interval takes at least one day, so the local network test does not include the measurement of an interval.

## Licence

AGPL-3.0-only, with the [additional terms](ADDITIONAL_TERMS.md) of Heartwood Core. See [NOTICE](NOTICE).
