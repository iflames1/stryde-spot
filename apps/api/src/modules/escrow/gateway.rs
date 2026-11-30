//! The chain gateway.
//!
//! A small JSON-RPC client rather than a contract-binding crate: the API calls
//! exactly two RPC methods plus `eth_getLogs`, and a hand-written decoder keeps
//! the surface auditable. Every method here answers a question the service needs
//! before it writes anything: *what does the receipt say*, *what does the
//! contract say now*, and *what events exist for this task*.
//!
//! The gateway never signs. It cannot create a transaction, so it cannot move
//! funds — the authority to do that stays in the organization's wallet.

use std::sync::Arc;

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::config::EscrowConfig;
use crate::domain::EscrowTransactionKind;
use crate::error::{AppError, AppResult, codes};
use crate::modules::escrow::domain::{
    self, GET_TASK_SIGNATURE, OnChainTask, SLOT_PAID_SIGNATURE, TASK_FUNDED_SIGNATURE,
    TASK_REFUNDED_SIGNATURE, VerifiedEscrowEvent,
};

/// Everything the escrow service needs from the network.
///
/// A trait rather than a concrete client so the lifecycle can be exercised
/// against a real database without a live node, while production uses
/// [`JsonRpcEscrowGateway`].
#[async_trait]
pub trait EscrowGateway: Send + Sync {
    fn chain_id(&self) -> u64;

    fn confirmations(&self) -> u64;

    /// The current state of a task, as the contract reports it.
    async fn get_task(&self, task_key: &str) -> AppResult<OnChainTask>;

    /// Find and decode one confirmed event in a transaction receipt.
    async fn verify_event(
        &self,
        tx_hash: &str,
        kind: EscrowTransactionKind,
        task_key: &str,
    ) -> AppResult<VerifiedEscrowEvent>;

    /// Every event for a task from `from_block`, for reconciliation.
    async fn task_events(
        &self,
        task_key: &str,
        from_block: u64,
    ) -> AppResult<Vec<VerifiedEscrowEvent>>;

    /// The account nonce, for a transaction the operator signs.
    async fn nonce(&self, address: &str) -> AppResult<u64>;

    /// The current gas price, in wei, as a decimal string.
    async fn gas_price(&self) -> AppResult<String>;

    /// Estimate the gas a call needs.
    async fn estimate_gas(&self, from: &str, to: &str, data: &str) -> AppResult<u64>;

    /// Broadcast a signed transaction and return its hash.
    async fn send_raw_transaction(&self, raw: &str) -> AppResult<String>;
}

/// Build the gateway, or `None` when the escrow rail is not configured.
///
/// A client that cannot be built falls back to the default client rather than
/// preventing the API from starting: the rail is optional, and a transport
/// problem must degrade escrow, not the whole product.
pub fn build(config: &EscrowConfig) -> Option<Arc<dyn EscrowGateway>> {
    let contract_address = config.contract_address.clone()?;

    let client = reqwest::Client::builder()
        .timeout(config.request_timeout)
        .build()
        .unwrap_or_default();

    Some(Arc::new(JsonRpcEscrowGateway {
        client,
        rpc_url: config.rpc_url.clone(),
        contract_address,
        chain_id: config.chain_id,
        confirmations: config.confirmations,
    }))
}

pub struct JsonRpcEscrowGateway {
    client: reqwest::Client,
    rpc_url: String,
    contract_address: String,
    chain_id: u64,
    confirmations: u64,
}

#[async_trait]
impl EscrowGateway for JsonRpcEscrowGateway {
    fn chain_id(&self) -> u64 {
        self.chain_id
    }

    fn confirmations(&self) -> u64 {
        self.confirmations
    }

    async fn get_task(&self, task_key: &str) -> AppResult<OnChainTask> {
        let mut calldata = Vec::with_capacity(4 + 32);
        calldata.extend_from_slice(&domain::selector(GET_TASK_SIGNATURE));
        calldata.extend_from_slice(&domain::word_bytes32(task_key)?);

        let result = self
            .rpc(
                "eth_call",
                json!([
                    {
                        "to": self.contract_address,
                        "data": format!("0x{}", hex::encode(calldata)),
                    },
                    "latest"
                ]),
            )
            .await?;

        let data = result.as_str().ok_or_else(|| {
            AppError::unavailable(
                codes::ESCROW_UNAVAILABLE,
                "The escrow network answered with something unreadable.",
            )
        })?;

        domain::decode_task(data)
    }

