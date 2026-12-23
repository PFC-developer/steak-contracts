use cosmwasm_std::{Env, Response, Uint128, from_json, testing::mock_info};
use pfc_lst_adapter::AssetRef;

use super::helpers::*;
use crate::{
    astroport::AssetInfo,
    contract::{execute, query, sudo},
    error::ContractError,
    markets::load_open_market,
    msg::{ExecuteMsg, MarketParams, MarketResponse, OwnerMsg, QueryMsg, SudoMsg},
    state::Market,
};

fn owner(deps: &mut MockDeps, env: &Env, msg: OwnerMsg) -> Result<Response, ContractError> {
    execute(deps.as_mut(), env.clone(), mock_info("owner", &[]), ExecuteMsg::Owner(msg))
}

/// Contracts for a valid registration of the CW20 LST, not yet registered.
fn setup_unregistered() -> (MockDeps, Env) {
    let (mut deps, env) = setup();
    set_adapter(&mut deps, "adapter", cw20_lst(), 125, 100);
    set_pair(&mut deps, "pair", pair_assets(&cw20_lst()), None);
    set_factory(&mut deps, "pair");
    (deps, env)
}

fn setup_market() -> (MockDeps, Env) {
    let (mut deps, env) = setup();
    register_test_market(&mut deps, &env, cw20_lst());
    (deps, env)
}

fn register(deps: &mut MockDeps, env: &Env) -> Result<Response, ContractError> {
    owner(deps, env, register_msg(cw20_lst(), "adapter", "pair"))
}

fn register_with(params: MarketParams) -> Result<Response, ContractError> {
    let (mut deps, env) = setup_unregistered();
    let mut msg = register_msg(cw20_lst(), "adapter", "pair");
    if let OwnerMsg::RegisterMarket {
        params: p,
        ..
    } = &mut msg
    {
        *p = params;
    }
    owner(&mut deps, &env, msg)
}

fn market(deps: &MockDeps, env: &Env) -> Market {
    let msg = QueryMsg::Market {
        asset: LST.to_string(),
    };
    let res: MarketResponse = from_json(query(deps.as_ref(), env.clone(), msg).unwrap()).unwrap();
    assert_eq!(res.terms_version, res.market.terms_version);
    res.market
}

fn set_tolerance(bps: u16) -> OwnerMsg {
    OwnerMsg::SetLimits {
        asset: LST.to_string(),
        params: MarketParams {
            swap_tolerance_bps: bps,
            ..default_params()
        },
    }
}

fn pause(paused: bool) -> OwnerMsg {
    let asset = Some(LST.to_string());
    if paused {
        OwnerMsg::Pause {
            asset,
        }
    } else {
        OwnerMsg::Resume {
            asset,
        }
    }
}

fn fault(faulty: bool) -> SudoMsg {
    SudoMsg::SetModuleFault {
        asset: LST.to_string(),
        faulty,
    }
}

#[test]
fn new_market_starts_paused_with_redemption_disabled() {
    let (mut deps, env) = setup_unregistered();
    register(&mut deps, &env).unwrap();
    let market = market(&deps, &env);
    assert!(market.paused && !market.module_fault);
    assert!(market.qualified.pricing);
    assert!(!market.qualified.holder_redemption && !market.qualified.protocol_redemption);
    assert_eq!(market.terms_version, 1);
    assert_eq!(market.adapter_code_id, 7);
    assert_eq!(market.issuer, "hub");
}

#[test]
fn register_rejects_unapproved_adapter_code() {
    let (mut deps, env) = setup_unregistered();
    deps.querier.contract_code_ids.insert("adapter".to_string(), 8);
    assert_eq!(register(&mut deps, &env).unwrap_err(), ContractError::UnapprovedAdapter {
        code_id: 8,
    });
}

#[test]
fn register_rejects_adapter_for_another_token() {
    let (mut deps, env) = setup_unregistered();
    set_adapter(&mut deps, "adapter", native_lst(), 125, 100);
    assert_eq!(register(&mut deps, &env).unwrap_err(), ContractError::AdapterMismatch {});
}

#[test]
fn register_rejects_pair_composition_mismatch() {
    let asset = AssetInfo::from(&cw20_lst());
    for infos in [
        vec![asset.clone(), AssetInfo::native("uother")],
        vec![asset.clone(), asset.clone()],
        vec![asset.clone(), AssetInfo::native("uluna"), AssetInfo::native("uother")],
    ] {
        let (mut deps, env) = setup_unregistered();
        set_pair(&mut deps, "pair", infos, None);
        assert_eq!(register(&mut deps, &env).unwrap_err(), ContractError::PairMismatch {});
    }
}

