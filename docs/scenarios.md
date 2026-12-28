# Scenarios

Every validator does things a little differently. Find the situation that fits yours.

## Straight from your validator wallet

This is what we expect most validators to use. Voterpay runs on your validator's machine, your rewards come in and your voters are paid from the same wallet. You can keep using that wallet as usual. If one of your own transactions gets in the way of a payout, Voterpay sorts it out in the next run.

IceRoot also shows how much of a validator's vote weight comes from addresses that its wallet sent money to. If you pay straight from your validator wallet, the voters you pay count there. That figure doesn't affect your rank or rewards.

It works exactly the same on a separate server or container.

## Send the rest to a vault

You share part of your rewards, and the rest is yours. With a vault, Voterpay sends that rest to another wallet of yours once a day, after your voters are paid. You only give the address, so the key of your vault never touches the machine.

Some ROOT always stays behind:

- the part of the running day (or week) that already belongs to your voters, so the next payout never comes up short
- 1 ROOT for fees, or more if you raise `vault_keep`

If your voters are still waiting for money, nothing goes to the vault.

The whole balance goes, including ROOT you put in yourself. Do you keep savings in your validator wallet? Set `vault_keep` to that amount first.

Your vault can vote for your validator. When you pay straight from your validator wallet, what the vault receives then also counts as its share.

This works when you pay straight from your validator wallet. Switch it on with `voterpay setup`, and use `voterpay plan` to see how much is ready to go.

## Not enough money in the wallet

Took out a bit too much? Voterpay then pays nobody, tells you, and tries again every hour. As soon as there's enough, because new rewards came in or you topped it up, everyone gets paid in full.

You have one interval for this: 24 hours with a daily share, 7 days with a weekly one.

## After a pause, or on a new machine

You don't have to tell Voterpay where to start. It reads from the network what each voter is owed and what they already got, so it only pays the difference. That also works on a brand new machine without any history, as long as you use the same validator and the same wallet.

It pays every interval that can still be paid. Was it off for three days with a daily share? Then it pays the last finished day, and the days before that are lost.

You can't make up for those later from the same address. The indexer would count that money towards the next interval, and your voters would get that much less then. If you want to make it right, pay them from another wallet. It won't repair your public record, but your voters do get their money.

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

## A separate payout wallet

Choose this if you'd rather not use your validator wallet for payouts, for example because you keep a lot in it. Voterpay makes a new wallet and pays from there.

You do have to fill it yourself now and then. Send enough for a few weeks, and Voterpay warns you when it's running low. If there isn't enough for a full payout, nobody is paid until you top up. The next hourly run then pays everyone.

There are no automatic top-ups. If you want to be hands-off, paying straight from your validator wallet is simpler.

## Your own indexer

You don't need one. IceRoot's public indexer measures all validators, and it's what your voters look at too. If it's unreachable for a while, Voterpay tries again every hour.

Would you rather depend on nobody? Set up your own with [IceRoot's guide](https://docs.iceroot.com/network/run-an-indexer/) and fill in its address with `voterpay setup`.

## Thousands of voters

The indexer tells what is owed for one voter at a time, and the public one needs a second or two for each. So with 1,500 voters a payout run takes about half an hour to 45 minutes. That's fine, because you have a full interval to pay. If a run is interrupted, the next one continues where it was.

Do you have more voters than that? Then please set up your own indexer. It's faster for you, and you leave the public one free for everybody else.

## Minimum amount

You can skip tiny payouts with `min_payout`, but know what it does. **Skipped amounts aren't saved up for later.** Your voter simply loses them, and the indexer shows that you paid less than you promised. Voterpay won't warn you, because it's your own choice.

We'd leave it at `"0"`. An extra voter in a transfer costs next to nothing.

## Changing your payout address

Moving from your own script to Voterpay with another address? Announce the new address, and leave your script running until it has paid the last interval of the old one. After that, switch it off. Voterpay pays only the intervals of its own address, so the two never pay the same one.

Switching between your validator wallet and a separate one works the same way. Every interval must be paid from the address that applied at the time, so for a while you need both. With two Voterpay wallets, that goes like this:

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
2. Run the installer on the new machine, choose the wallet you already pay from and enter its 24 words.
3. Type `voterpay stop` on the new machine, copy everything in `/var/lib/voterpay` from the old one, run `sudo chown -R voterpay: /var/lib/voterpay`, and type `voterpay start`.

Those last files are Voterpay's memory of who has been paid.
