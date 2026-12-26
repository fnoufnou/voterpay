# Quick start

You need approximately one hour. The first payment comes at least two days after your declaration.

## 1. What you need

- A registered validator on the testnet.
- A Linux machine with your own relay and your own indexer. Both must run Heartwood Core v0.2.2 or a compatible release. See `docs/operating.md` of Heartwood Core.
- A separate wallet account for the payouts. Do not use the validator account.

Do not run voterpay on the machine that has the consensus key of your validator.

## 2. Make the user and the directories

Do these steps as root.

```sh
useradd --system --home-dir /var/lib/voterpay --shell /usr/sbin/nologin voterpay
install -d -o voterpay -g voterpay -m 700 /etc/voterpay /etc/voterpay/network /var/lib/voterpay
install -m 755 target/release/voterpay /usr/local/bin/voterpay
```

Copy `network.json` and `milestones.json` from the `crypto` directory of your relay to `/etc/voterpay/network`. Copy them again after each update of your relay.

Copy `deploy/voterpay.example.json` to `/etc/voterpay/voterpay.json`. Fill in the name of your validator.

```sh
chown -R voterpay:voterpay /etc/voterpay
```

## 3. Make the key file

Make a new account in your wallet. Write down its address and its 24 words. Then put the words in a private file, and put a long passphrase in a second private file. Use an editor, so that the words do not go into the shell history.

```sh
install -o voterpay -g voterpay -m 600 /dev/null /etc/voterpay/payout.pass
install -o voterpay -g voterpay -m 600 /dev/null /etc/voterpay/phrase
nano /etc/voterpay/payout.pass
nano /etc/voterpay/phrase
runuser -u voterpay -- voterpay import --mnemonic-file /etc/voterpay/phrase --expect YOUR_PAYOUT_ADDRESS
shred -u /etc/voterpay/phrase
```

The command writes the key file only if the words make the address that you gave.

## 4. Declare the share

Show the payout address:

```sh
runuser -u voterpay -- voterpay address
```

Send `SHARE_DECLARE` from the validator account, with your wallet. Fill in this address as the payout address ("Paid from address").

**Make sure that this is the payout address, and not the validator address.** A payment from a different address does not count. You cannot repair this for the first interval, because a new declaration takes effect 24 hours later at the earliest.

Then check it:

```sh
runuser -u voterpay -- voterpay check
```

There must be no message about the payout address.

## 5. Put ROOT on the payout account

Send sufficient ROOT for three intervals, plus the fees. Fees are approximately 0.3 ROOT for 340 voters. As an alternative, use the [automatic top-up](scenarios.md#automatic-top-up).

## 6. Start the timer

```sh
cp deploy/voterpay.service deploy/voterpay.timer /etc/systemd/system/
systemctl daemon-reload
systemctl enable --now voterpay.timer
```

The service starts an alert unit when it needs you. To get the alerts in Telegram, install `deploy/voterpay-alert` in `/usr/local/bin`, copy `deploy/voterpay-alert.service` to `/etc/systemd/system`, and put the bot token and the chat ID in `/etc/voterpay/alert.env`. The script needs `curl` and `jq`. To use a different channel, replace the script.

## 7. When the first payment comes

1. The declaration takes effect at the first start of an interval that is at least 24 hours after its block.
2. The interval must end: one day later, or seven days later.
3. The first hourly run after a final block pays the voters.

You have one full interval to pay after the end. After that, the result is final.

Look at the first payment:

```sh
journalctl -u voterpay
runuser -u voterpay -- voterpay plan
```

After a good payment, `plan` shows `"owed_total": "0 ROOT"`.
