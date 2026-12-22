# Pledge rc7 converter binding verification (22 December 2026)

Pledge rc7 supplies the two Wasm queries required by the LST to xLUNA converter. The earlier finding that these queries were missing is closed for the source revision below. Production deployment remains subject to the converter integration and gas checks listed at the end.

## Revisions and scope

- Converter reviewed: `76a114e4eae6118d41dd37a5fa9ffaf908163394` in steak-contracts PR #25, including the STEAK effective-supply pricing fix.
- Pledge release source: [`release/rc7-from-core-39` at `5b3f80826dea403c1b36b48152b9bdbf6355b9f2`](https://github.com/PFC-Validator/pledge/commit/5b3f80826dea403c1b36b48152b9bdbf6355b9f2).
- Local Pledge test checkout: `prep/v2.23.3-rc7` at `d296513665ed0bd96cc6675a71fa2dcedae6db9e`, with no tracked modifications. Comparing its query proto, Wasm allowlist, deposit implementation, binding implementation and three binding test files with the release revision produced no differences.
- This was source inspection and application-fixture testing. It did not verify a release artifact, an installed rc7 node or a live converter transaction.

## Interface findings

The implementation matches the converter's [binding.proto](../../contracts/lst-to-xluna/proto/binding.proto):

| Requirement | rc7 evidence |
| --- | --- |
| Both query definitions and compatible field numbers/types | [query.proto](https://github.com/PFC-Validator/pledge/blob/5b3f80826dea403c1b36b48152b9bdbf6355b9f2/proto/phoenix/liquidstaking/v1/query.proto) defines `WasmSnapshot` and `DepositPreview`, including non-nullable embedded messages and plain strings for optional amounts. |
| Wasm access | [accepted_queries.go](https://github.com/PFC-Validator/pledge/blob/5b3f80826dea403c1b36b48152b9bdbf6355b9f2/app/custom_queriers/accepted_queries.go) allows both exact query paths. |
| Safe backing and complete pool snapshot | [wasm_binding.go](https://github.com/PFC-Validator/pledge/blob/5b3f80826dea403c1b36b48152b9bdbf6355b9f2/x/liquidstaking/keeper/wasm_binding.go) computes safe backing from exact rational backing and returns pool identity, supply, deposit status, capacity, rewards, epoch inputs and execution height. |
| Preview uses actual deposit calculations | The same implementation hypothetically funds the depositor in a discarded cache and invokes the real deposit routine. It captures requested shares before the epoch allowance check, exact post-compounding pricing and resulting backing/supply. |
| Refusals and gas | Module refusals retain their codes; epoch-limit code 8 includes requested shares. Preview inherits the caller's gas meter and discards its state and events. |

## Tests run and CI evidence

The following command passed locally on the Pledge checkout above, with six tests executed:

```sh
GOPROXY=off GOSUMDB=off go test ./x/liquidstaking/keeper \
  -run 'Test(Preview|BindingGasLimit|ContractReadsPoolRate|WasmPricingUsesExactRationals)' \
  -count=1 -v
```

- `TestWasmPricingUsesExactRationals`: safe backing and upward price rounding retain fractions that decimal conversion would erase.
- `TestPreviewCompoundsWithoutFundingOrCommitting`: unfunded preview, bootstrap, reward compounding, repeated-query agreement and comparison with a real keeper deposit. The shared helper checks unchanged tracked state, bond supply and event count.
- `TestPreviewRefusals`: headroom, pool cap, epoch limit, disabled deposits and pause; epoch refusal also agrees with an actual keeper deposit.
- `TestPreviewRejectsInvalidInputAndMissingState`: malformed or overflowing amounts and absent required state fail; zero receives a typed refusal.
- `TestBindingGasLimit`: queries consume gas and fail when the meter is insufficient; preview leaves tracked state unchanged.
- `TestContractReadsPoolRate`: actual Wasm reflect contracts exercise both query plugins, protobuf requests, JSON field encoding/defaults, successful preview and refusal responses. This uses reflect contracts, not the converter Wasm.

At release commit `5b3f808`, [CI run 51126141698](https://github.com/PFC-Validator/pledge/actions/runs/51126141698) passed its `Test Wasm queries and liquid staking` step, which runs `go test -mod=readonly ./app/custom_queriers ./x/liquidstaking/keeper`. The separate interchain E2E run also passed, but its PMF tests are not evidence of converter execution.

## Remaining deployment acceptance evidence

1. Verify the installed chain revision, pinned pool identity and query access, then execute the compiled converter with the intended Astroport pair through swap, Pledge deposit and holder payout. Compare the actual mint with that transaction's preview.
2. Force a converter post-deposit check to fail and verify rollback of the entire transaction: input transfer, swap, Pledge deposit/mint and converter accounting. Discarding a preview cache does not establish this transaction-level property.
3. Measure the complete conversion's gas, including all snapshots, previews, swap, deposit and payout, under representative maximum supported validator/position counts and reward conditions. Gas-meter enforcement is verified; a practical complete-route budget is not.

These are remaining integration checks, not observed failures in rc7. The converter's local sale tests still mock Pledge and manually update balances; they do not replace this rehearsal evidence.
