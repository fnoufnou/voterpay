# Keys and risks

## Keys

- The payout key can spend only what is on the payout account. Keep a small balance there.
- The key file is encrypted, but the passphrase is on the same machine. The encryption protects a copy of the key file. It does not protect against a person with access to the machine.
- The validator account key is necessary only for the automatic top-up. Without it, a stolen machine costs you the payout balance only.
- Never put the consensus key or the node key of your validator on this machine.
- Keep the 24 words offline. Never send them to a person or put them in an issue.

## What voterpay protects against

- A crash at any time: the signed transfers are on disk before they are sent.
- A voter that is missing from the list: nothing is paid.
- An indexer that asks for too much, or that forgets earlier payments: the relay's blocks and the payment record set the maximum.
- An indexer that shows different terms from the relay, when the current terms were already in force.

## What it does not protect against

- **A dishonest indexer that divides the correct total incorrectly.** voterpay checks the total of each interval, not the weight of each voter. Use your own indexer.
- **A dishonest relay.** The relay supplies the blocks for the check. Use your own relay.
- **Use of the payout key by another program.** This can block a batch. Use the key for voterpay only.
- **Loss of the state directory.** After a loss, voterpay reads all figures from the indexer again. Before you start it, make sure that no transfer from the payout account is waiting. Wait for 120 blocks if you are not sure.
- **A late payment.** After the window closes, a shortfall is final and stays visible. A later payment does not repair it.

## Before mainnet

At a minimum, these items are open:

- A second person must review the code.
- You must decide again if the validator account key can be on this machine.
- The tool must be built and tested against the mainnet release.

To our knowledge, the IceRoot team plans an official payout tool. When it is available, compare it with this tool first.
