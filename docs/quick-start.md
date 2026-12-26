# Quick start

Setting up takes about fifteen minutes. After that you wait for the network: with a daily share, your first payout follows two to three days after you announce it.

## Before you start

Make sure you have:

- a registered validator on the testnet
- your own relay and indexer, running Heartwood Core v0.2.2 or a compatible release
- a Linux machine with systemd and 3 GB of free disk space that can reach both
- the 24 words of your validator wallet if you want to pay straight from it, or pen and paper for a new payout wallet

Your validator's own machine is fine, and so is a separate server or container. [Keys and risks](keys-and-risks.md#where-to-install-it) tells you the difference.

If your relay and indexer are on another machine, let this one reach their API ports (17669 and 17670 on the testnet). Keep that connection on a private network, because the traffic isn't encrypted.

## 1. Run the installer

```sh
curl -fsSL https://raw.githubusercontent.com/fnoufnou/voterpay/main/install.sh | sudo bash
```

It asks you for:

- the addresses of your relay and indexer, which it tests right away
- the name of your validator
- which wallet to pay from: straight from your validator wallet, or from a separate one that it makes for you
- automatic top-ups, if you chose a separate wallet
- the address of your vault, if you want what's left to go to a wallet of your own every day
- a Telegram bot, if you want messages on your phone

Did something go wrong halfway, or did you change your mind? Type `voterpay setup` to go through the questions again. It keeps what you already filled in.

## 2. Announce your share

The installer ends with the address you pay from. You can always look it up again with `voterpay address`.

Now open your validator wallet and send a `SHARE_DECLARE` with that address as the payout address. Did you already announce your share with the same address? Then skip this step.

**Double-check the address if you use a separate wallet.** It's easy to fill in your validator's own address, and then your payouts don't count. You can correct it with a new announcement, but that takes at least 24 hours to kick in, so you'd miss your first interval.

## 3. Fill the payout wallet

Paying from your validator wallet, or using automatic top-ups? Then you can skip this step.

Otherwise, send enough ROOT for about three payouts, plus a little for the fees. As a guide: paying 340 voters costs around 0.3 ROOT in fees.

## 4. Check that you're ready

```sh
voterpay status
```

If it says nothing about your payout address, you're all set.

## What happens next

Your share starts at the first interval that begins at least 24 hours after your announcement. When that interval ends, Voterpay pays your voters within a few hours. You don't have to do anything.

You have one full interval to pay, so there's time to fix things if something is wrong. After that the result is final and everyone can see it.

Curious? Use `voterpay plan` to see what's still owed. After a good payout it says `0 ROOT`.

## Removing Voterpay

Pay your voters first, and make sure you still have the 24 words of the wallet you pay from. Then switch it off with `voterpay stop`. As long as you leave the files in place, `voterpay start` picks up where you left off.
