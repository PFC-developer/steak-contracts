# STEAK and bLUNA pricing adapter

Reports what a `steak-hub` would pay to redeem its LST, from the hub's live `State`. STEAK and
bLUNA use the same code: deploy one instance per market, with its own `hub` and `token`. The
adapter does not check that the hub issues that token, so verify the pair before approving a market.

It is query-only. Redemption is not supported: the hub's `WithdrawUnbondedAdmin` can pay the
converter without a receipt it can attribute.

## Qualification notes

Both effects below can only understate the value, which lowers the converter's sale floor. The
holder's quote bound and signed minimum still apply.

- **Swept shares (current hub).** `total_usteak` includes swept shares that are due to be burned,
  while the hub prices without them.
- **Unlisted validators (3.0.16, bLUNA).** That version has no swept shares, but sums delegations
  only to the validators it lists.

Unharvested rewards are also excluded, so qualification must bound the understatement by one
harvest interval.