#[test]
fn register_rejects_pair_not_from_factory() {
    let (mut deps, env) = setup_unregistered();
    set_factory(&mut deps, "other_pair");
    assert_eq!(register(&mut deps, &env).unwrap_err(), ContractError::PairMismatch {});
}

#[test]
fn register_rejects_duplicate_identity() {
    let (mut deps, env) = setup_market();
    set_adapter(&mut deps, "adapter2", native_lst(), 125, 100);
    for msg in [
        register_msg(cw20_lst(), "adapter2", "pair2"),
        register_msg(native_lst(), "adapter", "pair2"),
        register_msg(native_lst(), "adapter2", "pair"),
    ] {
        let err = owner(&mut deps, &env, msg).unwrap_err();
        assert!(matches!(err, ContractError::DuplicateIdentity { .. }), "{err:?}");
    }
    set_pair(&mut deps, "pair2", pair_assets(&native_lst()), None);
    set_factory(&mut deps, "pair2");
    owner(&mut deps, &env, register_msg(native_lst(), "adapter2", "pair2")).unwrap();
}

#[test]
fn register_rejects_pool_denoms_as_input() {
    let (mut deps, env) = setup_unregistered();
    for denom in ["uluna", "uxluna"] {
        let msg = register_msg(AssetRef::Native(denom.to_string()), "adapter", "pair");
        assert_eq!(owner(&mut deps, &env, msg).unwrap_err(), ContractError::UnsupportedToken {});
    }
}

#[test]
fn register_rejects_short_abandon_after() {
    let params = MarketParams {
        abandon_after: 15_551_999,
        ..default_params()
    };
    assert_eq!(register_with(params).unwrap_err(), ContractError::AbandonAfterTooShort {
        min: 15_552_000,
    });
}

#[test]
fn register_rejects_min_claim_below_bound() {
    let params = |min_claim_luna| MarketParams {
        n_val: 32,
        min_claim_luna: Uint128::new(min_claim_luna),
        ..default_params()
    };
    assert_eq!(register_with(params(1_339_999)).unwrap_err(), ContractError::MinClaimTooLow {
        min: Uint128::new(1_340_000),
    });
    register_with(params(1_340_000)).unwrap();
}

#[test]
fn register_rejects_bps_above_one_hundred_percent() {
    let too_high = ContractError::InvalidBps {
        bps: 10_001,
    };
    let tolerance = MarketParams {
        swap_tolerance_bps: 10_001,
        ..default_params()
    };
    let margin = MarketParams {
        min_luna_margin_bps: 10_001,
        ..default_params()
    };
    assert_eq!(register_with(tolerance).unwrap_err(), too_high);
    assert_eq!(register_with(margin).unwrap_err(), too_high);
}

#[test]
fn set_limits_bumps_version_and_validates() {
    let (mut deps, env) = setup_market();
    owner(&mut deps, &env, set_tolerance(60)).unwrap();
    assert_eq!(market(&deps, &env).terms_version, 2);
    assert_eq!(market(&deps, &env).params.swap_tolerance_bps, 60);
    assert!(owner(&mut deps, &env, set_tolerance(10_001)).is_err());
    assert_eq!(market(&deps, &env).terms_version, 2);
}

#[test]
fn restoring_a_value_still_bumps_version() {
    let (mut deps, env) = setup_market();
    owner(&mut deps, &env, set_tolerance(60)).unwrap();
    owner(&mut deps, &env, set_tolerance(50)).unwrap();
    assert_eq!(market(&deps, &env).terms_version, 3);
    assert_eq!(market(&deps, &env).params, default_params());
}

#[test]
fn sudo_set_limits_bumps_version() {
    let (mut deps, env) = setup_market();
    sudo(deps.as_mut(), env.clone(), SudoMsg::Owner(set_tolerance(60))).unwrap();
    assert_eq!(market(&deps, &env).terms_version, 2);
}

#[test]
fn market_opens_only_when_nothing_blocks_it() {
    let (mut deps, env) = setup_market();
    let open = |deps: &MockDeps| load_open_market(&deps.storage, LST).map(|_| ());

    owner(&mut deps, &env, pause(false)).unwrap();
    assert_eq!(open(&deps).unwrap_err(), ContractError::IntakePaused {}); // still paused globally
    owner(&mut deps, &env, OwnerMsg::Resume {
        asset: None,
    })
    .unwrap();
    open(&deps).unwrap();

    sudo(deps.as_mut(), env.clone(), fault(true)).unwrap();
    assert_eq!(open(&deps).unwrap_err(), ContractError::ModuleFault {});
    sudo(deps.as_mut(), env.clone(), fault(false)).unwrap();
    owner(&mut deps, &env, pause(true)).unwrap();
    assert_eq!(open(&deps).unwrap_err(), ContractError::IntakePaused {});
}

