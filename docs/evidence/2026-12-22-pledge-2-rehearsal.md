# Pledge-2 converter rehearsal (22 December 2026)

The optimized converter sold ampLUNA for xLUNA on Pledge-2, through the live hub, Astroport pair and Pledge pool. Every check passed. This covers sales only, with a small pool.

## Setup

- Chain `pledgeway-rehearsal-1`, `v2.23.3-rc7` at `5ced1c4b7cd46ab93c16fc2a19f0267dd892eb78`. Its source tree is identical to `5b3f8082`, used in the [local rehearsal](2026-12-22-local-rehearsal.md).
- Contracts: `just optimize` at `4d2216e`. The code hashes on chain match that build and the local rehearsal.
- Proposal 4874 added the seven bonded validators to the pool with equal weight, and let the test account upload code. The roster became active at the epoch that opened at 22:44 UTC.
- The test account is owner and treasury, the governance module is governance, and the minimum pool backing is 100 LUNA. These are rehearsal values. The pool was seeded with 1,000 LUNA. The treasury setting, which nothing used, was removed after this run.
- Script: `scripts/rehearsal/check-xluna-pledge2`.

| Contract | Code | Address |
| --- | --- | --- |
| Converter | 4130 | `terra1ltm3y9n5a2lc5hwyv2tmedt9m9uydzx4jvg4zpyyqv9qhwphpt4q5p8t8c` |
| ampLUNA adapter | 4128 | `terra19uprr8s5fl8v5mv0g933389wpduevn8cs32c30axlgtrw6dp8uzq45v8er` |
| bLUNA adapter | 4129 | `terra1rhy756mf37azlewyxs28dkzammrk6j7w2qyrlfl9fsl5r2cu2arqrv38h8` |
| Converter built to fail after the deposit, now paused | 4131 | `terra15ulfycl9xmqq3jlv8f6yxkvrq3cza4undcn57s2drkj8rkt6sa9sdd979d` |

## Results

| Check | Height | Gas | Result |
| --- | --- | --- | --- |
| Sell 200 ampLUNA | 24313632 | 5,912,216 | 501.315413 LUNA (99.17% of redemption), 498.808240 xLUNA |
| Signed minimum too high | 24313637 | 2,537,358 | Refused, nothing changed |
| Signed quote 1% above the market | 24313641 | 2,537,435 | Refused, nothing changed |
| Wrong terms version | 24313646 | 217,574 | Refused, nothing changed |
| Forced failure after the deposit minted | 24313651 | 6,792,473 | Refused, nothing changed |
| Out of gas late in the transaction | 24313656 | 6,792,993 | Failed, nothing changed |
| Sell 200 ampLUNA again | 24313661 | 6,845,684 | 501.252634 LUNA (99.16%), 498.742907 xLUNA |
| Sell 10 bLUNA, signing a low quote | 24313667 | 892,013 | Refused by the 95% floor, nothing changed |

For each sale, the holder's xLUNA, the 0.5% fee in each asset and the converter's balances matched the event exactly. "Nothing changed" compares the failing block with the one before it: the account's LST and xLUNA, the converter's balances and state, the pair's reserves, and the pool's backing and supply. The account still pays the transaction fee.

## Findings

1. **Holders must sign `suggested_min_xluna`, not `previewed_x`.** Rewards raised the pool's rate between quote and sale, so the sales paid 198 and 197 uxluna less than previewed, about 0.4 parts per million. Signing the preview itself would have failed both. The script signed the suggested minimum, and both succeeded.
2. **Five of the seven validators receive deposits.** Pledge admits a validator only if it ranks at least `entry_margin` (2) places inside the active set, which has seven slots here. This is the module's rule, not a converter fault.

## Not covered

- A pool with stake at 32 validators, and rewards waiting at each of them. The local rehearsal covers both.
- The query gas limit a full pool's quote needs. The public node answered quotes for this small pool.
- A real bLUNA sale: it returned about 93.3% of redemption value, below the floor.
- Redemption, fee management and claims, which are not built yet.
