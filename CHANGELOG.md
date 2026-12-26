# Changelog

## 0.1.0-beta.1 (2026-12-26)

First beta version, for the public testnet.

- Pays daily and weekly intervals, in transfers of up to 256 voters.
- Compares each interval with the blocks of the relay before it signs a payment.
- Reports a wrong payout address before the first interval ends.
- Completes a batch that is only partly in the chain (`resign`, `abandon`).
- Stops the alarm for a known, final shortfall (`acknowledge`).
