# Configuration

The file is JSON. The default path is `/etc/voterpay/voterpay.json`. Use `--config` for a different path. Amounts are text, in base units: 1 ROOT is `"1000000000000000000"`. An unknown setting is refused.

| Setting | Necessary | Default | Meaning |
|---|---|---|---|
| `validator` | yes | | The name of your validator |
| `relay` | yes | | IP address and port of your relay's API |
| `indexer` | yes | | IP address and port of your indexer's API |
| `crypto_dir` | yes | | Directory with `network.json` and `milestones.json` |
| `key_file` | yes | | Encrypted key file of the payout account |
| `passphrase_file` | yes | | File with the passphrase of that key file |
| `state_dir` | yes | | Directory for the state and the payment record |
| `memo` | no | empty | Text in each transfer, maximum 255 bytes. All can read it |
| `min_payout` | no | `"0"` | Smallest amount that is paid. See [Scenarios](scenarios.md#minimum-amount) |
| `max_batch` | no | none | Largest total that one batch can pay to voters |
| `fee_percent` | no | 100 | Fee as a percentage of the lowest permitted fee |
| `max_outputs` | no | 256 | Recipients in one transfer |
| `reserve` | no | `"0"` | Amount that stays on the payout account |
| `confirmations` | no | 120 | Blocks until a block is final, if the network does not report finality |
| `confirm_timeout_seconds` | no | 900 | How long a run waits for a final block |
| `runway_intervals` | no | 3 | Warning when the balance covers fewer intervals |
| `deadline_warning_hours` | no | 12 | Alarm when money is owed and the window closes within this time |
| `max_indexer_lag_blocks` | no | 30 | How far the indexer can be behind the relay |
| `top_up_key_file` | no | none | Key file of the account that fills the payout account |
| `top_up_passphrase_file` | no | none | File with the passphrase of that key file |
| `top_up_extra` | no | `"0"` | Extra amount in each top-up |
| `other_payout_addresses` | no | none | Payout addresses that you pay from elsewhere |

voterpay uses plain HTTP. The relay and the indexer must be on the same machine or on a private network.

## Files in the state directory

| File | Contents |
|---|---|
| `pending.json` | The signed transfers that are not final yet. Do not delete or edit it |
| `payouts.jsonl` | The record of all payments. voterpay uses it to prevent a double payment |
| `accepted-shortfalls.json` | Shortfalls that give no alarm |
| `last-run.json` | The last report |
| `lock` | Prevents two runs at the same time |
