# Voterpay

Voterpay is a companion tool that any IceRoot validator can use to pay voters their promised share. IceRoot's core network lets you publicly announce the percentage you will share with your voters, but it doesn't make the actual periodic payouts. That's the gap Voterpay fills.

Set it up on your validator's node, or on a separate server or container. Tell it who you are, choose which wallet to pay from, and your voters get paid on time from then on. Voterpay is completely open source and free to use for every IceRoot validator.

> **Voterpay is in beta and runs on the public testnet. Don't use it on mainnet yet.** We want to get it ready for that, and [these are the steps left](docs/keys-and-risks.md#on-the-way-to-mainnet). It's a community tool, not made or approved by Mono Labs.

## Install

Run this on the machine that will make the payouts:

```sh
curl -fsSL https://raw.githubusercontent.com/fnoufnou/voterpay/main/install.sh | sudo bash
```

The installer checks what your machine needs, installs what's missing, and then walks you through a handful of questions. Most have an answer filled in already, so you can often just press Enter. It takes a few minutes.

You need a Linux machine with systemd (tested on Ubuntu 22.04 and 24.04), and your own IceRoot relay and indexer that this machine can reach.

Rather read the script before you run it? Good habit:

```sh
curl -fsSL https://raw.githubusercontent.com/fnoufnou/voterpay/main/install.sh -o install.sh
less install.sh
sudo bash install.sh
```

At the end you see which address to use in your `SHARE_DECLARE`, and you're done. The [quick start](docs/quick-start.md) takes you through it step by step.

## What you get

- Supports IceRoot's native intervals: daily and weekly
- Supports an unlimited number of voters, and splits big payouts into several transfers for you
- Pays everyone their exact share, including voters who joined, left or changed their balance halfway through
- Recovers by itself, with automated retries and continuation after an interruption mid-payment
- Sends what's left to your own vault wallet every day, if you want that
- Keeps track of every payment, so a retry never pays anyone twice
- Has built-in failsafes that catch indexer inconsistencies before any money moves
- Sends you a Telegram message when a payout is done, or when something needs your attention
- Lets you choose: pay straight from your validator wallet, or keep a separate payout wallet with optional automatic top-ups

## Choose how you pay

| | Straight from your validator wallet | From a separate payout wallet |
|---|---|---|
| Good for you if | you want it simple | you want to limit your risk |
| Topping up | never needed | by hand, or automatically |
| If someone breaks into the machine | they can take your validator wallet | they can take the payout wallet, and your validator wallet too if you use automatic top-up |

Both work just as well for your voters. The installer asks which one you want, and [the scenarios](docs/scenarios.md#which-wallet-to-pay-from) help you decide.

With a **vault**, your validator wallet is emptied every day after your voters are paid. What's left goes to a wallet of your choice, and only the part that already belongs to your voters stays behind. So even if you pay straight from your validator wallet, there's never much money on the machine. [Read how the vault works](docs/scenarios.md#send-the-rest-to-a-vault).

You can run either one right on your validator's machine. Voterpay then works like an add-on to your node: it starts with the machine, finds your relay by itself and stays out of the way.

## Everyday use

Once it's installed, just type `voterpay` on your server. These are the commands you'll use most:

| Type this | To |
|---|---|
| `voterpay status` | See if everything is fine, and what to do if it isn't |
| `voterpay plan` | See who is owed what right now, without paying anything |
| `voterpay run` | Pay now instead of waiting for the next hourly run |
| `voterpay address` | Look up your payout address |
| `voterpay logs` | See what the last runs did |
| `voterpay setup` | Change your settings, such as Telegram or your vault |
| `voterpay update` | Get the newest version |
| `voterpay stop` and `voterpay start` | Pause the hourly payouts and switch them back on |

There are a few more for when a payment gets stuck. You'll rarely need them, and [the messages page](docs/messages.md) tells you when you do.

## Update

```sh
voterpay update
```

That's it. Your wallet and settings stay exactly as they are. Voterpay never updates itself, because you should decide when software that handles your money changes.

## Good to know

- [Quick start](docs/quick-start.md) takes you from nothing to your first payout.
- [Scenarios](docs/scenarios.md) helps you choose a wallet, daily or weekly payouts, and how to top up.
- [Configuration](docs/configuration.md) lists every setting, for when you want to fine-tune.
- [Keys and risks](docs/keys-and-risks.md) is the one to read before you trust Voterpay with real money.
- [Messages](docs/messages.md) explains what Voterpay is telling you and what to do about it.
- [For voters](docs/for-voters.md) is a page you can share, so your voters can check their payouts themselves.

## How it works

Every hour, Voterpay asks your indexer what each voter is owed. Before it pays, it checks that amount against the blocks on your own relay. If your indexer asks for more than you promised, Voterpay stops and tells you.

If it all adds up, Voterpay signs the transfers, saves them to disk, sends them and waits until they're final. Because they're saved first, it can pick up where it left off after a crash or a reboot.

## Build it yourself

You need Rust 1.98 or later, a C compiler and CMake.

```sh
cargo build --release --locked
cargo test --locked
```

Voterpay is built against Heartwood Core `v0.2.2-testnet.1` and uses the same versions of all shared packages. The tests run complete payouts against a simulated relay and indexer. With `examples/devnet_pay.rs` you can also pay on a local network of real nodes.

Found a bug or missing something? Open an issue. Please leave out keys, phrases and tokens.

## Licence

AGPL-3.0-only, with the [additional terms](ADDITIONAL_TERMS.md) of Heartwood Core. The [notice](NOTICE) says which parts come from there.