    async fn verify_event(
        &self,
        tx_hash: &str,
        kind: EscrowTransactionKind,
        task_key: &str,
    ) -> AppResult<VerifiedEscrowEvent> {
        if !domain::is_bytes32(task_key) {
            return Err(AppError::field("task_key", "must be a 32-byte hex string"));
        }

        let receipt = self.receipt(tx_hash, kind).await?;
        let block_number = receipt.block_number;

        let signature = signature_for(kind);

        for log in &receipt.logs {
            if !same_address(log.address.as_str(), &self.contract_address) {
                continue;
            }

            if !log
                .topics
                .first()
                .is_some_and(|topic| topic.eq_ignore_ascii_case(&domain::event_topic(signature)))
            {
                continue;
            }

            if !log
                .topics
                .get(1)
                .is_some_and(|topic| topic.eq_ignore_ascii_case(task_key))
            {
                continue;
            }

            return decode_log(log, kind, tx_hash, block_number, receipt.from.as_deref());
        }

        Err(AppError::unprocessable(
            codes::ESCROW_TRANSACTION_INVALID,
            "That transaction does not contain the expected escrow event for this Stryde.",
        ))
    }

    async fn nonce(&self, address: &str) -> AppResult<u64> {
        let result = self
            .rpc("eth_getTransactionCount", json!([address, "pending"]))
            .await?;

        result.as_str().and_then(parse_quantity).ok_or_else(|| {
            AppError::unavailable(
                codes::ESCROW_UNAVAILABLE,
                "The escrow network did not report an account nonce.",
            )
        })
    }

    async fn gas_price(&self) -> AppResult<String> {
        let result = self.rpc("eth_gasPrice", json!([])).await?;

        let quantity = result.as_str().ok_or_else(|| {
            AppError::unavailable(
                codes::ESCROW_UNAVAILABLE,
                "The escrow network did not report a gas price.",
            )
        })?;

        domain::word_to_decimal(&format!("{:0>64}", quantity.trim_start_matches("0x")))
    }

    async fn estimate_gas(&self, from: &str, to: &str, data: &str) -> AppResult<u64> {
        let result = self
            .rpc(
                "eth_estimateGas",
                json!([{ "from": from, "to": to, "data": data }]),
            )
            .await?;

        result.as_str().and_then(parse_quantity).ok_or_else(|| {
            AppError::unavailable(
                codes::ESCROW_UNAVAILABLE,
                "The escrow network could not estimate the transaction.",
            )
        })
    }

    async fn send_raw_transaction(&self, raw: &str) -> AppResult<String> {
        let result = self.rpc("eth_sendRawTransaction", json!([raw])).await?;

        result
            .as_str()
            .map(|hash| hash.to_ascii_lowercase())
            .ok_or_else(|| {
                AppError::unavailable(
                    codes::ESCROW_UNAVAILABLE,
                    "The escrow network did not accept the transaction.",
                )
            })
    }

    async fn task_events(
        &self,
        task_key: &str,
        from_block: u64,
    ) -> AppResult<Vec<VerifiedEscrowEvent>> {
        if !domain::is_bytes32(task_key) {
            return Err(AppError::field("task_key", "must be a 32-byte hex string"));
        }

        let result = self
            .rpc(
                "eth_getLogs",
                json!([{
                    "fromBlock": format!("0x{from_block:x}"),
                    "toBlock": "latest",
                    "address": self.contract_address,
                    "topics": [Value::Null, task_key],
                }]),
            )
            .await?;

        let logs = result.as_array().ok_or_else(|| {
            AppError::unavailable(
                codes::ESCROW_UNAVAILABLE,
                "The escrow network answered with something unreadable.",
            )
        })?;

        let mut events = Vec::new();

        for log in logs {
            let Some(topics) = log.get("topics").and_then(|value| value.as_array()) else {
                continue;
            };
            let Some(signature) = topics.first().and_then(|value| value.as_str()) else {
                continue;
            };

            let Some(kind) = kind_for_topic(signature) else {
                continue;
            };

            let block_number = log
                .get("blockNumber")
                .and_then(|value| value.as_str())
                .and_then(parse_quantity)
                .unwrap_or(from_block);

            let tx_hash = log
                .get("transactionHash")
                .and_then(|value| value.as_str())
                .unwrap_or_default()
                .to_ascii_lowercase();

            let from_address = log
                .get("from")
                .and_then(|value| value.as_str())
                .map(str::to_ascii_lowercase);

            let topics_owned: Vec<String> = topics
                .iter()
                .filter_map(|value| value.as_str().map(str::to_string))
                .collect();
            let data = log
                .get("data")
                .and_then(|value| value.as_str())
                .unwrap_or("0x");

            if let Ok(event) = decode_log_parts(
                &topics_owned,
                data,
                kind,
                &tx_hash,
                block_number,
                from_address.as_deref(),
            ) {
                events.push(event);
            }
        }

        events.sort_by_key(|event| event.block_number);
        Ok(events)
    }
}

