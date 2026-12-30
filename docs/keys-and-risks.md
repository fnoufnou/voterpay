# Keys and risks

Voterpay handles your money and your promise to your voters, so take five minutes for this page.

## Where to install it

Your validator's own machine works fine and is the least hassle. A separate server or container works too.

Your validator has a consensus key to sign blocks. That key can't pay anyone, so Voterpay doesn't need it. To pay, it needs the 24 words of the wallet that holds the money.

**Know this before you choose.** IceRoot's advice is to [keep the key of your validator wallet off every server](https://docs.iceroot.com/validators/hardening/#separate-the-keys), because someone who gets full control of a machine can take the wallets on it. Voterpay needs that key to refill your payout wallet, or to pay straight from your validator wallet, so both differ from that advice: more convenience, a bit more risk. A relay in front of your validator, a vault and an up-to-date system keep that risk small. If you refill the payout wallet yourself, you follow the advice.

## How this compares to IceRoot's documentation

IceRoot describes what is measured and leaves most of the payout itself to you. It hasn't reviewed or approved Voterpay.

| Topic | IceRoot's documentation | Voterpay |
|---|---|---|
| Paying your voters | [From the announced address, within the interval or the one after it](https://docs.iceroot.com/reference/whitepaper/#reward-sharing) | The same |
| Interval | [1 or 7 days](https://docs.iceroot.com/reference/whitepaper/#reward-sharing) | The same |
| Size of a transfer | [Up to 256 recipients](https://docs.iceroot.com/reference/whitepaper/#reward-sharing) | The same |
| Consensus key | [Only on the machine that makes the blocks](https://docs.iceroot.com/validators/hardening/#separate-the-keys) | Never asked for or used |
| Key of your validator wallet | [Off every server](https://docs.iceroot.com/validators/hardening/#separate-the-keys) | Differs by default. The same if you refill the payout wallet yourself |
| API of a validator's relay | [Only reachable from the relay machine itself](https://docs.iceroot.com/validators/hardening/) | The same with the relay on the same machine. Differs if you open it for a Voterpay on another machine |

## Keeping your keys safe

- Does Voterpay have the key of your validator wallet? Use a vault. Your rewards then leave the machine every day, and what isn't there can't be stolen.
- Check the address of your vault carefully. What goes to a wrong address is gone.
- Refilling the payout wallet yourself? Keep a few payouts' worth of ROOT in it, not more.
- Keep your 24 words on paper, away from any computer. Nobody who helps you will ever need them, so never share them or put them in an issue.
- Use the payout wallet for Voterpay only. Sending something else from it can block a payout. Your validator wallet doesn't have this problem.

## What Voterpay catches for you

- After a crash or reboot, it continues with the same transfers. Nobody is paid twice.
- If your indexer asks for more than you promised, or forgets what you already paid, no money moves until you've had a look.
- If one voter can't be found, everyone else still gets paid and you hear about the rest.
- If you announced the wrong payout address, you find out before the first payout is due.

## What it can't catch

- **An indexer that divides the money wrongly.** Voterpay checks the total against your own relay, but not each voter's part. So if the indexer is wrong, the share of one or two intervals can go to the wrong voters. It can never ask for more than you promised. By default this is IceRoot's public indexer, and you can use your own.
- **A relay that lies about blocks.** The check on the total depends on it, so Voterpay only accepts a relay of your own.
- **Losing Voterpay's memory.** If `/var/lib/voterpay` is gone, Voterpay asks the indexer again who has been paid. Wait at least 120 blocks before you start it, so that nothing is still on its way.
- **Paying too late.** Once the time for an interval is up, a missed payout can't be repaired and stays visible to everyone.

## On the way to mainnet

Voterpay is a beta without an independent security review, and it comes without warranty. Before we'd recommend it for mainnet:

- several validators should have used it on the testnet for a while
- someone other than the maker should have reviewed the code
- it should be built and tested against the mainnet release

To our knowledge, the IceRoot team is planning its own payout tool. Once that's out, compare the two and use what suits you best.
