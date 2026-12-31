# Quick start

Setting up takes about fifteen minutes. After that you wait for the network: with a daily share, your first payout follows two to three days after you announce it.

## Before you start

Make sure you have:

- a registered validator on the testnet
- the relay that your validator uses, running Heartwood Core v0.2.3 or a compatible release
- Ubuntu 24.04 or Debian 13, with 3 GB of free disk space
- the 24 words of your validator wallet

Your validator's own machine is the easiest place. Voterpay reads your relay through its API. With a relay on the same machine, that works right away.

### Is your relay on another machine?

Many validators keep the machine that makes the blocks separate, with a relay in front of it. By default, a relay's API answers only on its own machine. Open it for this one machine:

1. Give the API the private address of the relay, in the `heartwood-api` entry under the `relay` profile of its `app.json` (usually `~/.config/heartwood/testnet/app.json` of the user that runs the relay):

   ```json
   {"package": "heartwood-api", "options": {"server": {"http": {"host": "192.0.2.10"}}}}
   ```

2. Let the firewall of the relay accept port 17669 only from the machine with Voterpay, here `192.0.2.20`. With `ufw`, that's one line. No firewall on the relay yet? [Set one up first](https://docs.iceroot.com/validators/hardening/#firewall-each-host), because otherwise your whole network can reach the API.

   ```sh
   sudo ufw allow from 192.0.2.20 to any port 17669 proto tcp
   ```

3. Restart the relay. Is it the only relay your validator connects to? Do it right after your validator made a block, so that you don't miss the next one.
4. Run the installer. On your validator's machine it finds this address by itself. Elsewhere you fill it in, here `192.0.2.10:17669`.

Do you have something else on the relay's machine that uses `127.0.0.1:17669`, such as a monitor? Give it the new address too.

IceRoot advises to keep this API closed on a validator's relay, so open it for exactly this one machine and never to the internet. The connection isn't encrypted, so use a private network or a VPN. Your validator's own machine opens no ports for this.

## 1. Run the installer

```sh
curl -fsSL https://raw.githubusercontent.com/fnoufnou/voterpay/v0.1.0-beta.11/install.sh | sudo bash
```

Logged in as root? Leave out `sudo`.

It asks you for:

- the address of your relay (press Enter for the one it found), which it tests right away
- the address of the indexer (press Enter for the one it found)
- the name of your validator
- how you want to pay (press Enter for a payout wallet that Voterpay refills) and the 24 words of your validator wallet
- the address of your vault, if you want what's left to go to a wallet of your own every day
- a Telegram bot, if you want messages on your phone
- the address of a monitoring service, if you want to hear it when this machine is down
- a folder for [your payout page](../portal/README.md), if you want one on your website

Did something go wrong halfway, or did you change your mind? Type `voterpay setup` to go through the questions again. It keeps what you already filled in.

## 2. Announce your share

Your voters only count on a share that you announce on the network. IceRoot has its own transaction for that, `SHARE_DECLARE`. It costs 25 ROOT plus a small fee.

Open your validator wallet in IceRoot Desktop Wallet, choose **More → Validator profile** and declare your reward share ([IceRoot's guide](https://docs.iceroot.com/wallets/desktop/#validator-actions)). You fill in:

- the percentage for your voters
- how often you pay: every day or every 7 days
- the payout address, which the installer shows at the end and `voterpay address` shows any time

Did you already announce your share with the same address? Then skip this step.

**Double-check the address.** Unless you pay straight from your validator wallet, it's the one of your payout wallet. It's easy to fill in your validator's own address, and then your payouts don't count. You can correct it with a new announcement, but that takes at least 24 hours to kick in, so you'd miss your first interval.

## 3. Only if you refill the payout wallet yourself

Send enough ROOT for about three payouts, plus a little for the fees. As a guide: paying 340 voters costs around 0.3 ROOT in fees.

## 4. Check that you're ready

```sh
voterpay status
```

It shows your promise and when your next payout is. If it says nothing about your payout address, you're all set.

## What happens next

Your share starts at the first interval that begins at least 24 hours after your announcement. When that interval ends, Voterpay pays your voters within a few hours. You don't have to do anything.

You have one full interval to pay, so there's time to fix things if something is wrong. After that the result is final and everyone can see it.

Curious? Use `voterpay plan` to see what's still owed. After a good payout it says `0 ROOT`.

## Removing Voterpay

Pay your voters first, and make sure you still have the 24 words of the wallet you pay from. Then switch it off with `voterpay stop`. As long as you leave the files in place, `voterpay start` picks up where you left off.