struct Receipt {
    block_number: u64,
    from: Option<String>,
    logs: Vec<LogEntry>,
}

struct LogEntry {
    address: String,
    topics: Vec<String>,
    data: String,
}

impl JsonRpcEscrowGateway {
    /// Fetch a receipt and refuse one that is missing, reverted or not yet
    /// buried under the configured number of blocks.
    async fn receipt(&self, tx_hash: &str, kind: EscrowTransactionKind) -> AppResult<Receipt> {
        if !domain::is_bytes32(tx_hash) {
            return Err(AppError::field(
                "tx_hash",
                "A transaction hash is 0x followed by 64 hexadecimal characters.",
            ));
        }

        let result = self
            .rpc("eth_getTransactionReceipt", json!([tx_hash]))
            .await?;

        if result.is_null() {
            return Err(AppError::unavailable(
                codes::ESCROW_UNAVAILABLE,
                "That transaction is not confirmed yet. Try again in a moment.",
            ));
        }

        if result.get("status").and_then(|value| value.as_str()) != Some("0x1") {
            return Err(AppError::unprocessable(
                codes::ESCROW_TRANSACTION_INVALID,
                format!(
                    "That transaction did not succeed, so the {} was not recorded.",
                    kind_label(kind)
                ),
            ));
        }

        let block_number = result
            .get("blockNumber")
            .and_then(|value| value.as_str())
            .and_then(parse_quantity)
            .ok_or_else(|| {
                AppError::unavailable(
                    codes::ESCROW_UNAVAILABLE,
                    "The transaction receipt has no block number yet.",
                )
            })?;

        let latest = self.block_number().await?;
        let depth = latest.saturating_sub(block_number) + 1;

        if depth < self.confirmations {
            return Err(AppError::unavailable(
                codes::ESCROW_UNAVAILABLE,
                format!(
                    "That transaction has {depth} of {} confirmation(s). Try again shortly.",
                    self.confirmations
                ),
            ));
        }

        let logs = result
            .get("logs")
            .and_then(|value| value.as_array())
            .map(|entries| {
                entries
                    .iter()
                    .map(|entry| LogEntry {
                        address: entry
                            .get("address")
                            .and_then(|value| value.as_str())
                            .unwrap_or_default()
                            .to_ascii_lowercase(),
                        topics: entry
                            .get("topics")
                            .and_then(|value| value.as_array())
                            .map(|topics| {
                                topics
                                    .iter()
                                    .filter_map(|topic| topic.as_str().map(str::to_ascii_lowercase))
                                    .collect()
                            })
                            .unwrap_or_default(),
                        data: entry
                            .get("data")
                            .and_then(|value| value.as_str())
                            .unwrap_or("0x")
                            .to_string(),
                    })
                    .collect()
            })
            .unwrap_or_default();

        Ok(Receipt {
            block_number,
            from: result
                .get("from")
                .and_then(|value| value.as_str())
                .map(str::to_ascii_lowercase),
            logs,
        })
    }

    async fn block_number(&self) -> AppResult<u64> {
        let result = self.rpc("eth_blockNumber", json!([])).await?;

        result.as_str().and_then(parse_quantity).ok_or_else(|| {
            AppError::unavailable(
                codes::ESCROW_UNAVAILABLE,
                "The escrow network did not report a block number.",
            )
        })
    }

