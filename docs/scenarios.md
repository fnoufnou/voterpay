# Scenarios

## Daily payment

Declare an interval of 1 day. The timer runs each hour, so voterpay pays in the first run after the interval ends and the block is final. You have 24 hours to repair a problem.

## Weekly payment

Declare an interval of 7 days. You do not change voterpay. You have 7 days to repair a problem, and you pay fees one time each week.

The first weekly payment can take more than two weeks. Weekly intervals start at fixed times that the network sets, and your declaration must be at least 24 hours old.

## Many voters

You do not change anything. voterpay makes one transfer for each 256 voters. 600 voters get three transfers: 256, 256 and 88.

Each voter is in one transfer only. If one transfer fails, the others continue. The next run sends the missing transfer again.

## Manual top-up

This is the safe default. You send ROOT to the payout account yourself. voterpay warns you when the balance covers fewer than `runway_intervals` intervals. If the balance is too low, it pays nobody and gives an alarm. After you top up, the next run pays.

## Automatic top-up

voterpay can take the missing amount from the validator account. Make a second key file and fill in `top_up_key_file` and `top_up_passphrase_file`. You can set `top_up_extra` to send more than is necessary.

A top-up is one run, and the payment is the next run.

**Risk:** the key of the validator account is then on this machine. A person who gets access to the machine can take all rewards on that account. Read [Keys and risks](keys-and-risks.md) first.

## Payment from the validator account

You can declare the validator account as the payout address. We do not recommend this. The indexer then records each voter as funded by your validator, and that is visible to all.

## Minimum amount

With `min_payout`, voterpay does not pay a voter who is owed less than this amount.

**The amount is not saved for later.** When the window of the interval closes, the voter has lost it, and the indexer shows a shortfall for your validator. voterpay gives no alarm for this, because it is your choice. We recommend `"0"`: an extra recipient costs little.

## Change of the payout address

1. Make a second configuration, with its own key file and its own `state_dir`.
2. Put the new address in `other_payout_addresses` of the first configuration, and the old address in that of the second one.
3. Send the new `SHARE_DECLARE`.
4. Run both configurations until all intervals of the old address are closed.

Each interval must be paid from the address that was in force for that interval.

## Change or end of the share

Send a new `SHARE_DECLARE`. The old terms stay in force until the new terms take effect. Keep voterpay in operation until the last interval of the old terms is paid.

## A second machine

Use one machine only. Two machines with the same key use the same nonces, and one of them then has transfers that can never be paid. To move voterpay, stop the timer on the old machine first. Then copy the key file, the passphrase file and the full `state_dir`.
