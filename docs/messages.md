# Messages

Read the last report with `cat /var/lib/voterpay/last-run.json`.

A warning has exit code 1 and systemd shows the service as failed. That does not mean that the payment failed.

| Message | Meaning | Action |
|---|---|---|
| `nothing is owed` | All voters are paid | None |
| `batch in flight` | Transfers wait for a final block | None. The next run continues |
| `the batch is not final yet` | The run stopped waiting | None. The next run continues |
| `Top it up; the next run pays` | The balance is too low. Nobody is paid | Send ROOT to the payout account |
| `less than ... intervals` | The balance becomes low | Send ROOT to the payout account |
| `is still owed ... its window ends in` | The deadline is near | Look at the other messages and repair the cause now |
| `the declared terms name payout address` | The declaration has a different address | Send a new `SHARE_DECLARE` with the address from `voterpay address`. For a period that cannot be changed, pay from the declared address |
| `has not declared a reward share yet` | There is no declaration | Send `SHARE_DECLARE` |
| `was not paid in full` | The interval is closed. The shortfall is final | Find the cause, tell your voters, then run `acknowledge` |
| `the indexer is ... blocks behind` | The indexer is not up to date | Wait, or restart the indexer |
| `the relay is not synced` | The relay is not up to date | Wait, or repair the relay |
| `the voters found do not add up` | A voter is missing from the list | Run `plan` again later. If the message stays, check the indexer |
| `Check the indexer` | The indexer asks for more than the relay's blocks permit | Do not pay by hand. Compare your indexer with a public one, and build its index again if necessary |
| `are not those of the relay` | The indexer shows different terms | Check the indexer |
| `does not confirm that block` | The indexer and the relay show different blocks | Check that both are on the same chain |
| `above max_batch` | The batch is larger than your maximum | Check the amount, then increase `max_batch` |
| `refused ...: fee_too_low` | The lowest permitted fee increased | Update `milestones.json` if your relay has a new version, then run `resign` |
| `refused ...: insufficient_balance` | The balance became too low after the transfers were signed | Send ROOT to the payout account. The next run sends the transfers again |
| `refused ...` with a different code | The relay does not accept the transfer | Wait for the next run. If the refusal stays, run `resign` |
| `which this tool did not make` | Another program used the payout key | Find that program and stop it. Then run `abandon` |
| `can still be included` | `abandon` could cause a double payment, so it did nothing | Use `run` or `resign` |
| `another run holds the lock` | A run is in operation | Wait until it stops |

## Repair of a batch that does not continue

1. Stop the timer: `systemctl stop voterpay.timer`.
2. Run `voterpay run` and read the messages.
3. For a refused transfer, run `voterpay resign`. Voters who are already paid do not get a second payment, because each transfer keeps its nonce.
4. For a nonce that a different transaction used, run `voterpay abandon`. The next run pays what is still owed.
5. Start the timer again: `systemctl start voterpay.timer`.

Do not delete `pending.json`. If you delete it while a transfer can still be included, voters can be paid twice.
