# PR #25 follow-up review (22 December 2026)

Reviewed the converter and adapter changes from base `aa8e15d4646aae9385e4150fa4fbb432d164cbb5` through PR head `54f1d16b7173c3380af3fdb55d47599dd0e76b3f`, then verified the correction included with this report. The review included the newer adapter token checks and owner `SetPricing` action, as well as the original intake, quote, arithmetic, reply, accounting, ownership and migration paths.

One additional correctness issue was reproduced and fixed. No additional exploitable security vulnerability was confirmed within the trust assumptions below. This is a source and local-test review, not production deployment qualification.

## Fixed: P2 — rounded belief price rejects qualifying swaps

In [sale.rs](../../contracts/lst-to-xluna/src/sale.rs), `Decimal::checked_from_ratio(R, simulated_return)` rounded the advisory price down. Astroport inverts that price to calculate its expected return, so truncation could make its expectation exceed the simulation. The pair could reject a fill that met the converter's exact minimum, including an unchanged quote at zero tolerance.

Reproduction: sell `R = 99,500` input units for a simulated `1,000,000,000,001` uluna. The truncated belief price is `0.000000099499999999`, making the pair expect `1,000,000,000,010` uluna. At zero tolerance it rejects the simulated output itself. Unequal token precisions make such base-unit ratios possible. This is an availability/correctness defect; the transaction reverts rather than losing holder funds.

The spread calculation was checked against Astroport's [PCL helper](https://github.com/astroport-fi/astroport-core/blob/main/packages/astroport_pcl_common/src/utils.rs) and [PCL swap caller](https://github.com/astroport-fi/astroport-core/blob/main/contracts/pair_concentrated/src/contract.rs), inspected on 22 December 2026. The caller applies that check to the net return. This comparison does not verify the bytecode of a deployed pair.

The fix computes `ceil(R * 10^18 / simulated_return)` with checked wide arithmetic before constructing the Decimal. Its inverse cannot increase the expected return above the simulation. The converter still independently measures the actual uluna delta and enforces the stricter of the issuer floor and signed quote bound.

The regression failed before the fix and passed afterward. It covers both native and CW20 message paths, zero and 50 bps tolerance, equality at the minimum, and rejection one uluna below it. Arithmetic tests also cover exact ratios, sub-atom positive prices, maximum-sized inputs, overflow and a zero denominator. These tests exercise the converter messages and the pair's arithmetic; they do not execute a deployed Astroport contract.

## Security checks

| Area | Result and boundary |
| --- | --- |
| Ownership and pricing | `SetPricing` is reached through owner authorization or chain sudo. It advances the signed terms version and preserves pause and module-fault state. Existing quotes cannot regain validity by toggling pricing off and on. |
| Adapter setup and upgrades | Both adapters check the hub's configured receipt token at instantiation; STEAK also checks the bond denom. Registration checks approved adapter code and asset identity; pricing rejects a changed adapter code ID. Authenticity and later upgrades of the hub, token and pair remain deployment trust assumptions. |
| Intake and callbacks | CW20 intake requires the registered token caller; native intake requires exactly one registered coin. Deadlines, signed terms and minima are checked. Every execute path is blocked while an operation is active, and reply IDs must match its phase. |
| Proceeds and mint accounting | Swap and mint credits use operation-specific balance deltas; pre-existing funds cannot fill a shortfall. The xLUNA baseline is refreshed after the swap. Minimum payout and the conservative mint-value bound are enforced before fee accounting and holder payout. |
| Pledge binding | Missing, stale, mismatched and invalid required data fail closed. The rc7 implementation and its validation are recorded separately in the [binding evidence](2026-12-22-pledge-rc7-binding.md). |
| Migration and custody | Migration checks chain, contract identity/version and absence of an active operation. Plan 1 has no treasury withdrawal path; retained fees remain in custody until later functionality is implemented. |

Assumptions: chain execution and governance are trusted; the selected token implements its qualified transfer behavior; the approved adapter, issuer and Astroport pair represent their qualified implementations; the owner selects and qualifies the intended market. The setup checks do not establish those implementations' authenticity or future upgrade safety.

## Validation

- `cargo test --locked --all`: 365 tests passed, including 137 converter tests and 23 adapter tests.
- `cargo clippy --locked --all --all-targets -- -D warnings`: passed.
- `cargo +nightly-2024-10-14 fmt -- --check`: passed.
- `CARGO_NET_OFFLINE=true just check-xluna`: all three Rust 1.78 Wasm builds passed `cosmwasm-check`; each has at most 42 locals per function, below the limit of 100.
- The Docker optimizer result recorded in the PR remains from `fab1c45`; it was not rerun for this correction.

## Limits and remaining qualification

No actual converter transaction was submitted. The compiled converter still needs the intended Astroport pair and rc7 Pledge application exercised through swap, deposit and payout; a forced post-deposit failure must demonstrate whole-transaction rollback; and complete-route gas must be measured at representative maximum pool conditions. Preview cache isolation and unit-test errors do not establish that cross-contract rollback evidence.

The pinned Eris 1.8.0 source revision `ad7c0cf` was not available in the local Eris checkout used for this review, which is version 1.5.0. It was checked separately the same day from `erisprotocol/contracts-terra`: the hub crate is 1.8.0, `State` returns the fields the adapter reads, and both its rate and `compute_unbond_amount` use total delegations over total supply, as the adapter does. The deployed code hash has not been compared with that source. Hub/token/pair qualification and upgrade controls remain necessary before activation.
