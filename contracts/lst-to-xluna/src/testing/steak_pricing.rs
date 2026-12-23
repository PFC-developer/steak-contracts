use cosmwasm_std::{
    ContractResult, SystemResult, Uint128, WasmQuery, from_json,
    testing::{mock_dependencies, mock_info},
};
use pfc_lst_adapter_steak::contract as adapter;

use super::helpers::*;
use crate::{
    contract::query,
    error::ContractError,
    msg::{ConvertParams, QueryMsg, QuoteResponse, RouteMode},
    quote::SaleUnavailable,
    state::ACTIVE_OP,
};

#[test]
fn vested_steak_sale_enforces_the_hubs_effective_rate() {
    let (mut deps, env) = setup_open(cw20_lst());
    let mut adapter_deps = mock_dependencies();
    adapter_deps.querier.update_wasm(|request| {
        let WasmQuery::Smart {
            contract_addr,
            msg,
        } = request
        else {
            panic!("unexpected adapter query");
        };
        assert_eq!(contract_addr, "hub");
        if msg.as_slice() == br#"{"config":{}}"# {
            let config = br#"{"steak_token":"lst_token","denom":"uluna"}"#;
            return SystemResult::Ok(ContractResult::Ok(config.as_slice().into()));
        }
        assert_eq!(msg.as_slice(), br#"{"state":{}}"#);
        // 1,000 of the 3,000 shares are due for burning, so the hub redeems at 1.5.
        SystemResult::Ok(ContractResult::Ok(
            br#"{"total_usteak":"3000000000","total_native":"3000000000",
                "exchange_rate":"1.5","unlocked_coins":[]}"#
                .as_slice()
                .into(),
        ))
    });
    adapter::instantiate(
        adapter_deps.as_mut(),
        env.clone(),
        mock_info("deployer", &[]),
        adapter::InstantiateMsg {
            hub: "hub".to_string(),
            token: "lst_token".to_string(),
        },
    )
    .unwrap();
    let adapter_env = env.clone();
    deps.querier.wasm_smart.insert(
        "adapter".to_string(),
        Box::new(move |msg| {
            SystemResult::Ok(
                match adapter::query(
                    adapter_deps.as_ref(),
                    adapter_env.clone(),
                    from_json(msg).unwrap(),
                ) {
                    Ok(answer) => ContractResult::Ok(answer),
                    Err(error) => ContractResult::Err(error.to_string()),
                },
            )
        }),
    );

    // Selling the routed 79.6 STEAK at the old 1:1 valuation must not qualify.
    set_sale_output(&mut deps, &cw20_lst(), Some(79_600_000));
    let q: QuoteResponse = from_json(
        query(deps.as_ref(), env.clone(), QueryMsg::Quote {
            asset: LST.to_string(),
            amount: Uint128::new(80_000_000),
            route: RouteMode::SwapOnly,
        })
        .unwrap(),
    )
    .unwrap();
    assert_eq!(q.issuer_value, Some(Uint128::new(119_400_000)));
    assert!(!q.sale.available);
    assert_eq!(q.quoted_luna, None);

    for output in [79_600_000u128, 118_205_999, 118_206_000] {
        set_sale_output(&mut deps, &cw20_lst(), Some(output));
        let params = ConvertParams {
            min_xluna: Uint128::one(),
            quoted_luna: Uint128::new(output),
            ..default_convert()
        };
        let result = convert(&mut deps, &env, &cw20_lst(), 80_000_000, params);
        if output < 118_206_000 {
            assert_eq!(
                result.unwrap_err(),
                ContractError::SaleUnavailable(SaleUnavailable::BelowFloor)
            );
            assert!(!ACTIVE_OP.exists(&deps.storage));
        } else {
            result.unwrap();
            assert_eq!(ACTIVE_OP.load(&deps.storage).unwrap().min_out, Uint128::new(output));
        }
    }
}
