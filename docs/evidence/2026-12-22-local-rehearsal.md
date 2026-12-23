# Local converter rehearsal (22 December 2026)

The compiled converter ran against the real Pledge liquid staking module and the Eris, bLUNA and Astroport contracts deployed on mainnet, on a private chain. Every check passed. The first run, with a 99% sale floor, showed that no sale would have qualified at that day's mainnet prices. The floor was then lowered to 95% and the rehearsal repeated; the results below are from that second run. Before launch, note that bLUNA still does not qualify at mainnet prices, and that a full pool's quote needs more query gas than nodes allow by default.

This was not run on Pledge-2.

## Setup

- Node: `terrad` v2.23.3-rc7 built from Pledge `5b3f80826dea403c1b36b48152b9bdbf6355b9f2`, chain ID `pledgeway-rehearsal-1`, block gas limit 100,000,000 as on phoenix-1. One validator signs. The others exist as bonded stake, and the pool holds a position with each.
- Converter and adapters: `just optimize` at `64c2ed8`. SHA-256: converter `2c5c48625b83cd71526a625bddb0279421fa890ff308afc215c8b460ad7fd640`, Eris adapter `2ee7ba3ba0b3a2e7b4d0df2ed57494c91a17077d737154ea0ecbdc975e9125a3`, STEAK adapter `99ca573a6b3cb199c96a63bbec368b177f59c27c82b1dc1cacfc7713a6a03a8c`.
- Mainnet contracts: downloaded and hash-checked by `scripts/rehearsal/fetch-mainnet-wasm`. bLUNA's hub (code 3116) has a function with 102 locals, so it can no longer be uploaded. The script loads the mainnet code through genesis, as a fork would.
- Each run sells 1,000 LST. The ampLUNA pool is priced so that sales return about 97.6% of redemption value, as on mainnet. The bLUNA pool is priced at redemption value, because at its mainnet price every sale would be refused.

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

1. **bLUNA does not qualify at mainnet prices.** At phoenix-1 height 24,318,457, a small bLUNA sale returned 93.3% of redemption value and 1,000 bLUNA returned 87%, below the 95% floor. Its factory pair is a small stable pool, with about 4,600 bLUNA and 34,000 LUNA. A small ampLUNA sale returned 97.7% and 10,000 ampLUNA 97.4%, which qualify; 100,000 returned 94.8%, which does not. Prices move, so this is a snapshot.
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
