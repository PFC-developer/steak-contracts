use std::collections::HashMap;

use cosmwasm_std::{Addr, Binary, Coin, Querier, QuerierResult, SystemError, Uint128};

/// Stand-in for the Pledge module; Task 4 gives it a snapshot and a preview.
pub struct MockPledge {}

type SmartHandler = Box<dyn Fn(&Binary) -> QuerierResult>;

/// Chain state served to the converter. Each query is unsupported until the task that needs it
/// adds a handler.
#[allow(dead_code)]
#[derive(Default)]
pub struct MockQuerier {
    pub bank: HashMap<Addr, Vec<Coin>>,
    /// Keyed by (token, holder).
    pub cw20_balances: HashMap<(Addr, Addr), Uint128>,
    pub wasm_smart: HashMap<Addr, SmartHandler>,
    pub contract_code_ids: HashMap<Addr, u64>,
    pub pledge: Option<MockPledge>,
}

impl Querier for MockQuerier {
    fn raw_query(&self, bin_request: &[u8]) -> QuerierResult {
        QuerierResult::Err(SystemError::UnsupportedRequest {
            kind: String::from_utf8_lossy(bin_request).into_owned(),
        })
    }
}
