# For voters: check your payment

You do not have to trust the validator. The network's indexer measures all payments, and all can read it.

Fill in the validator's name and your address:

```sh
curl -s https://api-testnet.iceroot.com/indexer/api/validator/sharing \
  -H 'Content-Type: application/json' \
  -d '{"network_identifier":{"blockchain":"iceroot","network":"testnet"},
       "validator_identifier":{"name":"VALIDATOR"},"voter":"YOUR_ADDRESS","limit":7}'
```

Each item in `intervals` is one day or one week:

- `voter.expected` is what the validator owed you.
- `voter.credited` is what you got in time.
- `state` is `settling` while the validator can still pay, and `closed` after that.
- `shortfall` is the amount that the validator did not pay to all voters together.

Divide an amount by 10^18 to get ROOT.

A payment for a daily interval normally comes some hours after the interval ends. The validator has one full interval to pay.

A declared share is a promise. The network does not force the validator to pay it. Look at the closed intervals of a validator before you vote.
