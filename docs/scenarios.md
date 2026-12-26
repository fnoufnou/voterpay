# Scenarios

Every validator does things a little differently. Find the situation that fits yours.

## Daily payouts

Announce an interval of 1 day. Voterpay checks every hour, so your voters are paid a few hours after each day ends. If something goes wrong, you have 24 hours to fix it.

## Weekly payouts

Announce an interval of 7 days. Voterpay notices this by itself, so there's nothing to change. You pay fees once a week and have a full week to fix problems.

The first payout can take more than two weeks. Weekly intervals start at fixed moments set by the network, and your announcement must be at least 24 hours old by then.

## Lots of voters

Just let it run. A single transfer fits 256 voters, so Voterpay makes as many as it needs. With 600 voters that's three transfers.

If one of them fails, the others still go through, and the next run takes care of the rest.

## Voters who come and go

Your voters don't have to vote for a full interval. Someone who started halfway, stopped early or moved some ROOT gets exactly the part they earned.

Very occasionally the indexer knows that money is owed, but doesn't show to whom. Voterpay then pays everyone else and tells you how much is left.

## Topping up by hand

This is the default and the safest option. You send ROOT to your payout wallet now and then, and Voterpay warns you when it's running low.

If there isn't enough for a full payout, nobody is paid until you top up. The next hourly run then pays everyone.

## Automatic top-up

Don't want to think about it? Voterpay can take what it needs from your validator wallet. Switch it on with `voterpay setup`. It tops up in one run and pays in the next.

The catch is that the key of your validator wallet is then on this machine too. If someone breaks in, they can take everything in that wallet. Have a look at [keys and risks](keys-and-risks.md) before you choose this.

## Paying straight from your validator wallet

It's possible, but we'd advise against it. The indexer would then show every voter as funded by your validator, for everyone to see.

## Minimum amount

You can skip tiny payouts with `min_payout`, but know what it does. **Skipped amounts aren't saved up for later.** Your voter simply loses them, and the indexer shows that you paid less than you promised. Voterpay won't warn you, because it's your own choice.

We'd leave it at `"0"`. An extra voter in a transfer costs next to nothing.

## Changing your payout address

Every interval must be paid from the address that applied at the time, so for a while you need both:

1. Make a second configuration, with its own key file and its own `state_dir`.
2. Add the new address to `other_payout_addresses` in the first configuration, and the old address in the second.
3. Send your new `SHARE_DECLARE`.
4. Keep both running until the last interval of the old address is paid.

The installer sets up one configuration, so you run the second one by hand with `--config`. Not sure about this? Open an issue and we'll help.

## Changing or ending your share

Send a new `SHARE_DECLARE`. Your old promise still counts until the new one starts, so keep Voterpay running until the last old interval is paid.

## Moving to another machine

Never run Voterpay with the same payout wallet on two machines. They'd get in each other's way and payments could get stuck.

To move it:

1. Type `voterpay stop` on the old machine and check with `voterpay plan` that nothing is on its way.
2. Run the installer on the new machine, choose "Use a wallet you already made for this" and enter your 24 words.
3. Type `voterpay stop` on the new machine, copy everything in `/var/lib/voterpay` from the old one, run `sudo chown -R voterpay: /var/lib/voterpay`, and type `voterpay start`.

Those last files are Voterpay's memory of who has been paid.