fn set_pricing(enabled: bool) -> OwnerMsg {
    OwnerMsg::SetPricing {
        asset: LST.to_string(),
        enabled,
    }
}

#[test]
fn market_registered_without_pricing_can_be_enabled() {
    let (mut deps, env) = setup_unregistered();
    let mut msg = register_msg(cw20_lst(), "adapter", "pair");
    if let OwnerMsg::RegisterMarket {
        pricing,
        ..
    } = &mut msg
    {
        *pricing = false;
    }
    owner(&mut deps, &env, msg).unwrap();
    owner(&mut deps, &env, pause(false)).unwrap();
    owner(&mut deps, &env, OwnerMsg::Resume {
        asset: None,
    })
    .unwrap();
    let open = |deps: &MockDeps| load_open_market(&deps.storage, LST).map(|_| ());
    assert_eq!(open(&deps).unwrap_err(), ContractError::RouteDisabled {});

    owner(&mut deps, &env, set_pricing(true)).unwrap();
    open(&deps).unwrap();
    owner(&mut deps, &env, set_pricing(false)).unwrap();
    assert_eq!(open(&deps).unwrap_err(), ContractError::RouteDisabled {});
}

#[test]
fn set_pricing_changes_only_the_route_and_the_version() {
    let (mut deps, env) = setup_market();
    sudo(deps.as_mut(), env.clone(), fault(true)).unwrap();
    let before = market(&deps, &env);
    owner(&mut deps, &env, set_pricing(false)).unwrap();
    let mut expected = before.clone();
    expected.qualified.pricing = false;
    expected.terms_version = 2;
    assert_eq!(market(&deps, &env), expected);

    // Restoring the route does not revive terms signed before it was disabled.
    sudo(deps.as_mut(), env.clone(), SudoMsg::Owner(set_pricing(true))).unwrap();
    assert_eq!(market(&deps, &env), Market {
        terms_version: 3,
        ..before
    });

    let unknown = OwnerMsg::SetPricing {
        asset: "cw20:unknown".to_string(),
        enabled: true,
    };
    let err = owner(&mut deps, &env, unknown).unwrap_err();
    assert!(matches!(err, ContractError::UnknownMarket { .. }), "{err:?}");
}

#[test]
fn owner_cannot_resume_under_fault() {
    let (mut deps, env) = setup_market();
    sudo(deps.as_mut(), env.clone(), fault(true)).unwrap();
    assert_eq!(owner(&mut deps, &env, pause(false)).unwrap_err(), ContractError::ModuleFault {});
    sudo(deps.as_mut(), env.clone(), fault(false)).unwrap();
    owner(&mut deps, &env, pause(false)).unwrap();
}

#[test]
fn changing_limits_or_pausing_does_not_clear_a_fault() {
    let (mut deps, env) = setup_market();
    sudo(deps.as_mut(), env.clone(), fault(true)).unwrap();
    owner(&mut deps, &env, set_tolerance(60)).unwrap();
    owner(&mut deps, &env, pause(true)).unwrap();
    assert!(register(&mut deps, &env).is_err());
    assert!(market(&deps, &env).module_fault);
}

#[test]
fn clearing_fault_keeps_market_pause() {
    let (mut deps, env) = setup_market();
    sudo(deps.as_mut(), env.clone(), fault(true)).unwrap();
    sudo(deps.as_mut(), env.clone(), fault(false)).unwrap();
    assert!(market(&deps, &env).paused);
}

/// The live ampLUNA pair on Pledge-2, 21 December 2026.
#[test]
fn parses_a_live_astroport_pair() {
    let json = br#"{"asset_infos":[{"native_token":{"denom":"uluna"}},{"token":{"contract_addr":
        "terra1ecgazyd0waaj3g7l9cmy5gulhxkps2gmxu9ghducvuypjq68mq2s5lvsct"}}],"contract_addr":
        "terra1cupwgntu082ypw2ztgtxfzcenexcu6ggp5zzunn3yzfwgrvdcclqgjrjqg","liquidity_token":
        "terra1my4tml2ae4zewq0u5fpq2qzq4rdpfh5pq7y3eekxxhwxdwdmce4shw9mt4",
        "pair_type":{"custom":"concentrated"}}"#;
    let info: crate::astroport::PairInfo = from_json(json).unwrap();
    assert_eq!(info.asset_infos[0], AssetInfo::native("uluna"));
}
