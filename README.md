# Voterpay

Voterpay is a companion tool that any IceRoot validator can use to pay voters their promised share. IceRoot's core network lets you publicly announce the percentage you will share with your voters, but it doesn't make the actual periodic payouts. That's the gap Voterpay fills.

Install it on your validator's machine, give it the name of your validator and the key of the wallet to pay from, and your voters get paid on time from then on. Voterpay is completely open source and free to use for every IceRoot validator.

> **Voterpay is in beta and runs on the public testnet. Don't use it on mainnet yet.** We want to get it ready for that, and [these are the steps left](docs/keys-and-risks.md#on-the-way-to-mainnet). It's a community tool, not made or approved by Mono Labs.

## Install

Run this on the machine that will make the payouts:

```sh
curl -fsSL https://raw.githubusercontent.com/fnoufnou/voterpay/v0.1.0-beta.11/install.sh | sudo bash
```

Logged in as root, for example in a container? Leave out `sudo`.

**Is your relay on another machine than your validator?** Then first [let your validator's machine read it](docs/quick-start.md#is-your-relay-on-another-machine). That's the only thing you have to prepare.

The installer checks what your machine needs, installs what's missing, and then walks you through a handful of questions. Most have an answer filled in already, so you can often just press Enter. It takes a few minutes.

You need Ubuntu 24.04 or Debian 13, the same systems [IceRoot recommends for a node](https://docs.iceroot.com/network/run-a-testnet-node/#1-requirements). If your node runs on another Linux system with systemd, Voterpay most likely does too.

Voterpay uses the relay that your validator uses already, and the installer finds its address for you. It gets the figures per voter from IceRoot's public indexer, and checks the total against your own relay before it pays. Do you run an indexer yourself? Then Voterpay uses that one.

The last step is announcing your share, if you haven't yet. You do that with IceRoot's own mechanism: a transaction called `SHARE_DECLARE`, which tells the network which percentage you share, how often you pay and from which address. In IceRoot Desktop Wallet you find it under **More → Validator profile** ([IceRoot's guide](https://docs.iceroot.com/wallets/desktop/#validator-actions)). The installer shows you the address to fill in.

The [quick start](docs/quick-start.md) takes you through it step by step.

## What you get

- Supports IceRoot's native intervals: daily and weekly
- Supports an unlimited number of voters, and splits big payouts into several transfers for you
- Refills the payout wallet from your rewards, so you never have to top it up
- Pays everyone their exact share, including voters who joined, left or changed their balance halfway through
- Recovers by itself, with automated retries and continuation after an interruption mid-payment
- Sends what's left to your own vault wallet every day, if you want that
- Keeps track of every payment, so a retry never pays anyone twice
- Has built-in failsafes that catch indexer inconsistencies before any money moves
- Sends you a Telegram message when a payout is done, or when something needs your attention
- Runs as a service that starts again by itself after a reboot
- Makes a payout page for your own website, in your own style, if you want one

## Where the money comes from

By default, Voterpay pays your voters from a separate payout wallet, and refills it by itself. Your rewards come in on your validator wallet. When a payout is due, Voterpay moves exactly what is needed to the payout wallet and pays your voters from there. So you never have to top anything up or put money in beforehand.

Add a **vault** and what's left in your validator wallet goes to another wallet of yours every day, after your voters are paid. Only the part that already belongs to your voters stays behind. [Read how the vault works](docs/scenarios.md#send-the-rest-to-a-vault).

You can also pay [straight from your validator wallet](docs/scenarios.md#straight-from-your-validator-wallet), or [refill the payout wallet yourself](docs/scenarios.md#a-payout-wallet-that-you-refill-yourself). [Keys and risks](docs/keys-and-risks.md) helps you choose, and shows where Voterpay follows IceRoot's documentation and where it differs.

## A payout page for your website

```sh
voterpay portal ~/payouts
```

This makes a small page where your voters see what you owe and paid, and can look up their own payouts. Put it on your website and change the colours, font and texts, or [let your AI tool do that](portal/README.md#ask-your-ai-tool). The page only reads public figures and has no keys.

## Everyday use

Voterpay runs in the background as a systemd service, just like your node. It checks every hour whether your voters are owed something, and it comes back by itself after a reboot. So there's nothing you have to do.

Want to take a look or change something? Type `voterpay` on your server. These are the commands you'll use most:

| Type this | To |
|---|---|
| `voterpay status` | See if everything is fine, and what to do if it isn't |
| `voterpay plan` | See who is owed what right now, without paying anything |
| `voterpay run` | Pay now instead of waiting for the next hourly run |
| `voterpay address` | Look up your payout address |
| `voterpay payouts` | See the last payouts |
| `voterpay voter ADDRESS` | See what one voter was owed and paid |
| `voterpay logs` | See what the last runs did |
| `voterpay portal` | Make a payout page for your website |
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
- [Scenarios](docs/scenarios.md) covers daily and weekly payouts, the vault, the choice of wallet and moving to another machine.
- [Configuration](docs/configuration.md) lists every setting, for when you want to fine-tune.
- [Keys and risks](docs/keys-and-risks.md) is the one to read before you trust Voterpay with real money.
- [Is it safe?](docs/is-it-safe.md) shows what Voterpay can touch and where to check that in the code. Give it to your AI assistant if you want a second opinion.
- [Messages](docs/messages.md) explains what Voterpay is telling you and what to do about it.
- [For voters](docs/for-voters.md) is a page you can share, so your voters can check their payouts themselves.

## How it works

Every hour, Voterpay asks the indexer what each voter is owed. Before it pays, it checks the total against the blocks on your own relay. If the indexer asks for more than you promised, Voterpay stops and tells you.

If it all adds up, Voterpay signs the transfers, saves them to disk, sends them and waits until they're final. Because they're saved first, it can pick up where it left off after a crash or a reboot.

## Build it yourself

You need Rust 1.98 or later, a C compiler and CMake.

```sh
cargo build --release --locked
cargo test --locked
```

Voterpay is built against Heartwood Core `v0.2.3-testnet.1` and uses the same versions of all shared packages. The tests run complete payouts against a simulated relay and indexer. With `examples/devnet_pay.rs` you can also pay on a local network of real nodes.

Found a bug or missing something? Open an issue. Please leave out keys, phrases and tokens.

## Licence

AGPL-3.0-only, with the [additional terms](ADDITIONAL_TERMS.md) of Heartwood Core. The [notice](NOTICE) says which parts come from there.
