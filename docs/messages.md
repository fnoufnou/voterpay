# Messages

Did Voterpay send you a message, or does `voterpay status` show something you don't recognise? Look it up here.

`OK` is just information. `Warning` means you should have a look when it suits you. `ACTION` means Voterpay needs you.

## Nothing to worry about

| You see | What's going on |
|---|---|
| `nothing is owed` | Everyone has been paid |
| `batch in flight` or `the batch is not final yet` | Transfers are on their way. The next run follows up |
| `refilled the payout wallet` or `the refill is not final yet` | Money for this payout went from your validator wallet to your payout wallet. Your voters are paid as soon as it has arrived |
| `to your vault` | The rest of your rewards went to your vault |
| `nothing goes to the vault while voters are not paid in full` | Your voters come first. The vault gets its part when they are paid |
| `the window is about to end, so nothing is sent` | The money would arrive too late to count. You also get an `ACTION` message, because these voters miss out |
| `made the batch smaller` | Some voters got many assets while a payout was on its way. The others are paid first, and the rest follows in the next payout |
| `the vault gets its part in the next run` | Your indexer was a moment behind |
| `another run holds the lock` | A run is already busy. With many voters that can take an hour or more. Wait until it's done |
| `the figures changed while they were read` | Someone was paid from the same wallet during the run. The next run looks again and pays what is still owed |
| `Reading what each voter is owed` | Voterpay asks the indexer about your voters, one by one. If it's interrupted, the next run continues from there |
| `refused ...: fee_too_low` | The network fee went up. The next run fixes this. If it keeps coming back, type `voterpay update` |
| `a transaction of your own is on its way`, `a transaction of your validator wallet is on its way` or `that part is paid again` | You used the wallet yourself during a payout. Voterpay works around it |

## Money

| You see | What to do |
|---|---|
| `Top it up; the next run pays` | There isn't enough for this payout. Send ROOT to your payout wallet |
| `Nobody is paid yet; the next run tries again` | Your validator wallet can't cover this payout. New rewards may solve it. If time is running out, send ROOT to your validator wallet |
| `less than ... intervals` | The wallet is running low. Send some ROOT |
| `refused ...: insufficient_balance` | The wallet ran out while paying. Send ROOT and the next run continues |
| `above max_batch` | This payout is larger than the limit you set. If the amount is right, raise `max_batch` |

## Your announcement

| You see | What to do |
|---|---|
| `has not declared a reward share yet` | Send a `SHARE_DECLARE` from your validator wallet |
| `the declared terms name payout address` | You announced a different address than Voterpay's. Send a new `SHARE_DECLARE` with the address from `voterpay address` |
| `is still owed ... its window ends in` | Time is running out for this interval. Solve the other messages first, today |
| `was not paid in full` | Time ran out and this can't be repaired. Find out why, tell your voters, then type `voterpay acknowledge` to silence the message |
| `holds too many assets` | The network takes no payment to this voter, who has thousands of different assets. Everyone else is paid. The voter is paid too if it gets rid of some in time |
| `votes for its own validator` | You vote with your payout wallet, and a payment to itself doesn't count. Vote from another wallet |

## The relay and the indexer

| You see | What to do |
|---|---|
| `the relay is not synced` or `the indexer is ... blocks behind` | Give it some time to catch up, or restart it |
| `the indexer's list of votes does not show` | One or more voters can't be found, and everyone else is paid. Usually this passes. If it doesn't, check the indexer |
| `Nothing is paid` | The indexer contradicts itself. If this doesn't pass, check the indexer |
| `Check the indexer` | It asks for more than you promised. Don't pay by hand. Your own indexer? Compare it with the public one, and rebuild its index if they differ |
| `are not those of the relay` or `does not confirm that block` | The relay and the indexer disagree. Make sure your nodes are on the same network and up to date |

## A payout that's stuck

This is rare. If a transfer keeps being refused, go through these steps:

1. Type `voterpay stop`, so nothing happens while you look.
2. Type `voterpay run` and read what it says.
3. Is a transfer still refused? Type `voterpay resign`. It signs the same payments again, so nobody is paid twice.
4. Does it say `which this tool did not make`? Then something else used your payout wallet. Stop that first, then type `voterpay abandon`. The next run pays what's still owed.
5. Type `voterpay start`.

If `abandon` says that a transfer `can still be included`, it did nothing, to be safe. Use `voterpay run` or `voterpay resign`.

Whatever you do, don't delete `pending.json`. It's what keeps your voters from being paid twice.
