use std::str::FromStr;

use cosmwasm_std::{
    CosmosMsg, Decimal, Env, Fraction, ReplyOn, Response, Uint128, WasmMsg, coin, from_json,
    testing::MOCK_CONTRACT_ADDR,
};
use cw20::Cw20ExecuteMsg;
use pfc_lst_adapter::AssetRef;
use prost::Message;

use super::helpers::*;
use crate::{
    astroport::{AssetInfo, Cw20HookMsg, PairExecuteMsg},
    error::ContractError,
    msg::ConvertParams,
    pledge::{PreviewOutcome, wire::MsgDeposit},
    sale::{REPLY_DEPOSIT, REPLY_SWAP},
    state::{ACTIVE_OP, MARKETS},
};

const AMOUNT: u128 = 80_000_000;

fn u(amount: u128) -> Uint128 {
    Uint128::new(amount)
}

fn started(asset: AssetRef) -> (MockDeps, Env, Response) {
    let (mut deps, env) = setup_open(asset.clone());
    let res = convert(&mut deps, &env, &asset, AMOUNT, default_convert()).unwrap();
    (deps, env, res)
}

/// Swap that pays `output` uluna.
fn swap_pays(output: u128) -> (MockDeps, Env, Result<Response, ContractError>) {
    let (mut deps, env, _) = started(cw20_lst());
    credit(&mut deps, &env, "uluna", output);
    let res = reply_ok(&mut deps, &env, REPLY_SWAP);
    (deps, env, res)
}

fn wasm_execute(res: &Response) -> (String, cosmwasm_std::Binary, Vec<cosmwasm_std::Coin>) {
    assert_eq!(res.messages.len(), 1);
    assert_eq!(res.messages[0].reply_on, ReplyOn::Success);
    assert_eq!(res.messages[0].id, REPLY_SWAP);
    match res.messages[0].msg.clone() {
        CosmosMsg::Wasm(WasmMsg::Execute {
            contract_addr,
            msg,
            funds,
        }) => (contract_addr, msg, funds),
        msg => panic!("unexpected message {msg:?}"),
    }
}

/// 79,600,000 / 99,500,000 = 0.8 exactly, and 99,002,500 / 99,500,000 = 0.995 exactly.
#[test]
fn swap_message_carries_explicit_belief_price_and_max_spread() {
    let belief_price = Some(Decimal::from_str("0.8").unwrap());
    let max_spread = Some(Decimal::from_str("0.005").unwrap());

    let (_, _, res) = started(cw20_lst());
    let (contract, msg, funds) = wasm_execute(&res);
    assert_eq!((contract.as_str(), funds), ("lst_token", vec![]));
    let Cw20ExecuteMsg::Send {
        contract,
        amount,
        msg,
    } = from_json(msg).unwrap()
    else {
        panic!("not a send");
    };
    assert_eq!((contract.as_str(), amount), ("pair", u(79_600_000)));
    assert_eq!(from_json::<Cw20HookMsg>(msg).unwrap(), Cw20HookMsg::Swap {
        belief_price,
        max_spread,
        to: None,
    });

    let (_, _, res) = started(native_lst());
    let (contract, msg, funds) = wasm_execute(&res);
    assert_eq!(contract, "pair");
    assert_eq!(funds, vec![coin(79_600_000, "factory/hub/lst")]);
    let PairExecuteMsg::Swap {
        offer_asset,
        belief_price: price,
        max_spread: spread,
        to,
    } = from_json(msg).unwrap();
    assert_eq!(offer_asset.info, AssetInfo::native("factory/hub/lst"));
    assert_eq!(offer_asset.amount, u(79_600_000));
    assert_eq!((price, spread, to), (belief_price, max_spread, None));
}

/// Astroport's `assert_max_spread` with a belief price.
fn pair_accepts(offer: Uint128, output: Uint128, belief: Decimal, max_spread: Decimal) -> bool {
    let expected = offer * belief.inv().unwrap();
    max_spread <= Decimal::percent(50)
        && (output >= expected || Decimal::from_ratio(expected - output, expected) <= max_spread)
}

