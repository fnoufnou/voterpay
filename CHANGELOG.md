# Changelog

## 0.1.0-beta.11 (2026-12-31)

Payouts that keep going, and more to see.

- Voters who hold a lot of assets no longer hold up a payout. The network refuses a transfer when its recipients hold too many different assets together. Voterpay now makes such transfers smaller, and pays everyone it can.
- You get one Telegram message when there is a new version. Voterpay never installs it by itself: you do that with `voterpay update`.
- `voterpay status` shows your promise, your next payout and your last one, and tells you when there is a newer version.
- `voterpay payouts` shows your last payouts, and `voterpay voter ADDRESS` shows what one voter was owed and paid. (With thanks to root-tbw by geopsllc for the idea.)
- Your payout page can show voters what all validators they vote for owed and paid them. (With thanks to iceroot-voter-payout by ntllinh2511 for the idea.)
- Voterpay can call a monitoring service after every run, so that you hear it when your machine is down. Switch it on with `voterpay setup`.
- No more payments in the last minutes of a window, when the money could arrive too late to count.
- No more alarm about money that was paid in the same run or is on its way.
- The install command names the version it installs. (With thanks to hueritas for the idea.)
- Built and tested against IceRoot v0.2.3.

## 0.1.0-beta.10 (2026-12-30)

No more topping up.

- Voterpay can refill your payout wallet from your validator wallet, with exactly what a payout needs. This is the new default.
- The voters you pay this way don't count as funded by your validator, because the money comes from the payout wallet.
- The vault works with this too, and takes what is left in your validator wallet.
- Do you refill your payout wallet yourself today? Nothing changes. Type `voterpay setup` if you want Voterpay to do it.
- IceRoot v0.2.3 made the indexer a lot faster. A payout for 1,700 voters now takes about a quarter of an hour through the public one.

## 0.1.0-beta.9 (2026-12-28)

Made for validators with thousands of voters.

- A payout run gets the time it needs. Before, it was stopped after an hour, and a validator with more than about 1,500 voters could end up paying nobody.
- Voterpay remembers what it has read. After an interruption it continues where it was, and doesn't start over.
- It asks the indexer fewer questions: one instead of two for most voters, and none for voters who joined after the interval.
- A connection that drops for a moment no longer ends the run.

## 0.1.0-beta.8 (2026-12-27)

- The installer also finds the relay of a validator that has been updated since it joined the testnet.

## 0.1.0-beta.7 (2026-12-27)

- The installer finds the relay of your validator by itself, so you can just press Enter.
- Is that relay closed to this machine? Then the installer tells you exactly what to open, and for which address.
- The quick start covers a validator with its relay on another machine from start to finish.

## 0.1.0-beta.6 (2026-12-27)

Ready to run on the machine of your validator.

- You don't need your own indexer anymore. Voterpay reads IceRoot's public one and checks the total against your own relay.
- Voterpay uses the relay your validator uses already, also when it's on another machine.
- The build gets the lowest priority, so your validator keeps making its blocks.
- The guides explain how to move from your own script to Voterpay.
- No more advice about voting with your validator wallet, because IceRoot doesn't allow that anyway.

## 0.1.0-beta.5 (2026-12-27)

Simpler to set up, and a page to show your voters.

- Paying straight from your validator wallet is now the standard choice. Just press Enter.
- `voterpay portal` makes a payout page for your website that you can style yourself.
- Automatic top-ups are gone. They put a second key on the machine without making anything safer.
- The guides explain how to announce your share, with a link to IceRoot's own guide.
- A new page shows what Voterpay can touch, for you or your AI assistant to check.
- The program is built by a user without rights, instead of by root.

## 0.1.0-beta.4 (2026-12-26)

Say hello to the vault.

- Voterpay can send what's left in your validator wallet to a wallet of your own, every day after the payout.
- The part that already belongs to your voters stays behind, so the next payout doesn't come up short.
- `voterpay plan` shows how much is ready for your vault.
- The guides explain what happens when there isn't enough money, and how to continue on a new machine.

## 0.1.0-beta.3 (2026-12-26)

You decide which wallet to pay from.

- The setup asks whether you want to pay straight from your validator wallet or from a separate one.
- With your validator wallet, you can keep using it yourself. Voterpay works around your own transactions.
- You get a clear message when you vote for yourself with the wallet you pay from.
- No more false alarm just before the deadline about money that can't be paid.

## 0.1.0-beta.2 (2026-12-26)

Much easier to install and use.

- One command installs Voterpay, checks what your machine needs and helps you set it up.
- You can type `voterpay` anywhere on your server, for example `voterpay status` or `voterpay update`.
- The installer makes a payout wallet for you, or uses one you already have.
- Telegram messages now also tell you when a payout is done.
- When one voter can't be found, everyone else still gets paid.
- When the network fee goes up during a payout, the next run repairs it.
- Reports are readable text on your screen. Scripts still get JSON.
- The guides are rewritten.

## 0.1.0-beta.1 (2026-12-26)

First beta version, for the public testnet.

- Pays daily and weekly intervals, in transfers of up to 256 voters.
- Compares each interval with the blocks of the relay before it signs a payment.
- Reports a wrong payout address before the first interval ends.
- Completes a batch that is only partly in the chain (`resign`, `abandon`).
- Stops the alarm for a known, final shortfall (`acknowledge`).
