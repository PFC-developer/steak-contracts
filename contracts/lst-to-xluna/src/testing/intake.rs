use cosmwasm_std::{Env, Response, Uint128, coin, testing::mock_info};
use pfc_lst_adapter::AssetRef;

use super::helpers::*;
use crate::{
    contract::{execute, sudo},
    error::ContractError,
    msg::{ConvertParams, ExecuteMsg, MarketParams, OwnerMsg, RouteMode, SudoMsg},
    pledge::PreviewOutcome,
    quote::SaleUnavailable,
    state::{ACTIVE_OP, ActiveOp, OP_SEQ},
};

const AMOUNT: u128 = 80_000_000;

fn u(amount: u128) -> Uint128 {
    Uint128::new(amount)
}

/// The call failed and left no operation behind.
fn rejected(deps: &MockDeps, res: Result<Response, ContractError>, expected: ContractError) {
    assert_eq!(res.unwrap_err(), expected);
    assert!(!ACTIVE_OP.exists(&deps.storage));
}

fn rejects(asset: AssetRef, params: ConvertParams, expected: ContractError) {
    let (mut deps, env) = setup_open(asset.clone());
    let res = convert(&mut deps, &env, &asset, AMOUNT, params);
    rejected(&deps, res, expected);
}

fn native(
    deps: &mut MockDeps,
    env: &Env,
    funds: &[(u128, &str)],
) -> Result<Response, ContractError> {
    let funds: Vec<_> = funds.iter().map(|(amount, denom)| coin(*amount, *denom)).collect();
    let msg = ExecuteMsg::Convert(default_convert());
    execute(deps.as_mut(), env.clone(), mock_info("holder", &funds), msg)
}

#[test]
fn accepts_cw20_and_native() {
    for asset in [cw20_lst(), native_lst()] {
        let (mut deps, env) = setup_open(asset.clone());
        credit(&mut deps, &env, "uluna", 7);
        credit(&mut deps, &env, "uxluna", 9);
        let res = convert(&mut deps, &env, &asset, AMOUNT, default_convert()).unwrap();
        assert_eq!(res.messages.len(), 1);
        let op = ACTIVE_OP.load(&deps.storage).unwrap();
        assert_eq!(op.holder, "holder");
        assert_eq!((op.h, op.r), (u(400_000), u(79_600_000)));
        assert_eq!(op.min_out, u(99_002_500));
        assert_eq!((op.luna_before, op.xluna_before), (u(7), u(9)));
        assert_eq!((op.id, OP_SEQ.load(&deps.storage).unwrap()), (1, 1));
    }
}

#[test]
fn auto_sells_when_the_sale_qualifies() {
    let (mut deps, env) = setup_open(cw20_lst());
    let params = ConvertParams {
        route: RouteMode::Auto,
        ..default_convert()
    };
    convert(&mut deps, &env, &cw20_lst(), AMOUNT, params).unwrap();
}

#[test]
fn rejects_invalid_native_funds() {
    let (mut deps, env) = setup_open(native_lst());
    let lst = "factory/hub/lst";
    let res = native(&mut deps, &env, &[(AMOUNT, lst), (1, "uluna")]);
    rejected(&deps, res, ContractError::InvalidFunds {});
    let res = native(&mut deps, &env, &[]);
    rejected(&deps, res, ContractError::InvalidFunds {});
    let res = native(&mut deps, &env, &[(AMOUNT, "uluna")]);
    rejected(&deps, res, ContractError::UnsupportedToken {});
}

#[test]
fn rejects_funds_attached_to_a_cw20_conversion() {
    let (mut deps, env) = setup_open(cw20_lst());
    let info = mock_info("lst_token", &[coin(1, "uluna")]);
    let res = execute(deps.as_mut(), env, info, receive_msg(AMOUNT, default_convert()));
    rejected(&deps, res, ContractError::InvalidFunds {});
}

/// An unregistered token, and someone imitating a token's receive hook.
#[test]
fn rejects_receive_from_anyone_but_a_registered_token() {
    let (mut deps, env) = setup_open(cw20_lst());
    for sender in ["other_token", "mallory", "holder"] {
        let msg = receive_msg(AMOUNT, default_convert());
        let res = execute(deps.as_mut(), env.clone(), mock_info(sender, &[]), msg);
        rejected(&deps, res, ContractError::UnsupportedToken {});
    }
}

#[test]
fn rejects_zero_amount() {
    let (mut deps, env) = setup_open(cw20_lst());
    let res = convert(&mut deps, &env, &cw20_lst(), 0, default_convert());
    rejected(&deps, res, ContractError::ZeroAmount {});
}

#[test]
fn rejects_deadline_equality() {
    for asset in [cw20_lst(), native_lst()] {
        let params = ConvertParams {
            deadline_height: 1_000,
            ..default_convert()
        };
        rejects(asset, params, ContractError::DeadlineExpired {});
    }
}

#[test]
fn rejects_stale_terms_version_on_cw20_and_native() {
    for asset in [cw20_lst(), native_lst()] {
        for version in [0, 2] {
            let params = ConvertParams {
                expected_terms_version: version,
                ..default_convert()
            };
            let stale = ContractError::StaleTerms {
                expected: version,
                current: 1,
            };
            rejects(asset.clone(), params, stale);
        }
    }
}

