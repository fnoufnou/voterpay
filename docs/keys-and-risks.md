# Keys and risks

Voterpay handles your money and your promise to your voters, so take five minutes for this page.

## Where to install it

Your validator's own machine works fine and is the least hassle. With a separate server or container, a break-in on one machine doesn't give away the other. It's your call.

Your validator has a consensus key to sign blocks. That key can't pay anyone, so Voterpay doesn't need it. To pay, it needs the 24 words of the wallet that holds the money.

IceRoot's own guide says that the wallet key doesn't belong on a node. If you pay from your validator wallet on your validator's machine, you choose convenience over that advice. Voterpay runs as its own user and encrypts the key, but someone with full control of the machine can get to it.

## Keeping your keys safe

- Paying from your validator wallet? Use a vault. Your rewards then leave the machine every day, and what isn't there can't be stolen.
- Check the address of your vault carefully. What goes to a wrong address is gone.
- Using a separate wallet? Keep a few payouts' worth of ROOT in it. Without automatic top-up, that's the most you can lose.
- Automatic top-up puts the key of your validator wallet on this machine too, so the first tip applies as well.
- Your key files are encrypted, but the passphrase is on the same machine. That protects a copy that ends up somewhere else. It doesn't stop someone who has full access to the machine.
- Keep your 24 words on paper, away from any computer. Nobody who helps you will ever need them, so never share them or put them in an issue.
- Use a separate payout wallet for Voterpay only. Sending something else from it can block a payout. Your validator wallet doesn't have this problem.

## What Voterpay catches for you

- After a crash or reboot, it continues with the same transfers. Nobody is paid twice.
- If your indexer asks for more than you promised, or forgets what you already paid, no money moves until you've had a look.
- If one voter can't be found, everyone else still gets paid and you hear about the rest.
- If you announced the wrong payout address, you find out before the first payout is due.

## What it can't catch

- **An indexer that divides the money wrongly.** Voterpay checks the total, but not each voter's part. Use your own indexer.
- **A relay that lies about blocks.** The check on the total depends on it, so use your own relay too.
- **Losing Voterpay's memory.** If `/var/lib/voterpay` is gone, Voterpay asks the indexer again who has been paid. Wait at least 120 blocks before you start it, so that nothing is still on its way.
- **Paying too late.** Once the time for an interval is up, a missed payout can't be repaired and stays visible to everyone.

## On the way to mainnet

Voterpay is a beta without an independent security review, and it comes without warranty. Before we'd recommend it for mainnet:

- several validators should have used it on the testnet for a while
- someone other than the maker should have reviewed the code
- it should be built and tested against the mainnet release

To our knowledge, the IceRoot team is planning its own payout tool. Once that's out, compare the two and use what suits you best.
