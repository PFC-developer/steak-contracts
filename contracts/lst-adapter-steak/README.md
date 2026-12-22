# STEAK and bLUNA pricing adapter

Reports the `steak-hub` redemption estimate from its live `State`. STEAK and
bLUNA use the same code: deploy one instance per market, with its own `hub` and `token`. Setup fails
unless the hub's `Config` names that token and stakes uluna. That catches a wrong pair, not a fake
hub, so still verify the hub's address before approving a market.

It is query-only. Redemption is not supported: the hub's `WithdrawUnbondedAdmin` can pay the
converter without a receipt it can attribute.

## Pricing supply

The current hub's `total_usteak` includes swept shares already due for burning. The hub excludes
them when pricing redemptions, so dividing backing by total supply can materially understate
the value and weaken the converter's 95% sale floor.

The adapter recovers the effective integer supply from the hub's rounded `exchange_rate`.
For backing `B`, rate atomics `q` and effective supply `S`, the hub reports
`q = floor(B × 10^18 / S)`. Thus:

```
floor(B × 10^18 / (q + 1)) + 1 <= S <= floor(B × 10^18 / q)
```

Intersect that range with `1..=total_usteak`. Only a single possible integer supply permits a
quote. Zero rates, inconsistent responses and ambiguous supplies fail closed. The value is then
`floor(amount × B / S)`, using wide integer arithmetic; multiplying by the rounded rate could
lose one uluna. This uses the existing interface, including bLUNA's 3.0.16 response.

## Qualification notes

The 3.0.16 bLUNA hub sums delegations only to listed validators. Qualification must verify that
this does not omit backing relevant to redemption. A lower estimate weakens the sale floor;
it is not a conservative protection for the seller.

Unharvested rewards are also excluded, so qualification must bound the understatement by one
harvest interval.
