# Keys and risks

Voterpay handles your money and your promise to your voters, so take five minutes for this page.

## Where to install it

Voterpay runs fine on your validator's node. A separate server or container is safer though: if someone breaks into one machine, they don't get the other.

Wherever you put it, Voterpay never needs the consensus key or node key of your validator. Don't give it those.

## Keeping your keys safe

- Keep only a few payouts' worth of ROOT in the payout wallet. That's the most you can lose if the machine is hacked and automatic top-up is off.
- Think twice about automatic top-up. It's convenient, but it puts the key of your validator wallet on this machine, and with it everything in that wallet.
- Your key files are encrypted, but the passphrase is on the same machine. That protects a copy that ends up somewhere else. It doesn't stop someone who has full access to the machine.
- Keep your 24 words on paper, away from any computer. Nobody who helps you will ever need them, so never share them or put them in an issue.
- Use the payout wallet for Voterpay only. Sending something else from it can block a payout.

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