/// Whenever the output meets the converter's bound, the pair accepts it too.
#[test]
fn the_pair_check_is_never_stricter_than_the_bound() {
    let mut seed = 7u128;
    let mut next = |max: u128| {
        seed = seed * 6_364_136_223_846_793_005 % (1 << 61);
        1 + (seed >> 8) % max
    };
    for _ in 0..500 {
        let (mut deps, env) = setup_open(cw20_lst());
        set_pool(&mut deps, pool_of(1_100_000_000_000_000, 1_000_000_000_000_000));
        // Sales near redemption value, on issuers worth 0.1 uluna to 1,000 LUNA per unit. The more
        // a unit is worth, the more digits the belief price loses.
        let scale = 10u128.pow(next(9) as u32 - 1);
        let amount = (10_000_000 + next(1_000_000_000_000)) / scale + 1_000;
        let rate = (1_000 + next(99_000)) * scale;
        set_adapter(&mut deps, "adapter", cw20_lst(), rate, 10_000);
        let value = u(amount - amount * 50 / 10_000).multiply_ratio(rate, 10_000u128).u128();
        let output = value - next(value / 100) + 1;
        set_sale_output(&mut deps, &cw20_lst(), Some(output));
        let params = ConvertParams {
            min_xluna: u(1),
            quoted_luna: u(output + next(output / 200) - 1),
            ..default_convert()
        };
        let res = convert(&mut deps, &env, &cw20_lst(), amount, params).unwrap();
        let op = ACTIVE_OP.load(&deps.storage).unwrap();

        let (_, msg, _) = wasm_execute(&res);
        let Cw20ExecuteMsg::Send {
            msg,
            ..
        } = from_json(msg).unwrap()
        else {
            panic!("not a send");
        };
        let Cw20HookMsg::Swap {
            belief_price,
            max_spread,
            ..
        } = from_json(msg).unwrap();
        for out in [op.min_out, u(output)] {
            assert!(
                pair_accepts(op.r, out, belief_price.unwrap(), max_spread.unwrap()),
                "{op:?} {belief_price:?} {max_spread:?}"
            );
        }
    }
}

/// A low-decimal LST against uluna: truncating R / simulation makes Astroport expect
/// 1,000,000,000,010 instead of 1,000,000,000,001. Even an unchanged quote fails at zero tolerance.
#[test]
fn unequal_asset_units_do_not_make_the_pair_reject_a_qualifying_fill() {
    for asset in [cw20_lst(), native_lst()] {
        for tolerance in [0, 50] {
            let (mut deps, env) = setup_open(asset.clone());
            let key = crate::markets::asset_key(&asset);
            MARKETS
                .update(&mut deps.storage, &key, |market| -> Result<_, ContractError> {
                    let mut market = market.unwrap();
                    market.decimals = 0;
                    market.params.swap_tolerance_bps = tolerance;
                    Ok(market)
                })
                .unwrap();
            let simulated = 1_000_000_000_001;
            set_pool(&mut deps, pool_of(1_000_000_000_000_000, 1_000_000_000_000_000));
            set_adapter(&mut deps, "adapter", asset.clone(), simulated, 99_500);
            set_sale_output(&mut deps, &asset, Some(simulated));
            let params = ConvertParams {
                min_xluna: u(1),
                quoted_luna: u(simulated),
                ..default_convert()
            };
            let res = convert(&mut deps, &env, &asset, 100_000, params).unwrap();
            let op = ACTIVE_OP.load(&deps.storage).unwrap();
            let (_, msg, _) = wasm_execute(&res);
            let (belief, spread) = match &asset {
                AssetRef::Cw20(_) => {
                    let Cw20ExecuteMsg::Send {
                        msg,
                        ..
                    } = from_json(msg).unwrap()
                    else {
                        panic!("not a send");
                    };
                    let Cw20HookMsg::Swap {
                        belief_price,
                        max_spread,
                        ..
                    } = from_json(msg).unwrap();
                    (belief_price.unwrap(), max_spread.unwrap())
                },
                AssetRef::Native(_) => {
                    let PairExecuteMsg::Swap {
                        belief_price,
                        max_spread,
                        ..
                    } = from_json(msg).unwrap();
                    (belief_price.unwrap(), max_spread.unwrap())
                },
            };
            for output in [op.min_out, u(simulated)] {
                assert!(
                    pair_accepts(op.r, output, belief, spread),
                    "offer={} output={output} belief={belief} spread={spread}",
                    op.r
                );
            }
            // The permissive advisory price must not weaken the converter's exact floor.
            credit(&mut deps, &env, "uluna", op.min_out.u128() - 1);
            assert!(matches!(
                reply_ok(&mut deps, &env, REPLY_SWAP),
                Err(ContractError::InsufficientFill { .. })
            ));
        }
    }
}

#[test]
fn under_minimum_fill_reverts() {
    let (_, _, res) = swap_pays(99_002_499);
    let short = ContractError::InsufficientFill {
        min: u(99_002_500),
        actual: u(99_002_499),
    };
    assert_eq!(res.unwrap_err(), short);
    swap_pays(99_002_500).2.unwrap();
}

#[test]
fn short_fill_not_covered_by_unrelated_luna() {
    let (mut deps, env) = setup_open(cw20_lst());
    credit(&mut deps, &env, "uluna", 1_000_000_000);
    convert(&mut deps, &env, &cw20_lst(), AMOUNT, default_convert()).unwrap();
    credit(&mut deps, &env, "uluna", 99_002_499);
    let err = reply_ok(&mut deps, &env, REPLY_SWAP).unwrap_err();
    assert!(matches!(err, ContractError::InsufficientFill { .. }), "{err:?}");
}

