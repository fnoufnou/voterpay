# For voters: check your payout

You don't have to take your validator's word for it. IceRoot's indexer keeps track of every payout, and anyone can look it up.

Does your validator have a payout page? Fill in your address there and you see everything at once.

Want to ask the indexer yourself? Fill in the name of the validator and your own address:

```sh
curl -s https://api-testnet.iceroot.com/indexer/api/validator/sharing \
  -H 'Content-Type: application/json' \
  -d '{"network_identifier":{"blockchain":"iceroot","network":"testnet"},
       "validator_identifier":{"name":"VALIDATOR"},"voter":"YOUR_ADDRESS","limit":7}'
```

You get a list of `intervals`, one for each day or week. This is what to look for:

- `voter.expected` is what you should get.
- `voter.credited` is what you got in time.
- `state` says `settling` while the validator can still pay, and `closed` when time is up.
- `shortfall` is what the validator still owed all voters together.

The amounts have 18 extra digits, so divide by 10^18 to get ROOT.

## When do I get paid?

Usually a few hours after the day or week ends. The validator has one more interval to pay, so don't worry if a daily payout takes until the next day.

## Is my share guaranteed?

No. A validator promises a share, but the network doesn't force anyone to pay it. Look at a validator's closed intervals before you vote. They show whether earlier promises were kept.
