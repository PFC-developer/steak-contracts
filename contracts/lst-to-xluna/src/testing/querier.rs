use std::{cell::Cell, collections::HashMap};

use cosmwasm_std::{
    BalanceResponse, BankQuery, Binary, ContractInfoResponse, ContractResult, Empty, Querier,
    QuerierResult, QueryRequest, SystemError, SystemResult, Uint128, WasmQuery, coin, from_json,
    to_json_binary,
};
use prost::Message;

use crate::{
    msg::PledgePin,
    pledge::{PoolSnapshot, PreviewOutcome, wire},
};

/// The Pledge module, answering the binding queries in the JSON form a contract receives.
pub struct MockPledge {
    pub pin: PledgePin,
    pub snapshot: PoolSnapshot,
    pub preview: Box<dyn Fn(Uint128) -> PreviewOutcome>,
    /// Previews served.
    pub calls: Cell<u32>,
    /// Edits a snapshot before it is sent, alone or inside a preview.
    pub edit_snapshot: Box<dyn Fn(&mut wire::QueryWasmSnapshotResponse)>,
    /// Edits a preview before it is sent.
    pub edit_preview: Box<dyn Fn(&mut wire::QueryDepositPreviewResponse)>,
}

impl MockPledge {
    pub fn new(pin: PledgePin, snapshot: PoolSnapshot) -> Self {
        Self {
            pin,
            snapshot,
            preview: Box::new(|_| panic!("unexpected preview")),
            calls: Cell::new(0),
            edit_snapshot: Box::new(|_| {}),
            edit_preview: Box::new(|_| {}),
        }
    }

    fn wire_snapshot(&self) -> wire::QueryWasmSnapshotResponse {
        let s = &self.snapshot;
        let mut res = wire::QueryWasmSnapshotResponse {
            bond_denom: self.pin.bond_denom.clone(),
            receipt_denom: self.pin.receipt_denom.clone(),
            delegator_address: self.pin.delegator_address.clone(),
            reported_backing: s.reported_backing.to_string(),
            b_safe: s.b_safe.to_string(),
            supply: s.supply.to_string(),
            paused: s.paused,
            deposits_disabled: s.deposits_disabled,
            pool_cap: s.pool_cap.map(|cap| cap.to_string()).unwrap_or_default(),
            rewards_held: s.rewards_held.to_string(),
            epoch: wire::EpochCapacity {
                epoch: s.epoch.number.to_string(),
                supply_at_boundary: s.epoch.supply_at_boundary.to_string(),
                max_epoch_mint_bps: s.epoch.bps,
                max_epoch_mint_floor: s.epoch.floor.to_string(),
                minted: s.epoch.minted.to_string(),
                allowance: s.epoch.allowance.to_string(),
            },
            height: s.height.to_string(),
        };
        (self.edit_snapshot)(&mut res);
        res
    }

    fn wire_preview(&self, amount: Uint128) -> wire::QueryDepositPreviewResponse {
        self.calls.set(self.calls.get() + 1);
        let snapshot = self.wire_snapshot();
        let mut res = match (self.preview)(amount) {
            PreviewOutcome::Success {
                x,
                b_hat,
                s_hat,
                rate_ceil_bps,
            } => wire::QueryDepositPreviewResponse {
                snapshot,
                ok: true,
                codespace: String::new(),
                code: 0,
                requested: x.to_string(),
                b_hat: b_hat.to_string(),
                s_hat: s_hat.to_string(),
                rate_ceil_bps: rate_ceil_bps.to_string(),
            },
            PreviewOutcome::Refused {
                code,
                requested,
            } => wire::QueryDepositPreviewResponse {
                snapshot,
                ok: false,
                codespace: "liquidstaking".to_string(),
                code,
                requested: requested.map(|x| x.to_string()).unwrap_or_default(),
                b_hat: String::new(),
                s_hat: String::new(),
                rate_ceil_bps: String::new(),
            },
        };
        (self.edit_preview)(&mut res);
        res
    }

    fn handle(&self, path: &str, data: &Binary) -> QuerierResult {
        let response = match path {
            "/phoenix.liquidstaking.v1.Query/WasmSnapshot" => {
                wire::QueryWasmSnapshotRequest::decode(data.as_slice()).unwrap();
                to_json_binary(&self.wire_snapshot())
            },
            "/phoenix.liquidstaking.v1.Query/DepositPreview" => {
                let req = wire::QueryDepositPreviewRequest::decode(data.as_slice()).unwrap();
                assert!(!req.depositor.is_empty());
                to_json_binary(&self.wire_preview(req.amount.parse().unwrap()))
            },
            _ => return unsupported(path),
        };
        SystemResult::Ok(ContractResult::Ok(response.unwrap()))
    }
}

/// A contract's answers to smart queries.
pub type SmartHandler = Box<dyn Fn(&Binary) -> QuerierResult>;

/// Chain state served to the converter. Anything absent is an error.
#[derive(Default)]
pub struct MockQuerier {
    /// Keyed by (address, denom).
    pub bank: HashMap<(String, String), Uint128>,
    pub wasm_smart: HashMap<String, SmartHandler>,
    pub contract_code_ids: HashMap<String, u64>,
    /// `None` behaves like a chain without the binding.
    pub pledge: Option<MockPledge>,
}

impl Querier for MockQuerier {
    fn raw_query(&self, bin_request: &[u8]) -> QuerierResult {
        let request = from_json::<QueryRequest<Empty>>(bin_request).unwrap();
        match (&request, &self.pledge) {
            (
                QueryRequest::Stargate {
                    path,
                    data,
                },
                Some(pledge),
            ) => pledge.handle(path, data),
            (
                QueryRequest::Bank(BankQuery::Balance {
                    address,
                    denom,
                }),
                _,
            ) => {
                let key = (address.clone(), denom.clone());
                let amount = self.bank.get(&key).copied().unwrap_or_default();
                answer(&BalanceResponse {
                    amount: coin(amount.u128(), denom),
                })
            },
            (
                QueryRequest::Wasm(WasmQuery::Smart {
                    contract_addr,
                    msg,
                }),
                _,
            ) if self.wasm_smart.contains_key(contract_addr) => self.wasm_smart[contract_addr](msg),
            (
                QueryRequest::Wasm(WasmQuery::ContractInfo {
                    contract_addr,
                }),
                _,
            ) if self.contract_code_ids.contains_key(contract_addr) => {
                let mut info = ContractInfoResponse::default();
                info.code_id = self.contract_code_ids[contract_addr];
                answer(&info)
            },
            _ => unsupported(&String::from_utf8_lossy(bin_request)),
        }
    }
}

pub fn answer(response: &impl serde::Serialize) -> QuerierResult {
    SystemResult::Ok(ContractResult::Ok(to_json_binary(response).unwrap()))
}

pub fn unsupported(kind: &str) -> QuerierResult {
    SystemResult::Err(SystemError::UnsupportedRequest {
        kind: kind.to_string(),
    })
}
