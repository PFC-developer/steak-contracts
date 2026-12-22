# LST to xLUNA Converter Implementation Plan

> **For executors:** Follow the approved Assay brief and the repository execution and review procedure. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build `contracts/lst-to-xluna`. Its first deliverable is the swap-only route: a holder sends a supported LST, the contract sells it through Astroport and deposits the LUNA into Pledge, and the holder receives native xLUNA in the same transaction.

**Architecture:**
- One converter contract holds all custody and accounting. Each issuer is reached through its own adapter contract. Adapters are query-only: they price the LST, and later plans extend them to build the issuer's messages. The converter checks an adapter's code ID against a list that only sudo can extend.
- Pledge is read through deterministic Stargate queries, whose wire contract this plan defines (Task 4). Pledge rc7 implements them; deployment still requires the Plan 6 integration evidence described below.
- The swap path is one transaction made of three steps: intake, the swap reply and the deposit reply. Each submessage uses `ReplyOn::Success`, so any failed check reverts everything, including the holder's LST transfer.

**Tech Stack:** Rust 2021, CosmWasm 1.5 (`cosmwasm-std` 1.5.8 with `stargate`), `cw-storage-plus` 1.2, `cw2` 1.1, `cw20` 1.1, `prost` 0.12, `thiserror` 1. Tests are unit tests with `cosmwasm_std::testing` mocks and a custom querier, following `contracts/hub/src/testing`.