    async fn rpc(&self, method: &str, params: Value) -> AppResult<Value> {
        let body = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": method,
            "params": params,
        });

        let response = self
            .client
            .post(&self.rpc_url)
            .json(&body)
            .send()
            .await
            .map_err(|error| {
                tracing::warn!(%method, %error, "escrow RPC transport failed");
                AppError::unavailable(
                    codes::ESCROW_UNAVAILABLE,
                    "Could not reach the escrow network. Try again.",
                )
            })?;

        let status = response.status();
        let payload: Value = response.json().await.map_err(|error| {
            tracing::warn!(%method, %status, %error, "escrow RPC reply was not JSON");
            AppError::unavailable(
                codes::ESCROW_UNAVAILABLE,
                "The escrow network answered with something unreadable.",
            )
        })?;

        if let Some(error) = payload.get("error") {
            let message = error
                .get("message")
                .and_then(|value| value.as_str())
                .unwrap_or("unknown error");
            tracing::warn!(%method, %message, "escrow RPC returned an error");
            return Err(AppError::unavailable(
                codes::ESCROW_UNAVAILABLE,
                "The escrow network could not answer that request.",
            ));
        }

        payload.get("result").cloned().ok_or_else(|| {
            AppError::unavailable(
                codes::ESCROW_UNAVAILABLE,
                "The escrow network returned no result.",
            )
        })
    }
}

fn signature_for(kind: EscrowTransactionKind) -> &'static str {
    match kind {
        EscrowTransactionKind::Fund => TASK_FUNDED_SIGNATURE,
        EscrowTransactionKind::Payout => SLOT_PAID_SIGNATURE,
        EscrowTransactionKind::Refund => TASK_REFUNDED_SIGNATURE,
    }
}

fn kind_for_topic(topic: &str) -> Option<EscrowTransactionKind> {
    [
        EscrowTransactionKind::Fund,
        EscrowTransactionKind::Payout,
        EscrowTransactionKind::Refund,
    ]
    .into_iter()
    .find(|kind| topic.eq_ignore_ascii_case(&domain::event_topic(signature_for(*kind))))
}

fn decode_log(
    log: &LogEntry,
    kind: EscrowTransactionKind,
    tx_hash: &str,
    block_number: u64,
    from_address: Option<&str>,
) -> AppResult<VerifiedEscrowEvent> {
    decode_log_parts(
        &log.topics,
        &log.data,
        kind,
        tx_hash,
        block_number,
        from_address,
    )
}

fn decode_log_parts(
    topics: &[String],
    data: &str,
    kind: EscrowTransactionKind,
    tx_hash: &str,
    block_number: u64,
    from_address: Option<&str>,
) -> AppResult<VerifiedEscrowEvent> {
    let task_key = topics
        .get(1)
        .ok_or_else(|| malformed_event("the event has no task id"))?
        .to_ascii_lowercase();

    let body = data.strip_prefix("0x").unwrap_or(data);

    let mut event = VerifiedEscrowEvent {
        kind,
        task_key,
        tx_hash: tx_hash.to_ascii_lowercase(),
        block_number,
        from_address: from_address.map(str::to_ascii_lowercase),
        actor_address: None,
        amount: None,
        slot_index: None,
        evidence_hash: None,
    };

    match kind {
        // TaskFunded(taskId, funder, amountPerSlot, slots, operatorMayPay)
        EscrowTransactionKind::Fund => {
            event.actor_address = topics
                .get(2)
                .map(|topic| domain::word_to_address(topic))
                .transpose()?;

            event.amount = Some(word_at(body, 0)?);
        }

        // SlotPaid(taskId, slot, contributor, evidenceHash, amount)
        EscrowTransactionKind::Payout => {
            event.slot_index = topics
                .get(2)
                .map(|topic| domain::topic_to_u32(topic))
                .transpose()?;

            event.actor_address = topics
                .get(3)
                .map(|topic| domain::word_to_address(topic))
                .transpose()?;

            event.evidence_hash = Some(word_bytes32_at(body, 0)?);
            event.amount = Some(word_at(body, 1)?);
        }

        // TaskRefunded(taskId, funder, amount)
        EscrowTransactionKind::Refund => {
            event.actor_address = topics
                .get(2)
                .map(|topic| domain::word_to_address(topic))
                .transpose()?;

            event.amount = Some(word_at(body, 0)?);
        }
    }

    Ok(event)
}

