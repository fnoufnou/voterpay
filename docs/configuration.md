# Configuration

You rarely need this page. `voterpay setup` asks for everything that matters and fills in the rest.

Want to fine-tune? Everything lives in `/etc/voterpay/voterpay.json`. Edit it with `sudo nano /etc/voterpay/voterpay.json`, then type `voterpay status` to check that it still works. A typo in the name of a setting is refused, so you'll notice.

Amounts are written in the smallest unit and between quotes: 1 ROOT is `"1000000000000000000"`.

| Setting | Required | Default | Meaning |
|---|---|---|---|
| `validator` | yes | | The name of your validator |
| `relay` | yes | | IP address and port of your relay's API |
| `indexer` | yes | | IP address and port of your own indexer's API, or the `https://` address of a public one |
| `crypto_dir` | yes | | Directory with `network.json` and `milestones.json` |
| `key_file` | yes | | Encrypted key file of the payout account |
| `passphrase_file` | yes | | File with the passphrase of your key files |
| `state_dir` | yes | | Directory for the state and the payment record |
| `memo` | no | empty | Text in each transfer, maximum 255 bytes. All can read it |
| `min_payout` | no | `"0"` | Smallest amount that is paid. See [Scenarios](scenarios.md#minimum-amount) |
| `max_batch` | no | none | Largest total that one batch can pay to voters |
| `fee_percent` | no | 100 | Fee as a percentage of the lowest permitted fee |
| `max_outputs` | no | 256 | Recipients in one transfer |
| `reserve` | no | `"0"` | Amount that stays on the payout account |
| `confirmations` | no | 120 | Blocks until a block is final, if the network does not report finality |
| `confirm_timeout_seconds` | no | 900 | How long a run waits for a final block |
| `runway_intervals` | no | 3, or 1 with `shared_wallet` or `refill_key_file` | Warning when the balance covers fewer intervals |
| `heartbeat_url` | no | | An `https://` address that is called after every run that doesn't need you. A service such as Healthchecks.io warns you when the calls stop |
| `closing_margin_minutes` | no | 15 | Send nothing for an interval whose window ends within this time, because money that arrives later doesn't count. Twice as long when your validator wallet refills the payout wallet |
| `deadline_warning_hours` | no | 12 | Alarm when money is owed and the window closes within this time |
| `max_indexer_lag_blocks` | no | 30 | How far the indexer can be behind the relay |
| `shared_wallet` | no | `false` | `true` when you pay from a wallet you also use yourself, such as your validator wallet |
| `refill_key_file` | no | none | Encrypted key file of your validator wallet, which then refills the payout wallet. Not together with `shared_wallet` |
| `vault_address` | no | none | Where the rest goes every day. It needs `shared_wallet` or `refill_key_file` |
| `vault_keep` | no | 1 ROOT | What always stays in your validator wallet, on top of the voters' part |
| `other_payout_addresses` | no | none | Payout addresses that you pay from elsewhere |

Voterpay talks to your relay and your own indexer over plain HTTP, so keep them on the same machine or on a private network. It reads a public indexer over HTTPS only.

## Telegram

Your bot's details are in `/etc/voterpay/telegram.env`. You can change them with `voterpay setup` and try them with `voterpay test-telegram`.

You also get one message when there is a new version. Voterpay never installs it by itself: type `voterpay update` when it suits you. Don't want that message? Set `NOTIFY_UPDATES=no` in that file.

Don't want a message for each payout? Set `NOTIFY_PAID=no`. To switch the messages off completely, delete it.

Prefer another channel? The messages go through the function `send` in [deploy/voterpay-notify](../deploy/voterpay-notify). An update puts the original back, so keep a copy of your version.

## The service

Voterpay runs as a systemd service, `voterpay.service`, which `voterpay.timer` starts every hour. IceRoot's own nodes use systemd as well. The installer switches the timer on, so it starts with the machine. Was the machine off at the hour? Then Voterpay runs as soon as it's back.

Do you manage your programs with OxidePM or pm2? You don't need them here. They keep a program running all the time, while Voterpay does its work once an hour and stops. To start after a reboot, they use systemd too.

## Where everything is

| Place | What's there |
|---|---|
| `/etc/voterpay` | Your settings and encrypted keys |
| `/var/lib/voterpay` | Voterpay's memory: what is on its way and who has been paid |
| `/opt/voterpay` | The program itself, the compiler that builds it and the originals of your payout page |

Two files in `/var/lib/voterpay` matter most. `pending.json` holds the transfers that aren't final yet, and `payouts.jsonl` is the record of all payouts. Don't edit or delete them, because they prevent paying someone twice. A third file, `reading.jsonl`, only saves time: it holds the figures per voter while a run collects them.
