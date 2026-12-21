# Unbond requests naming another address merge per batch (Pledge-2, 21 December 2026)

Question: can strangers inflate the number of unbonding requests a beneficiary holds, making its `WithdrawUnbonded` scan unbounded (spec `specs/lst-to-xluna.md`, "Issuer readiness" and "Batch accounting and bounded work")?

Answer: no. Both hubs key requests by (batch, beneficiary) and add new requests to the existing entry. A beneficiary holds at most one entry per batch, and a new batch opens at most once per epoch.

## Local unit tests

`contracts/hub/src/testing/unbond_bound.rs` (hub 3.0.23):

- 200 strangers plus the beneficiary in one batch leave one entry.
- 600 requests over 30 batches leave 30 entries.
- After withdrawal only unmatured batches keep entries.
- Exception: a request whose share of a written-down batch rounds to 0 uluna is kept (`dust_ids`). Still at most one per batch. This applies to 3.0.23 only: the `steak-hub` 3.0.16 source (`def0b49`) and the Eris 1.8.0 source delete such a request in a withdrawal that pays any other request. Deployed code hashes were not compared with either source.

## Live run on Pledge-2

Chain `pledgeway-rehearsal-1`, RPC `https://rpc.pledge-v2.pfc.zone`. The hubs are the forked mainnet contracts.

| | bLUNA | ampLUNA |
| --- | --- | --- |
| Hub | `terra1l2nd99yze5fszmhl5svyh5fky9wm4nz4etlgnztfu4e8809gd52q04n3ea` (`steak-hub` 3.0.16, code 3116) | `terra10788fkzah89xrdm27zkj5yvhj9x3494lxawzm5qq3vvxcqz2yzaqyd3enk` (`eris-staking-hub` 1.8.0, code 2726) |
| Token acquired by | `bond` 2 LUNA per sender | Astroport swap of 3 LUNA per sender. Eris `bond` fails on the fork ("validator does not exist"): its whitelist names mainnet validators the fork replaced |
| Requests | 9 (3 senders × 3 rounds, 100,000 units each, `receiver` = target) | 9, same pattern |
| Heights | 24,303,828 to 24,303,836 | 24,303,845 to 24,303,853 |
| Target entries after | `[{id 383, 100,000}, {id 384, 800,000}]` | `[{id 524, 100,000}, {id 525, 800,000}]` |
| Gas per queue | 243.5k flat; first request 843.6k, because it also submitted the waiting batch | 243.6k flat; first request 634.2k (submission) |

In both hubs the first request landed in the waiting batch and submitted it, and the remaining eight merged into the next batch.

Accounts:

| Role | Address |
| --- | --- |
| Target | `terra1482qad5rcqcsl36202fhugpw9wc5qxe0gh2z92` |
| Senders | `terra15qzm36z7rsjh7ylvzseg3lvuy4hg5uqytzf2c6`, `terra1jmy9sn5wvuelnvxs6dcyu7af9wptjqumagcn9n`, `terra1ey3wmmjtcwgv3c6me9hklqt88mtcgqhqmxph4y` |
| Funded by | Rehearsal reserve account (tx `98DF1E39…E5AC`, height 24,303,818) |

The keys are in a scratch test keyring and are disposable.

## Still open

- Withdrawal cost. Batches 383 and 524 mature after the 21-day unbonding period, around 11 January 2027; 384 and 525 follow after their submission. Then measure the target's `withdraw_unbonded` gas and the entries left.
- Eris `bond` and future batch submissions on the fork depend on its validator whitelist. That is a fork artefact, not hub behaviour.