fn word_at(body: &str, index: usize) -> AppResult<String> {
    let start = index * 64;
    let end = start + 64;

    if body.len() < end {
        return Err(malformed_event("the event carries no amount"));
    }

    domain::word_to_decimal(&body[start..end])
}

fn word_bytes32_at(body: &str, index: usize) -> AppResult<String> {
    let start = index * 64;
    let end = start + 64;

    if body.len() < end {
        return Err(malformed_event("the event carries no evidence hash"));
    }

    Ok(format!("0x{}", &body[start..end]))
}

fn malformed_event(reason: &str) -> AppError {
    AppError::unprocessable(
        codes::ESCROW_TRANSACTION_INVALID,
        format!("The escrow event could not be read: {reason}."),
    )
}

fn kind_label(kind: EscrowTransactionKind) -> &'static str {
    match kind {
        EscrowTransactionKind::Fund => "funding",
        EscrowTransactionKind::Payout => "payout",
        EscrowTransactionKind::Refund => "refund",
    }
}

fn same_address(left: &str, right: &str) -> bool {
    left.eq_ignore_ascii_case(right)
}

/// Parse a JSON-RPC quantity (`0x1a`) or a JSON number.
fn parse_quantity(raw: &str) -> Option<u64> {
    if let Some(hex) = raw.strip_prefix("0x") {
        u64::from_str_radix(hex, 16).ok()
    } else {
        raw.parse().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quantities_parse_with_and_without_a_prefix() {
        assert_eq!(parse_quantity("0x10"), Some(16));
        assert_eq!(parse_quantity("16"), Some(16));
        assert_eq!(parse_quantity("wat"), None);
    }

    #[test]
    fn every_event_kind_has_a_distinct_topic() {
        let topics: Vec<String> = [
            EscrowTransactionKind::Fund,
            EscrowTransactionKind::Payout,
            EscrowTransactionKind::Refund,
        ]
        .into_iter()
        .map(|kind| domain::event_topic(signature_for(kind)))
        .collect();

        let unique: std::collections::HashSet<&String> = topics.iter().collect();
        assert_eq!(unique.len(), topics.len());
    }

    #[test]
    fn a_funding_log_decodes() {
        let task = domain::task_key(uuid::Uuid::from_u128(7));
        let funder = format!("0x{}", "11".repeat(20));
        let topics = vec![
            domain::event_topic(TASK_FUNDED_SIGNATURE),
            task.clone(),
            format!("0x{}{}", "0".repeat(24), "11".repeat(20)),
        ];
        let data = format!(
            "0x{:0>64}{:0>64}{:0>64}",
            format!("{:x}", 500_000_000u64),
            format!("{:x}", 3u64),
            format!("{:x}", 0u64),
        );

        let event = decode_log_parts(
            &topics,
            &data,
            EscrowTransactionKind::Fund,
            "0xdead",
            10,
            Some(&funder),
        )
        .unwrap();

        assert_eq!(event.task_key, task);
        assert_eq!(event.actor_address.as_deref(), Some(funder.as_str()));
        assert_eq!(event.amount.as_deref(), Some("500000000"));
        assert_eq!(event.block_number, 10);
    }

    #[test]
    fn a_payout_log_names_the_place_and_the_evidence() {
        let task = domain::task_key(uuid::Uuid::from_u128(7));
        let hash = format!("0x{}", "ab".repeat(32));
        let contributor = format!("0x{}", "22".repeat(20));

        let topics = vec![
            domain::event_topic(SLOT_PAID_SIGNATURE),
            task,
            format!("0x{:0>64}", "1"),
            format!("0x{}{}", "0".repeat(24), "22".repeat(20)),
        ];

        let data = format!("0x{}{:064x}", "ab".repeat(32), 500u64);

        let event = decode_log_parts(
            &topics,
            &data,
            EscrowTransactionKind::Payout,
            "0xbeef",
            3,
            None,
        )
        .unwrap();

        assert_eq!(event.slot_index, Some(1));
        assert_eq!(event.actor_address.as_deref(), Some(contributor.as_str()));
        assert_eq!(event.evidence_hash.as_deref(), Some(hash.as_str()));
        assert_eq!(event.amount.as_deref(), Some("500"));
    }
}
