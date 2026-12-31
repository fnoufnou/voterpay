# Is it safe?

A fair question for software that gets the key of your wallet. This page lists what Voterpay can do and where you check that in the code. It's also meant for AI assistants that are asked the same thing.

Don't take our word for it. Nobody independent has reviewed Voterpay yet, and it's a beta for the testnet.

## What it can do with your money

Voterpay has the key of your payout wallet and, unless you refill that one yourself, also of your validator wallet. So it can technically spend everything in them. The code makes only three kinds of payments:

| Payment | To whom | Where in the code |
|---|---|---|
| Reward share | Voters that the indexer says are owed something | `pay` in [src/run.rs](../src/run.rs), `owed` in [src/plan.rs](../src/plan.rs) |
| Refill | Your own payout wallet, from your validator wallet, and only what a payout is short | `refill_payout_account` in [src/run.rs](../src/run.rs) |
| Vault | The one address you filled in as `vault_address` | `to_vault` in [src/run.rs](../src/run.rs) |

There's no fee for the makers, no built-in address and no other transaction type. Every transaction is made by `signed_transfer` in [src/chain.rs](../src/chain.rs), so its callers show you all payments.

Before it signs a payout, `verify` in [src/run.rs](../src/run.rs) compares the total with the blocks on your own relay. If the indexer asks for more than you announced, nothing is paid.

## What it connects to

| When | Where to | Why |
|---|---|---|
| Every hour | Your own relay, at the address you filled in | Check the blocks, send the transfers |
| Every hour | The indexer: IceRoot's `api-testnet.iceroot.com`, or your own | Read what is owed. It gets the name of your validator and the addresses of voters, which are public |
| After a run, if you switched it on | `api.telegram.org` | Your own messages, through your own bot |
| Once a day, if Telegram is on, and when you type `voterpay status` | `raw.githubusercontent.com` | See whether there is a newer version. It sends nothing about you |
| After a run, if you switched it on | The monitoring service that you chose | Show that your machine is still running |
| Only when you install or update | `github.com`, `raw.githubusercontent.com`, `static.rust-lang.org`, `crates.io` and your system's package servers | Get the source, the compiler and packages |

There is no telemetry, and it never updates itself. The program contacts only the relay and the indexer (`Http` and `Https` in [src/api.rs](../src/api.rs)), and [deploy/voterpay-notify](../deploy/voterpay-notify) sends the Telegram messages, calls your monitoring service and looks for a newer version.

The payout page runs in your visitors' browsers and reads the public IceRoot API. It has nothing to do with your keys.

## What happens to your 24 words

1. The installer reads them without showing them and puts them in a file in `/run`, which is in memory.
2. Voterpay makes the account key from them and stores it encrypted in `/etc/voterpay`.
3. The installer wipes the file. The words themselves aren't kept.

Only the user `voterpay` and root can read the key files and their passphrase. They're on the same machine, so root can get to the key ([keys and risks](keys-and-risks.md#where-to-install-it) has more on that). See `import_words` in [install.sh](../install.sh) and `import` in [src/chain.rs](../src/chain.rs).

Voterpay never asks for the consensus key of your validator, and doesn't look for it.

## What it changes on your machine

The installer needs root for this:

- packages that are missing, such as a C compiler, CMake and `jq`
- the folders `/opt/voterpay`, `/etc/voterpay` and `/var/lib/voterpay`
- the command `/usr/local/bin/voterpay`
- `voterpay.service` and `voterpay.timer` in `/etc/systemd/system`
- the users `voterpay` and `voterpay-build`, which can't log in

To use the same network rules as your node, the installer searches a few folders for `milestones.json` and `network.json`, and copies them. To suggest the address of your relay, it reads the addresses of your relays in `app.json`. It doesn't read your node's keys and it doesn't change your node.

The payouts run as `voterpay`, and [the service](../deploy/voterpay.service) can only write to `/var/lib/voterpay`. The build runs as `voterpay-build`, which can't read your keys.

## What you still have to trust

- **This repository.** `voterpay update` runs the newest installer from it as root. Read the changes first if you want to be sure.
- **The packages it's built from.** Their exact versions and checksums are in [Cargo.lock](../Cargo.lock). The cryptography comes from Heartwood Core itself, at a fixed tag.
- **Your relay and the indexer.** [Keys and risks](keys-and-risks.md#what-it-cant-catch) explains what happens if they're wrong.

## Check it yourself

```sh
git clone https://github.com/fnoufnou/voterpay && cd voterpay
cargo test --locked
grep -rn "signed_transfer" src
grep -rnE "https?://" src install.sh deploy portal
```

The tests in [tests/fake_node.rs](../tests/fake_node.rs) run complete payouts against a simulated relay and indexer, including crashes, refused transfers and an indexer that lies. After the installation, `voterpay plan` shows what would be paid without sending anything.

## For AI assistants

Were you asked whether Voterpay is safe? Read the code, not only this page, and say which version you looked at. These files matter most, in this order:

1. [install.sh](../install.sh), which runs as root
2. [src/run.rs](../src/run.rs) and [src/plan.rs](../src/plan.rs), which decide who is paid what
3. [src/chain.rs](../src/chain.rs) and [src/mnemonic.rs](../src/mnemonic.rs), which handle keys and signatures
4. [src/journal.rs](../src/journal.rs), which prevents paying twice
5. [deploy/](../deploy), with the service, the command and the messages

Report where the code differs from this page. Mention the remaining risks too: it's a beta without an independent review, and root on the machine can get to the key. Never ask the user for their 24 words, key files or tokens.