/// A fill within tolerance, but whose principal is one uluna below the market's minimum.
#[test]
fn actual_p_below_min_claim_reverts() {
    for (min_claim, ok) in [(98_507_489, false), (98_507_488, true)] {
        let (mut deps, env, _) = started(cw20_lst());
        MARKETS
            .update(&mut deps.storage, LST, |market| -> Result<_, ContractError> {
                let mut market = market.unwrap();
                market.params.min_claim_luna = u(min_claim);
                Ok(market)
            })
            .unwrap();
        credit(&mut deps, &env, "uluna", 99_002_500);
        let res = reply_ok(&mut deps, &env, REPLY_SWAP);
        if ok {
            res.unwrap();
        } else {
            let below = ContractError::BelowMinClaim {
                min: u(98_507_489),
                actual: u(98_507_488),
            };
            assert_eq!(res.unwrap_err(), below);
        }
    }
}

#[test]
fn second_preview_refusal_reverts() {
    let (mut deps, env, _) = started(cw20_lst());
    credit(&mut deps, &env, "uluna", 99_500_000);
    let refused = PreviewOutcome::Refused {
        code: 9,
        requested: None,
    };
    set_preview(&mut deps, refused);
    let err = reply_ok(&mut deps, &env, REPLY_SWAP).unwrap_err();
    assert!(matches!(err, ContractError::PreviewRejected { .. }), "{err:?}");
}

/// The fill is within tolerance but mints less than the holder signed.
#[test]
fn second_preview_below_signed_minimum_reverts() {
    let (_, _, res) = swap_pays(99_002_500);
    res.unwrap();
    let (mut deps, env) = setup_open(cw20_lst());
    let signed = ConvertParams {
        min_xluna: u(90_002_272),
        ..default_convert()
    };
    convert(&mut deps, &env, &cw20_lst(), AMOUNT, signed).unwrap();
    credit(&mut deps, &env, "uluna", 99_499_000);
    let err = reply_ok(&mut deps, &env, REPLY_SWAP).unwrap_err();
    assert!(matches!(err, ContractError::PreviewRejected { .. }), "{err:?}");
}

#[test]
fn fault_set_between_previews_reverts() {
    let (mut deps, env, _) = started(cw20_lst());
    credit(&mut deps, &env, "uluna", 99_500_000);
    MARKETS
        .update(&mut deps.storage, LST, |market| -> Result<_, ContractError> {
            let mut market = market.unwrap();
            market.module_fault = true;
            Ok(market)
        })
        .unwrap();
    let err = reply_ok(&mut deps, &env, REPLY_SWAP).unwrap_err();
    assert_eq!(err, ContractError::ModuleFault {});
}

#[test]
fn deposit_message_fields() {
    let (_, _, res) = swap_pays(99_500_000);
    let res = res.unwrap();
    assert_eq!(res.messages.len(), 1);
    assert_eq!(res.messages[0].reply_on, ReplyOn::Success);
    assert_eq!(res.messages[0].id, REPLY_DEPOSIT);
    let CosmosMsg::Stargate {
        value,
        ..
    } = &res.messages[0].msg
    else {
        panic!("not a stargate message");
    };
    let msg = MsgDeposit::decode(value.as_slice()).unwrap();
    assert_eq!(
        (msg.signer.as_str(), msg.recipient.as_str()),
        (MOCK_CONTRACT_ADDR, MOCK_CONTRACT_ADDR)
    );
    assert_eq!(msg.amount.unwrap().amount, "99002500");
    assert_eq!(msg.min_shares, "89500000");
    assert_eq!(msg.deadline_height, 1_001);
    assert_eq!(msg.operation_id, "lst2x-1");
}

/// Pledge refuses operation IDs over 64 bytes.
#[test]
fn operation_id_fits_pledge_at_any_sequence() {
    let (mut deps, env) = setup_open(cw20_lst());
    crate::state::OP_SEQ.save(&mut deps.storage, &(u64::MAX - 1)).unwrap();
    convert(&mut deps, &env, &cw20_lst(), AMOUNT, default_convert()).unwrap();
    assert!(ACTIVE_OP.load(&deps.storage).unwrap().operation_id.len() <= 64);
}

#[test]
fn replies_must_match_the_operation() {
    let (mut deps, env) = setup_open(cw20_lst());
    let unknown = |id| ContractError::UnknownReply {
        id,
    };
    assert_eq!(reply_ok(&mut deps, &env, REPLY_SWAP).unwrap_err(), unknown(REPLY_SWAP));

    convert(&mut deps, &env, &cw20_lst(), AMOUNT, default_convert()).unwrap();
    assert_eq!(reply_ok(&mut deps, &env, REPLY_DEPOSIT).unwrap_err(), unknown(REPLY_DEPOSIT));
    assert_eq!(reply_ok(&mut deps, &env, 9).unwrap_err(), unknown(9));

    credit(&mut deps, &env, "uluna", 99_500_000);
    reply_ok(&mut deps, &env, REPLY_SWAP).unwrap();
    assert_eq!(reply_ok(&mut deps, &env, REPLY_SWAP).unwrap_err(), unknown(REPLY_SWAP));
}