#[test]
fn rejects_when_paused_or_faulted() {
    let asset = Some(LST.to_string());
    let blocks = [
        (
            SudoMsg::Owner(OwnerMsg::Pause {
                asset: None,
            }),
            ContractError::IntakePaused {},
        ),
        (
            SudoMsg::Owner(OwnerMsg::Pause {
                asset,
            }),
            ContractError::IntakePaused {},
        ),
        (
            SudoMsg::SetModuleFault {
                asset: LST.to_string(),
                faulty: true,
            },
            ContractError::ModuleFault {},
        ),
    ];
    for (msg, expected) in blocks {
        let (mut deps, env) = setup_open(cw20_lst());
        sudo(deps.as_mut(), env.clone(), msg).unwrap();
        let res = convert(&mut deps, &env, &cw20_lst(), AMOUNT, default_convert());
        rejected(&deps, res, expected);
    }
}

#[test]
fn redeem_only_reverts_without_holder_redemption() {
    let params = ConvertParams {
        route: RouteMode::RedeemOnly,
        min_luna: Some(u(1)),
        ..default_convert()
    };
    rejects(cw20_lst(), params, ContractError::RouteDisabled {});
}

#[test]
fn selling_requires_positive_signed_terms() {
    for route in [RouteMode::SwapOnly, RouteMode::Auto] {
        for (min_xluna, quoted_luna) in [(0, 99_500_000), (89_500_000, 0)] {
            let params = ConvertParams {
                route: route.clone(),
                min_xluna: u(min_xluna),
                quoted_luna: u(quoted_luna),
                ..default_convert()
            };
            rejects(cw20_lst(), params, ContractError::MissingSignedTerms {});
        }
    }
}

#[test]
fn rejects_min_xluna_one_above_preview() {
    let signing = |min_xluna| ConvertParams {
        min_xluna: u(min_xluna),
        ..default_convert()
    };
    let below = ContractError::BelowMinXluna {
        min: u(90_002_273),
        actual: u(90_002_272),
    };
    rejects(cw20_lst(), signing(90_002_273), below);
    let (mut deps, env) = setup_open(cw20_lst());
    convert(&mut deps, &env, &cw20_lst(), AMOUNT, signing(90_002_272)).unwrap();
}

#[test]
fn rejects_front_run_below_quote_bound() {
    let (mut deps, env) = setup_open(cw20_lst());
    set_sale_output(&mut deps, &cw20_lst(), Some(99_002_499));
    let signed = ConvertParams {
        min_xluna: u(1),
        ..default_convert()
    };
    let res = convert(&mut deps, &env, &cw20_lst(), AMOUNT, signed.clone());
    let below = ContractError::BelowMinSaleOutput {
        min: u(99_002_500),
        actual: u(99_002_499),
    };
    rejected(&deps, res, below);
    set_sale_output(&mut deps, &cw20_lst(), Some(99_002_500));
    convert(&mut deps, &env, &cw20_lst(), AMOUNT, signed).unwrap();
}

#[test]
fn a_low_signed_quote_does_not_lower_the_redemption_floor() {
    let (mut deps, env) = setup_open(cw20_lst());
    let signed = ConvertParams {
        min_xluna: u(1),
        quoted_luna: u(1),
        ..default_convert()
    };
    convert(&mut deps, &env, &cw20_lst(), AMOUNT, signed).unwrap();
    assert_eq!(ACTIVE_OP.load(&deps.storage).unwrap().min_out, u(94_525_000));
}

#[test]
fn rejects_simulated_p_below_min_claim() {
    let (mut deps, env) = setup_open(cw20_lst());
    let mut signed = default_convert();
    for (min_claim, version) in [(99_002_501, 2), (99_002_500, 3)] {
        let limits = OwnerMsg::SetLimits {
            asset: LST.to_string(),
            params: MarketParams {
                min_claim_luna: u(min_claim),
                ..default_params()
            },
        };
        sudo(deps.as_mut(), env.clone(), SudoMsg::Owner(limits)).unwrap();
        signed.expected_terms_version = version;
        let res = convert(&mut deps, &env, &cw20_lst(), AMOUNT, signed.clone());
        if version == 2 {
            let reason = SaleUnavailable::BelowMinClaim;
            rejected(&deps, res, ContractError::SaleUnavailable(reason));
        } else {
            res.unwrap();
        }
    }
}

#[test]
fn auto_reverts_when_the_sale_does_not_qualify() {
    let (mut deps, env) = setup_open(cw20_lst());
    let refused = PreviewOutcome::Refused {
        code: 9,
        requested: None,
    };
    set_preview(&mut deps, refused);
    let params = ConvertParams {
        route: RouteMode::Auto,
        min_luna: Some(u(1)),
        ..default_convert()
    };
    let res = convert(&mut deps, &env, &cw20_lst(), AMOUNT, params);
    let reason = SaleUnavailable::PreviewRefused {
        code: 9,
    };
    rejected(&deps, res, ContractError::SaleUnavailable(reason));
}

#[test]
fn execute_rejected_while_operation_active() {
    let (mut deps, env) = setup_open(cw20_lst());
    convert(&mut deps, &env, &cw20_lst(), AMOUNT, default_convert()).unwrap();
    let before: ActiveOp = ACTIVE_OP.load(&deps.storage).unwrap();
    for (sender, msg) in [
        ("lst_token", receive_msg(AMOUNT, default_convert())),
        ("holder", ExecuteMsg::Convert(default_convert())),
        ("owner", ExecuteMsg::TransferOwnership {
            new_owner: "new".to_string(),
        }),
        ("new", ExecuteMsg::AcceptOwnership {}),
        ("owner", ExecuteMsg::CancelOwnershipTransfer {}),
        (
            "owner",
            ExecuteMsg::Owner(OwnerMsg::Pause {
                asset: None,
            }),
        ),
    ] {
        let err = execute(deps.as_mut(), env.clone(), mock_info(sender, &[]), msg).unwrap_err();
        assert_eq!(err, ContractError::OperationInProgress {});
    }
    assert_eq!(ACTIVE_OP.load(&deps.storage).unwrap(), before);
}
