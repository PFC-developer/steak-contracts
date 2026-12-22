# Local converter rehearsal (22 December 2026)

The compiled converter ran against the real Pledge liquid staking module and the Eris, bLUNA and Astroport contracts deployed on mainnet, on a private chain. Every check passed. Two findings need attention before launch: at today's mainnet prices no sale would meet the 99% floor, and a full pool's quote needs more query gas than nodes allow by default.

This was not run on Pledge-2.

## Setup

- Node: `terrad` v2.23.3-rc7 built from Pledge `5b3f80826dea403c1b36b48152b9bdbf6355b9f2`, chain ID `pledgeway-rehearsal-1`, block gas limit 100,000,000 as on phoenix-1. One validator signs. The others exist as bonded stake, and the pool holds a position with each.
- Converter and adapters: `just optimize` at `3b67185`. SHA-256: converter `b06b24ebcd65f7a067332bda51d05a1525a8c57d6b1c3cc32e9abbf35cefa680`, Eris adapter `2ee7ba3ba0b3a2e7b4d0df2ed57494c91a17077d737154ea0ecbdc975e9125a3`, STEAK adapter `99ca573a6b3cb199c96a63bbec368b177f59c27c82b1dc1cacfc7713a6a03a8c`.
- Mainnet contracts: downloaded and hash-checked by `scripts/rehearsal/fetch-mainnet-wasm`. bLUNA's hub (code 3116) has a function with 102 locals, so it can no longer be uploaded. The script loads the mainnet code through genesis, as a fork would.
- Each run sells 1,000 LST. The local pools were created close to redemption value, so that sales qualify.

## Results

These passed for ampLUNA (Eris hub, concentrated pair) and bLUNA (steak-hub 3.0.16, stable pair), with 1 and 32 validators.

| Check | Result |
| --- | --- |
| Sale | The holder received exactly the xLUNA previewed by the quote. The converter kept exactly both fees and no xLUNA, and its books matched its balances. |
| Signed minimum one unit above the preview | Refused, nothing changed |
| Quote made stale by another seller | Refused, nothing changed |
| Converter forced to fail after the deposit minted | Refused, nothing changed. The error names the amount that had been minted. |
| Out of gas after the deposit | Refused, nothing changed |
| Sale with rewards waiting at every validator | Rewards compounded first, and the payout still matched the preview |

"Nothing changed" compares bank and LST balances of the holder, converter and pair, all converter and pair state, the pool, its delegations and the xLUNA supply. The forced failure uses a converter whose last check always fails (`scripts/rehearsal/build-faulty-converter`). The unmodified converter has no known way to fail there without an earlier check refusing first.

### Gas

| Validators | Sale | Sale with rewards waiting |
| --- | --- | --- |
| 1 | 1.8 million | 2.3 million |
| 32 (the module's default maximum) | 8.2 million | 11.1 million, 11% of a block |

Figures are the higher of the two markets.

## Findings

1. **No sale qualifies at mainnet prices.** At phoenix-1 height 24,318,457, a small ampLUNA sale returned 97.7% of redemption value, and a small bLUNA sale 93.3%. Larger sales return less. The converter requires 99%, fixed in the code by the spec. bLUNA's factory pair is a small stable pool (about 4,600 bLUNA and 34,000 LUNA), and 1,000 bLUNA returns 87%. Prices move, so this is a snapshot.
2. **Quotes need a higher query gas limit.** With 32 validators and rewards waiting, a quote needs between 4 and 5 million gas. A node's default `query_gas_limit` is 3,000,000, so it refuses. Nodes that serve quotes need the limit raised. Conversions are not affected.

## Not covered

- Pledge-2: its installed version, pool, live pairs and hubs.
- Paused or disabled deposits, the pool and epoch caps, and slashing, on a running chain.
- bLUNA and ampLUNA hubs with a long history of batches, and the current STEAK hub.
- More than 32 validators.

## Repeat it

```sh
just optimize
scripts/rehearsal/fetch-mainnet-wasm DIRECTORY
scripts/rehearsal/build-faulty-converter FAULTY.wasm
scripts/rehearsal/check-xluna-local TERRAD DIRECTORY artifacts FAULTY.wasm --validators 32
```

Build `TERRAD` with `scripts/build-pledge network-daemon` in a Pledge checkout.