**Spec:** `specs/lst-to-xluna.md` (Draft 1.17, merged to `main` in #23 as `6754e4e`; Draft 1.18 corrects "Issuer readiness" with the findings below). Executors read the spec and this plan together.

**Brief:** None yet. The spec ends "This draft creates no execution briefs." Create the owning brief with `assay:author-brief` before dispatching work; this plan is its scope contract.

---

## Roadmap

The spec covers six pieces of work that can be built and tested separately. This document details Plan 1. Each later plan gets its own document when picked up, built on the interfaces Plan 1 produces.

| Plan | Scope | Repository | Depends on | Blocked by spec decision |
| --- | --- | --- | --- | --- |
| **1. Converter core and swap-only route** (this document) | Crate, ownership and sudo, markets and signed terms, Pledge binding client, pricing adapters (STEAK and bLUNA; ampLUNA), quote, swap intake, deposit and mint value bound, fee inventory | steak-contracts | — | None for local build. Activation needs a chain running Plan 2 and decisions 1, 4 and 5 |
| 2. Pledge Wasm binding (in rc7; maximum-pool gas still unmeasured, see below) | `WasmSnapshot` and `DepositPreview` queries implementing the proto in Task 4, accepted-query registration, gas bounds, preview-matches-deposit tests | pledge | Plan 1, Task 4 (wire contract) | Decision 1 (upgrade revision) |
| 3. Delayed redemption and settlement | Claims, adapter queue and collect, share intervals, slash evidence, settlement order, refusal evidence, pause observations, recovery, expiry, `settlement_candidates`, `pending_batches`, combined withdrawals, suspension and retry, `reconcile_gaps`, write-off, late payment, `replace_adapter`. First target ampLUNA | steak-contracts | Plan 1; a qualified issuer: ampLUNA first; STEAK after Plan 5; bLUNA only if BackBone migrates | Decision 5; ampLUNA qualification (spec "Issuer readiness") |
| 4. Liquidity, treasury and wind-down | `provide_fees`, `manage` with `force_cap`, `redeem_protocol_lst`, `return_to_treasury`, full balance buckets, treasury freezes, wind-down and retirement | steak-contracts | Plan 1; Plan 3 for `redeem_protocol_lst` | Decisions 2 and 4 |
| 5. STEAK hub issuer upgrade | Remove `WithdrawUnbondedAdmin`, or refuse it when the beneficiary is a converter; optionally delete zero-value retained requests. Covers bLUNA only if BackBone migrates its hub | steak-contracts (`contracts/hub`) | — | Separate approval required (spec "Issuer readiness") |
| 6. Pledge-2 rehearsal qualification | Deployment record, seed, chain anchor verification, gas measurement, live route runs per spec "Acceptance evidence" | ops | Plans 1 and 2; then 3 to 5 per route | All five decisions |

Plan 1 ships the only route the spec allows without a qualified issuer: "A market with only pricing and a qualified pair may launch swap-only after passing the chain checks." Every market starts with holder and protocol redemption disabled, and `redeem_only` reverts. The owner's direction is to ship this route first. Until delayed redemption exists, a holder who does not want the sale price can unbond at the issuer's hub, then deposit the LUNA into Pledge directly.

**Pledge binding status (22 December 2026).** The rc7 release branch at `5b3f80826dea403c1b36b48152b9bdbf6355b9f2` implements `WasmSnapshot`, `DepositPreview` and their Wasm allowlist entries. Six focused tests passed locally against identical binding code at `d296513665ed0bd96cc6675a71fa2dcedae6db9e`; the release commit's full liquid-staking keeper and custom-query CI tests also passed. This closes the missing-query blocker. It establishes preview/deposit agreement for the tested cases, discarded preview state and gas enforcement, but does not establish a complete-route gas bound. Plan 6 still needs the actual converter's swap, deposit and payout, a forced post-deposit failure proving whole-transaction rollback, and representative maximum-pool gas measurements. No installed node or deployed binary was verified. See [inspection scope, source references and test evidence](../../evidence/2026-12-22-pledge-rc7-binding.md).

**Issuer findings (21 December 2026).** These replace the spec's earlier readiness reasoning:
- **Withdrawal work is bounded.** Both hub families merge requests per (batch, beneficiary). A beneficiary holds at most one entry per batch, plus, on hub 3.0.23 only, at most one retained zero-value entry per written-down batch, so strangers queueing unbonds that name the converter cannot inflate its withdrawal scan. Evidence: `contracts/hub/src/testing/unbond_bound.rs` and `docs/evidence/2026-12-21-pledge-2-unbond-merge.md`. Still open: `withdraw_unbonded` gas once batches 383 and 524 mature, around 11 January 2027.
- **STEAK and bLUNA stay blocked by admin withdrawal.** bLUNA's hub is our `steak-hub` 3.0.16 (code 3116; hub `terra1l2nd99yze5fszmhl5svyh5fky9wm4nz4etlgnztfu4e8809gd52q04n3ea`, token `terra17aj4ty4sz4yhgm08na8drc0v03v2jwr3waxcqrwhajj729zhl7zqnpc0ml`), administered by BackBone (`terra1ynzx38j084xt5ythee9g8pzythr6eshk5rgn2r`). Its `WithdrawUnbondedAdmin` lets the hub owner pay the converter without a receipt the converter can attribute. Plan 5 fixes this for STEAK, and for bLUNA only if BackBone migrates to the fixed code.
- **ampLUNA is the first redemption candidate.** Its hub is Eris `eris-staking-hub` 1.8.0 (code 2726; hub `terra10788fkzah89xrdm27zkj5yvhj9x3494lxawzm5qq3vvxcqz2yzaqyd3enk`, token `terra1ecgazyd0waaj3g7l9cmy5gulhxkps2gmxu9ghducvuypjq68mq2s5lvsct`). It has no admin withdrawal, so only the beneficiary triggers its own payment. It still has to pass the spec's qualification before Plan 3 enables it.

**Pledge-2 notes for Plan 6.** Chain `pledgeway-rehearsal-1` forks mainnet, so the bLUNA and ampLUNA hubs above exist there at the same addresses. Eris `bond` fails on the fork ("validator does not exist"), because its whitelist names mainnet validators the fork replaced; get ampLUNA through the concentrated Astroport pair `terra1cupwgntu082ypw2ztgtxfzcenexcu6ggp5zzunn3yzfwgrvdcclqgjrjqg` (factory `terra14x9fr055x5hvr48hzy2t4q7kvjvfttsvxusa4xsdcy702mnzsvuqprer8r`). bLUNA `bond` works. Fund disposable test accounts from the rehearsal reserve account, never sign with a key that is also used on mainnet, and keep key material out of plans and evidence.

## Global Constraints

- New workspace members: `contracts/lst-to-xluna` (`pfc-lst-to-xluna`), `contracts/lst-adapter-steak` (`pfc-lst-adapter-steak`), `contracts/lst-adapter-eris` (`pfc-lst-adapter-eris`) and `packages/lst-adapter` (`pfc-lst-adapter`). Add each to the root `Cargo.toml` `members`. Add `[profile.release.package.<name>] opt-level = "z"` for all three contracts, because wasmvm 2 rejects functions with more than 100 locals.
- No changes to `contracts/hub`, `contracts/hub-tf`, `contracts/token` or `packages/steak` in Plan 1.
- Rehearsal chain ID is exactly `pledgeway-rehearsal-1`. It is checked at instantiate and at migrate. Feature `pledge-rehearsal` (the default) pins it; feature `phoenix` pins `phoenix-1`. Enabling both, or neither, must be a compile error.
- Stake denom `uluna`; receipt denom `uxluna`. Deposit type URL `/phoenix.liquidstaking.v1.MsgDeposit`.
- Fee constants: input LST fee 50 bps, `H = floor(A × 50 / 10,000)`; LUNA fee `M = floor(D × 50 / 10,000)`; `P = D − M`.
- Redemption floor `F = ceil(V(R) × 9,900 / 10,000)`. Quote bound `Q = ceil(quoted_luna × (10,000 − swap_tolerance_bps) / 10,000)`. Minimum sale output `max(F, Q)`.
- Mint value bound `floor(X_actual × B_after / S_after) ≥ ceil(P × 9,999 / 10,000)`. Owner limits and keeper input cannot relax it.
- Suggested immediate minimum `ceil(ceil(P × 9,999 / 10,000) × S_hat / B_hat)`.
- `min_abandon_after` = 15,552,000 s (180 days) and `mint_refusal_recovery_delay` = 604,800 s (7 days), both fixed at instantiation. Neither is a caller parameter.
- Proposed defaults: `swap_tolerance_bps` 50 and `min_luna_margin_bps` 10.
- All products use checked `Uint256` (two `u128` factors) or `Uint512` (three factors). No `Decimal` in money paths, except Astroport's `belief_price` and `max_spread`, which are advisory only.
- Errors use a `ContractError` enum (`thiserror`). Never match error text.
- No `Co-Authored-By` trailers in commits. Each task ends green on `cargo +nightly-2024-10-14 fmt -- --check`, `cargo clippy --all --all-targets -- -D warnings` and `cargo test --all`.

## Review Focus

1. **Re-entrancy during the swap.** The pair, or a CW20 LST's transfer hook, calls the converter while a sale is in flight. Expect every `execute` entry to fail while `ACTIVE_OP` is set (Task 9 test `execute_rejected_while_operation_active`).
2. **Unrelated balances.** The converter already holds unrelated `uluna` or `uxluna` when a sale runs. Expect every credit to come from the measured delta of this operation only, and a short fill to revert even with enough unrelated funds on hand (Tasks 10 and 11).
3. **Denominator edge cases.** The issuer's supply is zero, and the hub returns rate 1 by default. Separately, the pool supply is zero. Expect intake to reject both and never divide by zero (Tasks 3 to 6).
4. **Signed-terms drift.** The owner changes `swap_tolerance_bps` and then restores the old value between the holder signing and inclusion. Expect the old signature to be rejected because the version advanced (Task 7 test `restoring_a_value_still_bumps_version`).
5. **Advisory Astroport parameters.** The pair's own spread check is stricter than the contract's bound, or it rounds commission differently. Expect explicit `belief_price` and `max_spread` on every swap, and the measured LUNA delta to decide (Task 10 test `swap_message_carries_explicit_belief_price_and_max_spread`).

---

## File Structure

```
packages/lst-adapter/
  Cargo.toml
  src/lib.rs            # AdapterQueryMsg, InfoResponse, RedemptionValueResponse, RateUpdateResponse
contracts/lst-adapter-steak/
  Cargo.toml
  src/lib.rs            # entry points
  src/contract.rs       # instantiate/query: V(n) from live hub state (STEAK and bLUNA, Task 5)
  src/tests.rs
contracts/lst-adapter-eris/
  Cargo.toml
  src/lib.rs            # entry points
  src/contract.rs       # instantiate/query: V(n) from live Eris hub state (ampLUNA, Task 6)
  src/state_msg.rs      # local serde mirror of Eris QueryMsg::State and StateResponse
  src/tests.rs
contracts/lst-to-xluna/
  Cargo.toml
  proto/binding.proto   # wire contract, implemented by Pledge rc7 (Task 4)
  src/lib.rs
  src/contract.rs       # entry points: instantiate, execute, sudo, reply, query, migrate
  src/error.rs          # ContractError
  src/msg.rs            # InstantiateMsg, ExecuteMsg, OwnerMsg, SudoMsg, QueryMsg, Cw20HookMsg, responses
  src/chain.rs          # ALLOWED_CHAIN_ID, assert_chain
  src/state.rs          # Config, Ownership, Market, ActiveOp, FeeInventory, storage items
  src/math.rs           # all pure arithmetic (Task 3)
  src/ownership.rs      # transfer/accept/cancel/force (Task 2)
  src/pledge/mod.rs     # PoolSnapshot, PreviewOutcome, EpochCapacity, validation (Task 4)
  src/pledge/wire.rs    # prost structs + Stargate paths + MsgDeposit encoding (Task 4)
  src/astroport.rs      # local serde types for pair/factory queries and swap msgs (Task 7)
  src/markets.rs        # register, limits, pause/resume, terms_version (Task 7)
  src/quote.rs          # quote query (Task 8)
  src/intake.rs         # convert validation and sale pre-checks (Task 9)
  src/sale.rs           # swap dispatch, swap reply, deposit reply (Tasks 10-11)
  src/queries.rs        # config, market, balances (Tasks 7, 11)
  src/testing/mod.rs
  src/testing/querier.rs  # MockQuerier: bank, cw20, wasm smart (adapter, pair, factory), contract_info, stargate (pledge)
  src/testing/helpers.rs  # setup(), register_test_market(), run_sale()
  src/testing/<area>.rs   # one test file per task area
```

---

### Task 1: Scaffold crates, chain guard and instantiate

**Files:**
- Modify: `Cargo.toml` (members, release profiles)
- Create: `contracts/lst-to-xluna/{Cargo.toml,src/lib.rs,src/contract.rs,src/error.rs,src/msg.rs,src/chain.rs,src/state.rs}`, `src/testing/{mod.rs,querier.rs,helpers.rs,instantiate.rs}`
- Create: `packages/lst-adapter/{Cargo.toml,src/lib.rs}` (empty `lib.rs` for now; filled in Task 5)

**Interfaces:**
- Produces:
  - `chain::ALLOWED_CHAIN_ID: &str`
  - `chain::assert_chain(env: &Env) -> Result<(), ContractError>`
  - `msg::InstantiateMsg { owner: String, ownership_accept_window: u64, treasury: String, governance: String, astroport_factory: String, pledge: PledgePin, min_pool_backing: Uint128, approved_adapters: Vec<ApprovedAdapter> }`
  - `msg::PledgePin { bond_denom: String, receipt_denom: String, delegator_address: String }`
  - `msg::ApprovedAdapter { code_id: u64, version: String }`
  - `state::Config { treasury: Addr, governance: Addr, astroport_factory: Addr, pledge: PledgePin, min_pool_backing: Uint128, min_abandon_after: u64, mint_refusal_recovery_delay: u64, ownership_accept_window: u64, intake_paused: bool }`, stored in `CONFIG: Item<Config>`
  - `state::APPROVED_ADAPTERS: Map<u64, String>` (code ID to version)
  - `state::OWNERSHIP: Item<Ownership>`, where `Ownership { owner: Addr, pending: Option<(Addr, u64 /* last block for acceptance */)> }`
  - `state::MIN_ABANDON_AFTER: u64 = 15_552_000`
  - `state::MINT_REFUSAL_RECOVERY_DELAY: u64 = 604_800`
  - `testing::helpers::setup() -> (OwnedDeps<MockStorage, MockApi, MockQuerier>, Env)`, which instantiates with owner `"owner"` at chain ID `pledgeway-rehearsal-1`, height 1,000.

- [ ] **Step 1: Create the crates, add them to the workspace, and write the failing tests** in `src/testing/instantiate.rs`:

```rust
#[test]
fn instantiate_requires_owner() {
    let mut msg = default_instantiate_msg();
    msg.owner = String::new();
    assert!(instantiate(deps.as_mut(), rehearsal_env(), mock_info("deployer", &[]), msg).is_err());
}

#[test]
fn instantiate_rejects_other_chain_ids() {
    for id in ["phoenix-1", "pledgeway-rehearsal-2", ""] {
        let mut env = rehearsal_env();
        env.block.chain_id = id.to_string();
        let err = instantiate(deps.as_mut(), env, mock_info("deployer", &[]), default_instantiate_msg()).unwrap_err();
        assert_eq!(err, ContractError::WrongChain { expected: "pledgeway-rehearsal-1".into(), actual: id.into() });
    }
}

#[test]
fn instantiate_starts_paused_with_fixed_clocks() {
    let (deps, _) = setup();
    let cfg = CONFIG.load(&deps.storage).unwrap();
    assert!(cfg.intake_paused);
    assert_eq!(cfg.min_abandon_after, 15_552_000);
    assert_eq!(cfg.mint_refusal_recovery_delay, 604_800);
    assert_eq!(OWNERSHIP.load(&deps.storage).unwrap().owner, Addr::unchecked("owner"));
}

#[test]
fn instantiate_rejects_duplicate_adapter_code_ids() { /* two entries with code_id 7 -> ContractError::DuplicateIdentity */ }
```

- [ ] **Step 2: Run the tests and confirm they fail** with `cargo test -p pfc-lst-to-xluna instantiate`. Expected: a compile failure or FAIL.

- [ ] **Step 3: Implement `instantiate`, `chain::assert_chain` and the state items.** Select `ALLOWED_CHAIN_ID` with `#[cfg(feature = ...)]`. Add `compile_error!` for both-or-neither features. Write cw2 with `CONTRACT_NAME = "crates.io:pfc-lst-to-xluna"`. Write the default `MockQuerier` in `testing/querier.rs` with these fields, which later tasks fill in:
  - `bank: HashMap<Addr, Vec<Coin>>`
  - `cw20_balances: HashMap<(Addr, Addr), Uint128>`
  - `wasm_smart: HashMap<Addr, Box<dyn Fn(&Binary) -> QuerierResult>>`
  - `contract_code_ids: HashMap<Addr, u64>`
  - `pledge: Option<MockPledge>`

- [ ] **Step 4: Run `cargo test -p pfc-lst-to-xluna instantiate`** and confirm it passes. Also run `cargo build -p pfc-lst-to-xluna --no-default-features --features phoenix` and confirm it builds. Running it with both features must fail to compile; check that once by hand.

- [ ] **Step 5: Commit**

```bash
git add Cargo.toml Cargo.lock contracts/lst-to-xluna packages/lst-adapter
git commit -m "feat(lst-to-xluna): scaffold converter with chain guard and paused instantiate"
```

---

### Task 2: Ownership transfer and sudo

**Files:**
- Create: `contracts/lst-to-xluna/src/ownership.rs`, `src/testing/ownership.rs`
- Modify: `src/msg.rs`, `src/contract.rs`

**Interfaces:**
- Consumes: `OWNERSHIP`, `CONFIG`, `APPROVED_ADAPTERS` (Task 1).
- Produces:
  - `ExecuteMsg::{TransferOwnership { new_owner: String }, AcceptOwnership {}, CancelOwnershipTransfer {}, Owner(OwnerMsg)}`
  - `SudoMsg::{ForceOwner { owner: String }, ApproveAdapterCode { code_id: u64, version: String }, SetModuleFault { asset: String, faulty: bool }, Owner(OwnerMsg)}`
  - `OwnerMsg` collects every owner action. Later tasks add variants to it, so sudo gets each one automatically.
  - `ownership::assert_owner(storage, sender: &Addr) -> Result<(), ContractError>`
  - `contract::execute_owner(deps, env, msg: OwnerMsg) -> Result<Response, ContractError>`. It is called after `assert_owner` from `execute`, and directly from `sudo`.
- Events: `lst2x/ownership_nominated`, `lst2x/ownership_accepted`, `lst2x/ownership_cancelled` and `lst2x/ownership_forced`.

- [ ] **Step 1: Write the failing tests.** They follow the spec's "Ownership and sudo" acceptance row, with `ownership_accept_window = 10` and the nomination made at height 1,000, so the last eligible block is 1,010.

```rust
#[test] fn accept_within_window_succeeds() { /* accept at 1_005 -> owner == "new"; pending == None */ }
#[test] fn accept_at_last_eligible_block_succeeds() { /* height 1_010 -> Ok */ }
#[test] fn accept_one_block_after_window_fails() { /* height 1_011 -> ContractError::OwnershipWindowExpired; owner == "owner" */ }
#[test] fn non_nominee_cannot_accept() { /* "mallory" -> ContractError::Unauthorized */ }
#[test] fn new_nomination_replaces_pending() { /* nominate a, nominate b, a accepts -> Unauthorized */ }
#[test] fn cancel_clears_pending() { /* cancel -> pending None; nominee accept -> ContractError::NoPendingOwner */ }
#[test] fn sudo_force_owner_clears_pending_within_window() {
    // nominate "new" at 1_000; sudo ForceOwner("gov_pick") at 1_002
    // OWNERSHIP == { owner: "gov_pick", pending: None }; "new" accept at 1_003 -> NoPendingOwner
    // fresh nomination by "gov_pick" then works
}
#[test] fn only_sudo_approves_adapter_code() { /* no ExecuteMsg/OwnerMsg variant can add to APPROVED_ADAPTERS; sudo ApproveAdapterCode adds (9, "1.0.0") */ }
#[test] fn sudo_can_perform_owner_actions() { /* SudoMsg::Owner(OwnerMsg::Pause { asset: None }) succeeds */ }
```

- [ ] **Step 2: Run `cargo test -p pfc-lst-to-xluna ownership`** and confirm it fails.

- [ ] **Step 3: Implement `ownership.rs` and the `sudo` entry point.** Acceptance succeeds when `env.block.height <= deadline`, where `deadline = nomination_height + ownership_accept_window`. `SetModuleFault` is a stub here that returns `ContractError::UnknownMarket` until Task 7 adds markets. Seed `OwnerMsg` with `Pause { asset: Option<String> }` and `Resume { asset: Option<String> }`; their global form toggles `Config.intake_paused`.

- [ ] **Step 4: Run `cargo test -p pfc-lst-to-xluna ownership`** and confirm it passes.

- [ ] **Step 5: Commit** with message `feat(lst-to-xluna): two-step ownership with window and sudo entry point`.

---

### Task 3: Converter arithmetic

**Files:**
- Create: `contracts/lst-to-xluna/src/math.rs`, `src/testing/math.rs`

**Interfaces:**
- Produces (all `Result<_, ContractError>`, all checked, `u128` amounts as `Uint128`):
  - `fee_legs_input(a) -> (h, r)`: `h = floor(a×50/10_000)`, `r = a − h`
  - `fee_legs_proceeds(d) -> (m, p)`
  - `redemption_floor(v_r) -> f`
  - `quote_bound(quoted_luna, swap_tolerance_bps: u16) -> q`
  - `min_sale_output(f, q) -> Uint128`
  - `net_redemption_principal(v_r) -> n`
  - `max_min_luna(n, min_luna_margin_bps: u16) -> Uint128`
  - `value_bound_ok(x_actual, b_after, s_after, p) -> bool`
  - `suggested_min_xluna(p, b_hat, s_hat) -> Uint128`
  - `projected_value(x, b_hat, s_hat) -> Uint128`
  - `threshold_t(p, rate_ceil_bps, v_hat) -> Uint128`
  - `small_by_snapshot(p, s, b_safe) -> bool`
  - `epoch_allowance(supply_at_boundary, bps: u32, floor) -> Uint128`
  - `epoch_remaining(allowance, minted) -> Uint128`
  - `min_claim_bounds(r_max: Decimal, n_val: u32) -> (l_max, t_max, min_claim)`. It returns the lowest qualifying values: `l_max = ceil(r_max) + 2n + 1`, `t_max = max(ceil(10_000 r_max), 10_000 l_max)` and `min_claim = 2 t_max`.
  - Every divisor of zero returns `ContractError::ZeroDenominator`.

- [ ] **Step 1: Write the failing tests** with the spec's numbers. Amounts are in 6-decimal base units.

```rust
#[test] fn eighty_lst_example() {
    assert_eq!(fee_legs_input(u(80_000_000)).unwrap(), (u(400_000), u(79_600_000)));
    assert_eq!(fee_legs_proceeds(u(99_500_000)).unwrap(), (u(497_500), u(99_002_500)));
    assert_eq!(fee_legs_proceeds(u(98_505_000)).unwrap(), (u(492_525), u(98_012_475)));
    assert_eq!(redemption_floor(u(99_500_000)).unwrap(), u(98_505_000));
    assert_eq!(quote_bound(u(99_500_000), 50).unwrap(), u(99_002_500));
    assert_eq!(min_sale_output(u(98_505_000), u(99_002_500)), u(99_002_500));
}
#[test] fn min_luna_cap() {
    let n = net_redemption_principal(u(99_500_000)).unwrap();
    assert_eq!(n, u(99_002_500));
    assert_eq!(max_min_luna(n, 10).unwrap(), u(98_903_497));
}
#[test] fn suggested_minimum_fractional_backing() {
    assert_eq!(suggested_min_xluna(u(950_000), u(1_900_000), u(2_000_000)).unwrap(), u(999_900));
}
#[test] fn value_bound_fractional_backing() {
    assert!(value_bound_ok(u(999_999), u(1_900_000), u(2_000_000), u(950_000)).unwrap()); // 949_999 >= 949_905
}
#[test] fn value_bound_one_unit_below_fails() {
    // P = 1_000_000 needs ceil(999_900) = 999_900; B=S: 999_899 shares -> 999_899 < 999_900
    assert!(!value_bound_ok(u(999_899), u(1_000_000), u(1_000_000), u(1_000_000)).unwrap());
    assert!(value_bound_ok(u(999_900), u(1_000_000), u(1_000_000), u(1_000_000)).unwrap());
}
#[test] fn value_bound_compounding_fixture() {
    assert!(value_bound_ok(u(100_000), u(1_210_000), u(1_100_000), u(110_000)).unwrap());
}
#[test] fn threshold_pending_rewards() {
    let v = projected_value(u(5_500), u(20_110_019), u(1_005_500)).unwrap();
    assert_eq!(v, u(110_000));
    assert_eq!(threshold_t(u(110_019), u(200_000), v).unwrap(), u(200_000)); // terms 200_000 and 190_000
    assert_eq!(threshold_t(u(15_000), u(12_001), u(14_998)).unwrap(), u(20_000));
}
#[test] fn snapshot_small_proceeds() {
    assert!(small_by_snapshot(u(19_999), u(1_000_000), u(2_000_000)).unwrap());
    assert!(!small_by_snapshot(u(20_000), u(1_000_000), u(2_000_000)).unwrap());
}
#[test] fn epoch_capacity_examples() {
    let a = epoch_allowance(u(1_000_003), 2_500, u(0)).unwrap();
    assert_eq!(a, u(250_000));
    let lowered = epoch_allowance(u(1_000_003), 500, u(0)).unwrap();
    assert_eq!(lowered, u(50_000));
    assert_eq!(epoch_remaining(lowered, u(250_000)), u(0));
    assert_eq!(epoch_allowance(u(1_250_003), 500, u(0)).unwrap(), u(62_500));
    assert_eq!(epoch_allowance(u(10), 500, u(7_000)).unwrap(), u(7_000)); // floor dominates
    assert_eq!(epoch_allowance(u(1_000_000), 0, u(0)).unwrap(), u(0));
}
#[test] fn minimum_sizing_example() {
    assert_eq!(min_claim_bounds(Decimal::from_str("1.2").unwrap(), 32).unwrap(),
               (u(67), u(670_000), u(1_340_000)));
}
#[test] fn u128_max_products_do_not_overflow() { /* value_bound_ok(MAX, MAX, MAX, MAX) returns Ok */ }
#[test] fn zero_denominators_error() { /* value_bound_ok(_, _, 0, _), suggested_min_xluna(_, 0, _), small_by_snapshot(_, _, 0) -> ZeroDenominator */ }
```

- [ ] **Step 2: Run `cargo test -p pfc-lst-to-xluna math`** and confirm it fails.

- [ ] **Step 3: Implement `math.rs`.** Compute each ceiling as `(num + den − 1) / den` in `Uint256`, and narrow results back to `Uint128` with a checked conversion. `small_by_snapshot` compares `p × s` with `10_000 × b_safe` in `Uint256`, so no intermediate rounding happens.

- [ ] **Step 4: Run `cargo test -p pfc-lst-to-xluna math`** and confirm it passes.

- [ ] **Step 5: Commit** with message `feat(lst-to-xluna): checked fee, bound and threshold arithmetic`.

---

### Task 4: Pledge binding client and wire contract

**Files:**
- Create: `contracts/lst-to-xluna/proto/binding.proto`, `src/pledge/mod.rs`, `src/pledge/wire.rs`, `src/testing/pledge.rs`
- Modify: `src/testing/querier.rs` (add `MockPledge` serving Stargate paths)

**Interfaces:**
- Produces the wire contract. Pledge rc7 implements it as written (Plan 2). Stargate paths:
  - `/phoenix.liquidstaking.v1.Query/WasmSnapshot`: `QueryWasmSnapshotRequest {}` returns `QueryWasmSnapshotResponse { bond_denom, receipt_denom, delegator_address, reported_backing: string(Int), b_safe: string(Int), supply: string(Int), paused: bool, deposits_disabled: bool, pool_cap: string(Int) /* uluna of backing; "" when uncapped */, rewards_held: string(Int) /* rewards waiting for validator headroom */, epoch: EpochCapacity, height: int64 }`
  - `EpochCapacity { epoch: uint64, supply_at_boundary: string(Int), max_epoch_mint_bps: uint32, max_epoch_mint_floor: string(Int), minted: string(Int), allowance: string(Int) }`
  - `/phoenix.liquidstaking.v1.Query/DepositPreview`: `QueryDepositPreviewRequest { depositor: string, amount: string(Int) }` returns `QueryDepositPreviewResponse { snapshot: QueryWasmSnapshotResponse, ok: bool, codespace: string, code: uint32, requested: string(Int) /* "" when not computed */, b_hat: string(Int), s_hat: string(Int), rate_ceil_bps: string(Int) /* ceil(10_000×E/S) */ }`. Here `requested` is X on success, and the pre-limit count on code 8.
- Produces Rust types and functions:
  - `pledge::PoolSnapshot { reported_backing, b_safe, supply, paused, deposits_disabled, pool_cap: Option<Uint128>, rewards_held, epoch: Epoch, height: u64 }`
  - `Epoch { number: u64, supply_at_boundary, bps: u32, floor, minted, allowance }`
  - `pledge::DepositStatus::{Open, Closed { paused: bool, disabled: bool }}`
  - `pledge::PreviewOutcome::{Success { x, b_hat, s_hat, rate_ceil_bps }, Refused { code: u32, requested: Option<Uint128> }}`
  - `pledge::query_snapshot(querier: &QuerierWrapper, pin: &PledgePin, env: &Env) -> Result<PoolSnapshot, ContractError>`. It validates identity against `pin` and `height == env.block.height`, and requires `epoch.allowance == epoch_allowance(...)`.
  - `PoolSnapshot::status(&self) -> DepositStatus`
  - `PoolSnapshot::remaining(&self) -> Uint128`
  - `pledge::query_preview(querier, pin, env, depositor: &Addr, amount: Uint128) -> Result<(PoolSnapshot, PreviewOutcome), ContractError>`. It rejects:
    - codespace other than `liquidstaking`;
    - success with `requested > remaining` or `x == 0`;
    - code 8 with `requested` missing or `requested <= remaining`;
    - an inconsistent snapshot.
  - `pledge::deposit_msg(signer: &Addr, recipient: &Addr, amount: Uint128, min_shares: Uint128, deadline_height: u64, operation_id: &str) -> CosmosMsg`, which encodes `MsgDeposit` with fields 1 to 6 per `tx.proto` at Pledge `1c0d213`.
  - `testing::querier::MockPledge { snapshot: PoolSnapshot, preview: Box<dyn Fn(Uint128) -> PreviewOutcome>, calls: Cell<u32> }`

- [ ] **Step 1: Write the failing tests:**

```rust
#[test] fn closed_when_either_flag_set() { /* (paused,disabled) in [(t,f),(f,t),(t,t)] -> Closed; (f,f) -> Open */ }
#[test] fn snapshot_rejects_wrong_identity() { /* receipt_denom "uother" -> ContractError::PoolIdentityMismatch */ }
#[test] fn snapshot_rejects_stale_height() { /* height = env.block.height - 1 -> StalePoolData */ }
#[test] fn snapshot_rejects_allowance_mismatch() { /* allowance 250_001 with boundary 1_000_003 @2_500bps -> InconsistentPoolData */ }
#[test] fn snapshot_query_failure_is_an_error_not_open() { /* stargate returns SystemError -> Err, never DepositStatus::Open */ }
#[test] fn remaining_clamps_at_zero() { /* allowance 50_000, minted 250_000 -> 0 */ }
#[test] fn preview_success_above_remaining_rejected() { /* ok, requested 10, remaining 9 -> InconsistentPreview */ }
#[test] fn preview_code8_requires_requested_above_remaining() { /* code 8, requested 5, remaining 9 -> InconsistentPreview; requested None -> InconsistentPreview */ }
#[test] fn preview_other_module_rejected() { /* codespace "bank" code 8 -> InconsistentPreview */ }
#[test] fn deposit_msg_round_trips() { /* decode value bytes with wire::MsgDeposit and compare all six fields; type_url == "/phoenix.liquidstaking.v1.MsgDeposit" */ }
```

- [ ] **Step 2: Run `cargo test -p pfc-lst-to-xluna pledge`** and confirm it fails.

- [ ] **Step 3: Write `proto/binding.proto` and implement `pledge/`.** Use `#[derive(prost::Message)]` structs in `wire.rs` for requests and `MsgDeposit`, written by hand, with no build script. Query responses are serde structs: wasmd converts an accepted Stargate response to proto JSON before the contract sees it. Parse `Int` strings into `Uint128`; anything negative or malformed is an error.

- [ ] **Step 4: Run `cargo test -p pfc-lst-to-xluna pledge`** and confirm it passes.

- [ ] **Step 5: Commit** with message `feat(lst-to-xluna): Pledge snapshot, preview and deposit wire contract`.

---

### Task 5: Adapter interface and STEAK/bLUNA hub pricing adapter

**Files:**
- Modify: `packages/lst-adapter/src/lib.rs`
- Create: `contracts/lst-adapter-steak/{Cargo.toml,src/lib.rs,src/contract.rs,src/tests.rs}`

**Interfaces:**
- Produces (in `pfc-lst-adapter`):
  - `AdapterQueryMsg::{Info {}, RedemptionValue { amount: Uint128 }, RateUpdate {}}`
  - `InfoResponse { version: String, issuer: Addr, receipt: AssetRef, redemption_supported: bool }`
  - `AssetRef::{Cw20(Addr), Native(String)}`
  - `RedemptionValueResponse { luna: Uint128 }`, which is V(n) after known issuer charges, rounded down.
  - `RateUpdateResponse { live: bool, height: Option<u64>, time: Option<u64> }`
- Produces (adapter contract):
  - `InstantiateMsg { hub: String, token: String }`
  - `RedemptionValue` computes `floor(amount × total_native / pricing_supply)` from the hub's `QueryMsg::State {}`. Recover `pricing_supply` as the unique integer consistent with the rounded exchange rate and no greater than `total_usteak`; see the adapter README for the bounds.
  - It returns `StdError` for empty backing or supply, a zero rate, or inconsistent or ambiguous pricing supply. Multiplying the rounded rate by the input is not an exact substitute.
  - Instantiation fails unless the hub's `Config` names `token` and stakes `uluna`. The Eris adapter checks the token the same way.
  - `RateUpdate` returns `live: true`, `height: None` and `time: None`.
  - `redemption_supported` is `false` in Plan 1. Plan 5 may enable it for STEAK; bLUNA stays `false` unless BackBone migrates.
- **One adapter serves STEAK and bLUNA.** bLUNA's hub is `steak-hub` 3.0.16, whose `StateResponse` (tag `v3.0.16`, `def0b49`, `packages/steak/src/hub.rs`) has the same fields: `total_usteak`, `total_native`, `exchange_rate`, `unlocked_coins`. A live `{"state":{}}` query against the bLUNA hub on Pledge-2 and mainnet returns exactly those four fields. Deploy one instance per market, with its own `hub` and `token`.
- Review correction: the current hub excludes swept shares due for burning when pricing. The adapter must do the same: understating V lowers F and weakens seller protection. The 3.0.16 hub has no swept shares and sums delegations only to listed validators; qualification must verify that no relevant backing is omitted.

- [ ] **Step 1: Write the failing tests** in `contracts/lst-adapter-steak/src/tests.rs`. They mock the hub's `State` response.

```rust
#[test] fn value_from_live_state() { /* total_native 125, total_usteak 100, amount 80_000_000 -> 100_000_000 */ }
#[test] fn value_rounds_down() { /* native 2, supply 3, amount 1 -> 0 */ }
#[test] fn empty_supply_rejected() { /* total_usteak 0 (hub rate shows 1.0) -> Err */ }
#[test] fn zero_backing_rejected() { /* total_native 0 -> Err */ }
#[test] fn rate_update_is_live() { /* RateUpdate -> { live: true, height: None, time: None } */ }
#[test] fn parses_live_bluna_3_0_16_state() {
    // fixture: Pledge-2 bLUNA hub {"total_usteak":"1226306680452","total_native":"2170383148125",
    //   "exchange_rate":"1.769853481777516066","unlocked_coins":[]}
    // RedemptionValue { amount: 1_000_000 } -> 1_769_853
}
```

- [ ] **Step 2: Run `cargo test -p pfc-lst-adapter-steak`** and confirm it fails.

- [ ] **Step 3: Implement the package types and the adapter.** The adapter depends on `pfc-steak` for `hub::QueryMsg` and `hub::StateResponse`.

- [ ] **Step 4: Run `cargo test -p pfc-lst-adapter-steak`** and confirm it passes.

- [ ] **Step 5: Commit** with message `feat(lst-adapter): adapter interface and STEAK/bLUNA hub pricing adapter`.

---

### Task 6: Eris (ampLUNA) pricing adapter

**Files:**
- Modify: `Cargo.toml` (member and release profile)
- Create: `contracts/lst-adapter-eris/{Cargo.toml,src/lib.rs,src/contract.rs,src/state_msg.rs,src/tests.rs}`

**Interfaces:**
- Consumes: `AdapterQueryMsg`, `InfoResponse`, `AssetRef`, `RedemptionValueResponse`, `RateUpdateResponse` (Task 5).
- Produces (crate `pfc-lst-adapter-eris`, same query interface as Task 5):
  - `InstantiateMsg { hub: String, token: String }`
  - `state_msg::ErisQueryMsg::State {}`, which serialises to `{"state":{}}`.
  - `state_msg::ErisStateResponse { total_ustake: Uint128, total_uluna: Uint128, exchange_rate: Decimal, unlocked_coins: Vec<Coin>, unbonding: Uint128, available: Uint128, tvl_uluna: Uint128 }`. It mirrors `eris::hub::StateResponse` from `erisprotocol/contracts-terra` `packages/eris/src/hub.rs` at `ad7c0cf`, whose hub crate is 1.8.0, the deployed version. Define it locally; do not depend on the Eris crate.
  - `RedemptionValue` computes `floor(amount × total_uluna / total_ustake)` in `Uint256`. This matches Eris `compute_unbond_amount`, which pays `bonded × ustake_to_burn / ustake_supply` from delegations. Eris charges no unbond fee.
  - Never use `exchange_rate` (a rounded `Decimal`) or `tvl_uluna` (which adds unbonding and idle LUNA not owed to new unbonds).
  - It returns `StdError` when `total_ustake == 0` or `total_uluna == 0`; the Eris hub reports rate 1 at zero supply.
  - `RateUpdate` returns `live: true`, `height: None` and `time: None`. `Info.redemption_supported` is `false` in Plan 1; Plan 3 enables it after ampLUNA qualifies.
- Live check (read-only): `{"state":{}}` against `terra10788fkzah89xrdm27zkj5yvhj9x3494lxawzm5qq3vvxcqz2yzaqyd3enk` answers with exactly the seven fields above on Pledge-2 and on mainnet.

- [ ] **Step 1: Write the failing tests** in `contracts/lst-adapter-eris/src/tests.rs`. They mock the hub's `State` response.

```rust
#[test] fn value_from_bonded_backing() { /* total_uluna 125, total_ustake 100, amount 80_000_000 -> 100_000_000 */ }
#[test] fn value_ignores_tvl_and_rate() { /* total_uluna 125, total_ustake 100, tvl_uluna 500, exchange_rate 9.0, amount 100 -> 125 */ }
#[test] fn value_rounds_down() { /* total_uluna 2, total_ustake 3, amount 1 -> 0 */ }
#[test] fn empty_supply_rejected() { /* total_ustake 0 (hub rate shows 1.0) -> Err */ }
#[test] fn zero_backing_rejected() { /* total_uluna 0 -> Err */ }
#[test] fn info_reports_cw20_receipt() { /* receipt == AssetRef::Cw20(token); redemption_supported == false */ }
#[test] fn parses_live_eris_1_8_0_state() {
    // fixture: Pledge-2 ampLUNA hub {"total_ustake":"14818565048159","total_uluna":"37299332013355",
    //   "exchange_rate":"2.517067738484497978","unlocked_coins":[{"denom":"uluna","amount":"112628346013"}],
    //   "unbonding":"1812866287545","available":"1225149778562","tvl_uluna":"40337348079462"}
    // RedemptionValue { amount: 1_000_000 } -> 2_517_067 (tvl-based would give 2_722_081)
}
#[test] fn u128_max_does_not_overflow() { /* total_uluna MAX, total_ustake MAX, amount MAX -> MAX */ }
```

- [ ] **Step 2: Run `cargo test -p pfc-lst-adapter-eris`** and confirm it fails.

- [ ] **Step 3: Implement `state_msg.rs` and the adapter.** Before implementing, re-read `packages/eris/src/hub.rs` and `contracts/hub/src/queries.rs` at the pinned commit, and stop if the field names differ from the fixture.

- [ ] **Step 4: Run `cargo test -p pfc-lst-adapter-eris`** and confirm it passes.

- [ ] **Step 5: Commit** with message `feat(lst-adapter): Eris ampLUNA pricing adapter`.

---

### Task 7: Market registry, signed terms, pause and module fault

**Files:**
- Create: `contracts/lst-to-xluna/src/markets.rs`, `src/astroport.rs`, `src/queries.rs`, `src/testing/markets.rs`
- Modify: `src/msg.rs`, `src/state.rs`, `src/contract.rs`, `src/ownership.rs` (wire `SetModuleFault`)

**Interfaces:**
- Consumes: `OwnerMsg`, `execute_owner`, `APPROVED_ADAPTERS` (Task 2); `AdapterQueryMsg::Info` (Task 5, served by both adapters from Tasks 5 and 6); `min_claim_bounds` (Task 3).
- Produces:
  - `OwnerMsg::RegisterMarket { asset: AssetRef, adapter: String, pair: String, decimals: u8, pricing: bool, params: MarketParams }`
  - `OwnerMsg::SetLimits { asset: String, params: MarketParams }`
  - `OwnerMsg::SetPricing { asset: String, enabled: bool }`. Enables or disables sales, so a market registered with `pricing: false` can open later. It always advances `terms_version` and leaves the pause and module fault alone.
  - `MarketParams { swap_tolerance_bps: u16, min_luna_margin_bps: u16, max_rate_age: Option<u64>, keeper_tip: Uint128, abandon_after: u64, min_claim_luna: Uint128, r_max: Decimal, n_val: u32, force_cap: Uint128, force_window: u64 }`
  - `state::Market { asset: AssetRef, adapter: Addr, adapter_code_id: u64, issuer: Addr, pair: Addr, lp: AssetRef, decimals: u8, qualified: Qualifications, params: MarketParams, terms_version: u64, paused: bool, module_fault: bool }`
  - `Qualifications { pricing: bool, holder_redemption: bool, protocol_redemption: bool }`. Plan 1 always stores both redemption flags as `false`; no message in Plan 1 can set them.
  - `MARKETS: Map<&str, Market>`, keyed by `asset_key(&AssetRef) -> String`, which is `"cw20:<addr>"` or `"native:<denom>"`.
  - `markets::load_open_market(storage, key) -> Result<Market, ContractError>`. It errors with `IntakePaused` (global or market), `ModuleFault` or `RouteDisabled`.
  - `QueryMsg::{Config {}, Market { asset: String }}`, with `MarketResponse { market: Market, terms_version: u64 }`
  - `astroport::{AssetInfo, Asset, PairInfo, PairQueryMsg::{Pair {}, Simulation { offer_asset }}, SimulationResponse { return_amount, spread_amount, commission_amount }, FactoryQueryMsg::Pair { asset_infos }, PairExecuteMsg::Swap { offer_asset, belief_price, max_spread, to }, Cw20HookMsg::Swap { belief_price, max_spread, to }}`
- Validation on register:
  - The adapter's code ID (via `query_wasm_contract_info`) must be in `APPROVED_ADAPTERS`.
  - The adapter's `Info.receipt` must equal `asset`.
  - The pair's `Pair {}` must hold exactly `{asset, native uluna}`, and the factory's `Pair { asset_infos }` must return the same pair address.
  - `params.abandon_after >= min_abandon_after`.
  - `params.min_claim_luna >= min_claim_bounds(r_max, n_val).2`.
  - Bps values must be at most 10,000.
  - The asset, adapter and pair must not already be registered to another market.
- Each change to `MarketParams`, or to enabled routes, increments `terms_version`, even when it restores an earlier value. Price movements never change it.
- `OwnerMsg::Resume { asset: Some(k) }` fails with `ModuleFault` while the market's flag is set. Clearing the flag needs `SudoMsg::SetModuleFault { faulty: false }`, and clearing does not resume a paused market.

- [ ] **Step 1: Write the failing tests:**

```rust
#[test] fn register_rejects_unapproved_adapter_code() {}
#[test] fn register_rejects_pair_composition_mismatch() { /* pair holds {asset, "uother"} -> PairMismatch */ }
#[test] fn register_rejects_pair_not_from_factory() { /* factory returns different addr -> PairMismatch */ }
#[test] fn register_rejects_duplicate_identity() { /* same pair for second asset -> DuplicateIdentity */ }
#[test] fn register_rejects_short_abandon_after() { /* 15_551_999 -> AbandonAfterTooShort */ }
#[test] fn register_rejects_min_claim_below_bound() { /* r_max 1.2, n_val 32, min_claim 1_339_999 -> MinClaimTooLow; 1_340_000 ok */ }
#[test] fn new_market_starts_paused_with_redemption_disabled() {}
#[test] fn set_limits_bumps_version() { /* v1 -> change tolerance -> v2 */ }
#[test] fn restoring_a_value_still_bumps_version() { /* 50 -> 60 -> 50 : v1 -> v2 -> v3 */ }
#[test] fn sudo_set_limits_bumps_version() {}
#[test] fn owner_cannot_resume_under_fault() { /* sudo fault true; owner Resume -> ModuleFault; sudo fault false; Resume ok */ }
#[test] fn owner_cannot_clear_fault() { /* no OwnerMsg variant; ExecuteMsg path -> Unauthorized */ }
#[test] fn clearing_fault_keeps_market_pause() {}
```

- [ ] **Step 2: Run `cargo test -p pfc-lst-to-xluna markets`** and confirm it fails.

- [ ] **Step 3: Implement registry, limits, pause, resume, fault and queries.** Extend `MockQuerier` with handlers for the factory, the pair and the adapter's smart queries, plus `ContractInfo`.

- [ ] **Step 4: Run `cargo test -p pfc-lst-to-xluna markets`** and confirm it passes.

- [ ] **Step 5: Commit** with message `feat(lst-to-xluna): market registry with signed terms versions and module fault`.

---

### Task 8: Quote query for the swap route

**Files:**
- Create: `contracts/lst-to-xluna/src/quote.rs`, `src/testing/quote.rs`
- Modify: `src/msg.rs`, `src/contract.rs`

**Interfaces:**
- Consumes: Tasks 3 to 7.
- Produces:
  - `QueryMsg::Quote { asset: String, amount: Uint128, route: RouteMode }`
  - `RouteMode::{Auto, SwapOnly, RedeemOnly}`
  - `QuoteResponse` contains:
    - `terms_version`, `abandon_after`, `swap_tolerance_bps`, `height`, `issuer_value: Uint128 /* V(R) */`, `rate_age: RateUpdateResponse`
    - `h`, `r`, `expected_route: Option<RouteKind>` (`RouteKind::{Swap, Redeem}`), `quoted_luna: Option<Uint128> /* simulated D, the value to sign */`, `m`, `p`
    - `min_sale_output`, `min_claim_luna`, `previewed_x: Option<Uint128>`, `suggested_min_xluna: Option<Uint128>`, `keeper_tip`
    - `pool: PoolView { pool_cap: Option<Uint128>, rewards_held, epoch: u64, allowance, remaining }`
    - `sale: RouteAvailability`, `redemption: RouteAvailability`
  - `RouteAvailability { available: bool, reason: Option<String> }`
  - `quote::evaluate_sale(deps, env, market, a) -> Result<SaleTerms, SaleUnavailable>`, which Task 9 reuses at execution.
  - `SaleTerms { h, r, v_r, d_sim, m, p, f, x, b_hat, s_hat, suggested_min }`
  - `SaleUnavailable` is an enum of reasons: `NoSimulation`, `BelowFloor`, `BelowMinClaim`, `ZeroFeeLeg`, `PoolClosed`, `PoolBelowSeed`, `PreviewRefused { code }`, `OverRemaining`, `ValueBound` and `IssuerInvalid`.
- In Plan 1, `redemption.available` is always `false`, with reason `"holder redemption not qualified"`, and `max_min_luna` is omitted. When `route == RedeemOnly`, or the sale is unavailable, the response has `quoted_luna: None` and `expected_route: None`. It never fills sale terms with zero or with an issuer estimate.
- The quote is a query, so it changes no state.

- [ ] **Step 1: Write the failing tests:**

```rust
#[test] fn quote_eighty_lst_example() {
    // issuer 1.25, pair returns 99_500_000 for 79_600_000; pool B_safe=S=1_100_000_000 scaled so X previews
    // assert h=400_000, r=79_600_000, issuer_value=99_500_000, quoted_luna=Some(99_500_000), m=497_500, p=99_002_500,
    // min_sale_output == max(F, Q(quoted)) == 99_002_500, expected_route == Some(Swap)
}
#[test] fn quote_without_simulation_has_no_signable_sale() { /* pair query errors -> quoted_luna None, sale.available false, reason NoSimulation */ }
#[test] fn quote_redeem_only_reports_no_route() {}
#[test] fn quote_reports_closed_pool() { /* paused -> sale unavailable PoolClosed */ }
#[test] fn quote_reports_preview_refusal_code() { /* PreviewOutcome::Refused{code:9} -> reason contains code 9 */ }
#[test] fn quote_rejects_zero_fee_leg() { /* amount 199 -> h = 0 -> ZeroFeeLeg */ }
#[test] fn quote_below_seed_backing_unavailable() { /* b_safe < min_pool_backing -> PoolBelowSeed */ }
```

- [ ] **Step 2: Run `cargo test -p pfc-lst-to-xluna quote`** and confirm it fails.

- [ ] **Step 3: Implement `evaluate_sale` and the query.** The order is:
  1. Snapshot: it must be open and at least the seed.
  2. V(R) through the adapter. If the adapter reports a rate time, apply `max_rate_age`.
  3. Pair simulation, giving `d_sim = return_amount`.
  4. F, and the `min_claim_luna` check on simulated P.
  5. Preview of P.
  6. The checks on X, the remaining allowance, the projected value bound (`value_bound_ok(x, b_hat, s_hat, p)`) and the suggested minimum.

  Q depends on the holder's signed `quoted_luna`, so the quote reports F and execution applies `max(F, Q)`.

- [ ] **Step 4: Run `cargo test -p pfc-lst-to-xluna quote`** and confirm it passes.

- [ ] **Step 5: Commit** with message `feat(lst-to-xluna): quote with fee legs, floors, preview and availability`.

---

### Task 9: Convert intake and validation

**Files:**
- Create: `contracts/lst-to-xluna/src/intake.rs`, `src/testing/intake.rs`
- Modify: `src/msg.rs`, `src/state.rs`, `src/contract.rs`

**Interfaces:**
- Consumes: `evaluate_sale` (Task 8), `load_open_market` (Task 7).
- Produces:
  - `ConvertParams { route: RouteMode, min_xluna: Uint128, min_luna: Option<Uint128>, quoted_luna: Uint128, deadline_height: u64, expected_terms_version: u64 }`
  - `ExecuteMsg::Receive(Cw20ReceiveMsg)` carries `Cw20HookMsg::Convert(ConvertParams)`
  - `ExecuteMsg::Convert(ConvertParams)` is for native LSTs, with exactly one coin attached.
  - `intake::accept(deps, env, holder: Addr, asset_key: String, amount: Uint128, p: ConvertParams) -> Result<Response, ContractError>`
  - `state::ActiveOp { id: u64, holder: Addr, asset_key: String, h: Uint128, r: Uint128, min_out: Uint128, min_xluna: Uint128, luna_before: Uint128, xluna_before: Uint128, p: Uint128 /* set in swap reply */, operation_id: String }`, stored in `ACTIVE_OP: Item<ActiveOp>`
  - `OP_SEQ: Item<u64>`
  - `REPLY_SWAP: u64 = 1`
- Rejections, in order:
  1. `ACTIVE_OP` is present: `OperationInProgress`. This applies to every `execute` entry, not only convert.
  2. `env.block.height >= deadline_height`: `DeadlineExpired`.
  3. Unknown asset or wrong CW20 sender. A `Receive` whose `info.sender` is not a registered CW20 market returns `UnsupportedToken`.
  4. Mixed or extra funds, or funds attached to `Receive`: `InvalidFunds`.
  5. `amount == 0`: `ZeroAmount`.
  6. Paused intake or module fault, via `load_open_market`.
  7. `expected_terms_version != market.terms_version`: `StaleTerms`.
  8. `route == RedeemOnly`: `RouteDisabled`. For `SwapOnly` or `Auto`: `min_xluna == 0` or `quoted_luna == 0` gives `MissingSignedTerms`.
  9. `evaluate_sale` fails: `SaleUnavailable(reason)`. Under `Auto` in Plan 1 this reverts too, since holder redemption is disabled.
  10. `d_sim < max(F, Q)`: `BelowMinSaleOutput`.
  11. `x < min_xluna`: `BelowMinXluna`.
- On success, save `ActiveOp` with the pre-balances of `uluna` and `uxluna` from bank queries, then return the swap submessage (Task 10).

- [ ] **Step 1: Write the failing tests.** Each rejection test also asserts that `ACTIVE_OP` is absent and that no message was returned.

```rust
#[test] fn rejects_mixed_native_funds() {}
#[test] fn rejects_unregistered_cw20() {}
#[test] fn rejects_direct_receive_imitation() { /* ExecuteMsg::Receive sent by "mallory" with sender field = holder -> UnsupportedToken */ }
#[test] fn rejects_zero_amount() {}
#[test] fn rejects_deadline_equality() { /* deadline_height == env.block.height -> DeadlineExpired */ }
#[test] fn rejects_stale_terms_version_on_cw20_and_native() {}
#[test] fn rejects_when_paused_or_faulted() {}
#[test] fn redeem_only_reverts_without_holder_redemption() {}
#[test] fn swap_only_requires_positive_signed_terms() {}
#[test] fn rejects_min_xluna_one_above_preview() { /* X = 100_000, min_xluna 100_001 -> BelowMinXluna; 100_000 accepted */ }
#[test] fn rejects_front_run_below_quote_bound() { /* quoted 99_500_000 @50bps, simulation now 99_002_499 -> BelowMinSaleOutput; 99_002_500 accepted */ }
#[test] fn rejects_simulated_p_below_min_claim() { /* P one uluna below -> SaleUnavailable(BelowMinClaim); equality accepted */ }
#[test] fn execute_rejected_while_operation_active() { /* seed ACTIVE_OP; any ExecuteMsg -> OperationInProgress */ }
```

- [ ] **Step 2: Run `cargo test -p pfc-lst-to-xluna intake`** and confirm it fails.

- [ ] **Step 3: Implement `intake.rs`** and route `Receive` and `Convert` to it from `contract::execute`. Put the `ACTIVE_OP` guard at the top of `execute`.

- [ ] **Step 4: Run `cargo test -p pfc-lst-to-xluna intake`** and confirm it passes.

- [ ] **Step 5: Commit** with message `feat(lst-to-xluna): validated convert intake for CW20 and native LSTs`.

---

### Task 10: Swap dispatch and swap reply

**Files:**
- Create: `contracts/lst-to-xluna/src/sale.rs`, `src/testing/sale.rs`
- Modify: `src/contract.rs` (`reply`), `src/intake.rs` (call `sale::dispatch_swap`)

**Interfaces:**
- Consumes: `ActiveOp`, `REPLY_SWAP` (Task 9); `pledge::query_preview` and `pledge::deposit_msg` (Task 4); math (Task 3).
- Produces:
  - `sale::dispatch_swap(market: &Market, op: &ActiveOp, sim_return: Uint128) -> Result<SubMsg, ContractError>`.
    - For CW20: `Cw20ExecuteMsg::Send` to the pair with `Cw20HookMsg::Swap`.
    - For native: `PairExecuteMsg::Swap` with the funds attached.
    - Always set `belief_price = Decimal::from_ratio(r, sim_return)` and `max_spread = 1 − min_out / sim_return`, capped at Astroport's 0.5. Set `to: None`.
    - Use `ReplyOn::Success`.
  - `sale::on_swap_reply(deps, env) -> Result<Response, ContractError>`:
    1. `d = luna_now − luna_before`, using checked subtraction.
    2. Require `d ≥ min_out`, or fail with `InsufficientFill`.
    3. Compute `(m, p)` and require `p ≥ min_claim_luna`, or fail with `BelowMinClaim`.
    4. Run a fresh `query_preview(p)`. It must be `Success` with `x ≥ min_xluna` and `value_bound_ok(x, b_hat, s_hat, p)`, or fail with `PreviewRejected`.
    5. Re-check `module_fault`.
    6. Set `op.p`. `op.operation_id` is `format!("lst2x-{}", op.id)`: Pledge scopes IDs to the signer and refuses more than 64 bytes, so a contract address does not fit.
    7. Return a `SubMsg::reply_on_success(deposit_msg(contract, contract, p, min_xluna, env.block.height + 1, &op_id), REPLY_DEPOSIT)`.
  - `REPLY_DEPOSIT: u64 = 2`
- The contract never queues redemption after an attempted swap. Any error here reverts the whole transaction, including the original LST transfer.

- [ ] **Step 1: Write the failing tests.** Each test drives `execute` and then `reply`, using `MockQuerier` balance updates between them to stand in for the swap's effect.

```rust
#[test] fn swap_message_carries_explicit_belief_price_and_max_spread() { /* both Some(..), values per formula, cw20 and native shapes */ }
#[test] fn under_minimum_fill_reverts() { /* bank delta = min_out - 1 -> InsufficientFill */ }
#[test] fn short_fill_not_covered_by_unrelated_luna() { /* contract pre-holds 1_000_000_000 uluna; delta short by 1 -> InsufficientFill */ }
#[test] fn actual_p_below_min_claim_reverts() { /* fill differs from simulation so P = min_claim_luna - 1 */ }
#[test] fn second_preview_refusal_reverts() { /* preview Refused{code:9} -> PreviewRejected */ }
#[test] fn fault_set_between_previews_reverts() { /* toggle MARKETS fault before reply -> ModuleFault */ }
#[test] fn deposit_message_fields() { /* signer=recipient=contract, amount p uluna, min_shares = min_xluna, deadline = height+1, operation_id unique per op */ }
```

- [ ] **Step 2: Run `cargo test -p pfc-lst-to-xluna sale`** and confirm it fails.

- [ ] **Step 3: Implement `dispatch_swap`, `on_swap_reply`** and the `reply` routing. A reply ID that does not match the active operation returns `UnknownReply`.

- [ ] **Step 4: Run `cargo test -p pfc-lst-to-xluna sale`** and confirm it passes.

- [ ] **Step 5: Commit** with message `feat(lst-to-xluna): swap with explicit spread bounds and measured proceeds`.

---

### Task 11: Deposit reply, payout, fee inventory and balances

**Files:**
- Modify: `contracts/lst-to-xluna/src/sale.rs`, `src/state.rs`, `src/queries.rs`, `src/msg.rs`
- Create: `src/testing/payout.rs`

**Interfaces:**
- Consumes: `ActiveOp` and `REPLY_DEPOSIT` (Task 10); `query_snapshot` (Task 4); `value_bound_ok` (Task 3).
- Produces:
  - `sale::on_deposit_reply(deps, env) -> Result<Response, ContractError>`:
    1. `x_actual = xluna_now − xluna_before`; zero fails with `ZeroMint`.
    2. `x_actual ≥ min_xluna`.
    3. Query the post-deposit snapshot, giving `B_after = b_safe` and `S_after = supply`. A failed query fails with `PoolQueryFailed`.
    4. `value_bound_ok(x_actual, B_after, S_after, p)`, or fail with `ValueBoundFailed`.
    5. `BankMsg::Send` of `x_actual` uxluna to `op.holder`.
    6. `FEE_INVENTORY[asset_key].lst += h` and `.luna += m`.
    7. `POOL_GENERATION += 1`.
    8. Remove `ACTIVE_OP`.
    9. Emit event `lst2x/converted` with attributes `op_id, asset, holder, input, h, r, d, m, p, x, operation_id, route=swap`.
  - `state::FeeInventory { lst: Uint128, luna: Uint128 }` in `FEE_INVENTORY: Map<&str, FeeInventory>`
  - `state::POOL_GENERATION: Item<u64>`. Plan 3 uses it to invalidate pause observations; a successful sale is an open-status execution.
  - `QueryMsg::Balances {}` returns `BalancesResponse { per_market: Vec<(String, FeeInventory)>, holdings: Vec<Coin /* uluna, uxluna, native LSTs */>, unassigned: Vec<Coin> }`, where `unassigned = holdings − accounted`, saturating at zero, with a negative difference reported as a deficit flag.

- [ ] **Step 1: Write the failing tests:**

```rust
#[test] fn compounding_fixture_pays_full_mint() {
    // B=S=1_000_000, rewards 100_000 -> preview X=100_000 for P=110_000; post B_after=1_210_000,S_after=1_100_000
    // signed min 100_000 -> holder receives exactly 100_000 uxluna, one BankMsg
}
#[test] fn compounding_fixture_rejects_min_one_above() { /* min_xluna 100_001 -> intake BelowMinXluna */ }
#[test] fn fractional_backing_passes_signed_min() { /* X_actual 999_999, B_after 1_900_000, S_after 2_000_000, P 950_000, min 999_999 -> paid */ }
#[test] fn fractional_backing_rejects_min_1_000_000() { /* -> BelowMinXluna, full rollback (Err) */ }
#[test] fn mint_one_unit_below_bound_reverts() { /* x_actual such that floor(x*B/S) = ceil(P*.9999) - 1 -> ValueBoundFailed */ }
#[test] fn zero_mint_reverts() {}
#[test] fn post_deposit_query_failure_reverts() {}
#[test] fn unrelated_xluna_does_not_fill_gap() { /* contract pre-holds 5_000_000 uxluna; delta short -> Err */ }
#[test] fn fee_inventory_booked_once() { /* after success: FEE_INVENTORY == {lst: 400_000, luna: 497_500} for the 80 LST example; ACTIVE_OP absent; POOL_GENERATION incremented */ }
#[test] fn balances_report_unassigned_transfer() { /* send 7 uluna directly -> unassigned shows 7 uluna, no credit */ }
#[test] fn conservation_over_random_amounts() {
    // deterministic LCG over 200 (amount, issuer rate, pool rate) cases:
    // h + r == a; m + p == d; holder xluna * B_after / S_after >= ceil(p * 0.9999); fee inventory delta == (h, m)
}
```

- [ ] **Step 2: Run `cargo test -p pfc-lst-to-xluna payout`** and confirm it fails.

- [ ] **Step 3: Implement `on_deposit_reply`, the fee inventory and the `Balances` query.**

- [ ] **Step 4: Run `cargo test --all`** and confirm everything passes, including the earlier tasks.

- [ ] **Step 5: Commit** with message `feat(lst-to-xluna): verified mint, holder payout and fee inventory`.

---

### Task 12: Migrate entry point and wasm build check

**Files:**
- Modify: `contracts/lst-to-xluna/src/contract.rs`, `justfile`
- Create: `src/testing/migrate.rs`

**Interfaces:**
- Produces:
  - `MigrateMsg {}`
  - `migrate` runs `assert_chain`, refuses to downgrade a cw2 version, requires `ACTIVE_OP` to be absent, and leaves every Plan 1 item unchanged: config, ownership, approved adapters, markets with terms versions, fee inventory, `OP_SEQ` and `POOL_GENERATION`.
  - `just check-wasm` already covers `artifacts/*.wasm`. Add `just check-xluna`, which runs `cargo build --release --target wasm32-unknown-unknown -p pfc-lst-to-xluna -p pfc-lst-adapter-steak -p pfc-lst-adapter-eris` followed by `cosmwasm-check`.

- [ ] **Step 1: Write the failing tests:**

```rust
#[test] fn migrate_preserves_state() { /* register market, run a sale, migrate -> every item byte-identical */ }
#[test] fn migrate_rejects_wrong_chain() {}
#[test] fn migrate_rejects_downgrade() {}
```

- [ ] **Step 2: Run `cargo test -p pfc-lst-to-xluna migrate`** and confirm it fails.

- [ ] **Step 3: Implement `migrate`** and the `justfile` recipe.

- [ ] **Step 4: Run `cargo test -p pfc-lst-to-xluna migrate`, then `just optimize && just check-wasm`.** Expected: the tests pass, and no function in `pfc_lst_to_xluna.wasm`, `pfc_lst_adapter_steak.wasm` or `pfc_lst_adapter_eris.wasm` exceeds 100 locals.

- [ ] **Step 5: Commit** with message `feat(lst-to-xluna): migrate entry point and wasm checks`.

---

## Out of scope for Plan 1, by spec section

| Spec section | Plan |
| --- | --- |
| "Required Pledge chain change": the chain side of the queries, gas qualification | 2 |
| "Sizing a queued redemption", "Signing when availability changes", Execution steps 5 to 8, "Settlement order", "Batch accounting and bounded work", "Finding claims and batches after a restart", `observe_pool`, `withdraw_luna`, `update_minimum`, `replace_adapter`, `write_off_batch` | 3 |
| Execution step 9, `provide_fees`, `manage`, `redeem_protocol_lst`, `return_to_treasury`, `set_liquidity_managers`, "Wind-down", full balance buckets and treasury freezes | 4 |
| Issuer upgrades in "Issuer readiness" and "Payments outside collection" | 5 |
| "Acceptance evidence": live rows, the deployment record and "Still to decide" items 1 to 5 | 6 |
