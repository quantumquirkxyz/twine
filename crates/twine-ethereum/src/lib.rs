//! Read-only Ethereum Sepolia JSON-RPC reference adapter.
//!
//! This crate deliberately exposes no transaction, signer, or private-key
//! operation. The transport is injected so contract and failure behavior can
//! be tested without contacting a live RPC endpoint.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{error::Error, fmt};
use twine_core::{ApiVersion, VersionRange};

pub const SEPOLIA_CHAIN_ID: u64 = 11_155_111;
pub const ADAPTER_VERSION: ApiVersion = ApiVersion { major: 1, minor: 0 };
pub const MAX_RPC_RESPONSE_BYTES: usize = 1_048_576;
pub const MARKET_DATA_CAPABILITY: &str = "market_data";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadOnlyCapabilities {
    pub supports_market_data: bool,
    pub supports_live_funds: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadRequest {
    pub api_version: ApiVersion,
    pub capability: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarketData {
    pub instrument: String,
    pub value_minor: u128,
    pub observed_block: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FailureAudit {
    pub method: String,
    pub code: String,
    pub request_id: Option<u64>,
    pub timeout_millis: u64,
}

impl ReadOnlyCapabilities {
    pub const SEPOLIA: Self = Self {
        supports_market_data: true,
        supports_live_funds: false,
    };
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RpcRequest {
    pub jsonrpc: &'static str,
    pub id: u64,
    pub method: String,
    pub params: Vec<Value>,
}

impl RpcRequest {
    fn new(id: u64, method: &str, params: Vec<Value>) -> Self {
        Self {
            jsonrpc: "2.0",
            id,
            method: method.to_owned(),
            params,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RpcResponse {
    pub jsonrpc: String,
    pub id: u64,
    pub result: Option<Value>,
    pub error: Option<RpcError>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RpcError {
    pub code: i64,
    pub message: String,
}

pub trait RpcTransport {
    fn call(
        &mut self,
        request: &RpcRequest,
        timeout_millis: u64,
    ) -> Result<Vec<u8>, TransportError>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransportError {
    Timeout { timeout_millis: u64 },
    Unavailable(String),
}

impl fmt::Display for TransportError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Timeout { timeout_millis } => {
                write!(formatter, "RPC timeout after {timeout_millis}ms")
            }
            Self::Unavailable(message) => write!(formatter, "RPC unavailable: {message}"),
        }
    }
}

impl Error for TransportError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdapterError {
    Transport(TransportError),
    MalformedResponse(String),
    Rpc {
        code: i64,
        message: String,
    },
    WrongChain {
        expected: u64,
        actual: u64,
    },
    InvalidHex(String),
    CapabilityMismatch {
        capability: String,
    },
    UnsupportedVersion {
        requested: ApiVersion,
        supported: VersionRange,
    },
}

impl fmt::Display for AdapterError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Transport(error) => error.fmt(formatter),
            Self::MalformedResponse(message) => {
                write!(formatter, "malformed RPC response: {message}")
            }
            Self::Rpc { code, message } => {
                write!(formatter, "Ethereum RPC error {code}: {message}")
            }
            Self::WrongChain { expected, actual } => {
                write!(formatter, "wrong chain: expected {expected}, got {actual}")
            }
            Self::InvalidHex(value) => write!(formatter, "invalid hexadecimal quantity: {value}"),
            Self::CapabilityMismatch { capability } => {
                write!(formatter, "unsupported capability: {capability}")
            }
            Self::UnsupportedVersion {
                requested,
                supported,
            } => write!(
                formatter,
                "unsupported API version {}.{} (supported {}.{} through {}.{})",
                requested.major,
                requested.minor,
                supported.minimum.major,
                supported.minimum.minor,
                supported.maximum.major,
                supported.maximum.minor
            ),
        }
    }
}

impl Error for AdapterError {}

pub struct EthereumSepoliaAdapter<T> {
    transport: T,
    timeout_millis: u64,
    request_id: u64,
    last_failure: Option<FailureAudit>,
}

impl<T> EthereumSepoliaAdapter<T> {
    pub const fn new(transport: T, timeout_millis: u64) -> Self {
        Self {
            transport,
            timeout_millis,
            request_id: 1,
            last_failure: None,
        }
    }

    pub const fn capabilities(&self) -> ReadOnlyCapabilities {
        ReadOnlyCapabilities::SEPOLIA
    }

    pub const fn supported_version(&self) -> ApiVersion {
        ADAPTER_VERSION
    }

    pub const fn supported_versions(&self) -> VersionRange {
        VersionRange {
            minimum: ADAPTER_VERSION,
            maximum: ADAPTER_VERSION,
        }
    }

    pub const fn timeout_millis(&self) -> u64 {
        self.timeout_millis
    }

    pub fn last_failure_audit(&self) -> Option<&FailureAudit> {
        self.last_failure.as_ref()
    }

    fn record_failure(&mut self, method: &str, code: &str) {
        self.record_failure_with_request_id(method, code, self.request_id.checked_sub(1));
    }

    fn record_failure_with_request_id(
        &mut self,
        method: &str,
        code: &str,
        request_id: Option<u64>,
    ) {
        self.last_failure = Some(FailureAudit {
            method: method.to_owned(),
            code: code.to_owned(),
            request_id,
            timeout_millis: self.timeout_millis,
        });
    }

    pub fn chain_id(&mut self) -> Result<u64, AdapterError>
    where
        T: RpcTransport,
    {
        let result = self.call("eth_chainId", Vec::new())?;
        let chain_id = parse_quantity(&result).map_err(|error| {
            self.record_failure("eth_chainId", "invalid_quantity");
            error
        })?;
        let chain_id = u64::try_from(chain_id).map_err(|_| {
            self.record_failure("eth_chainId", "quantity_overflow");
            AdapterError::InvalidHex(chain_id.to_string())
        })?;
        if chain_id != SEPOLIA_CHAIN_ID {
            self.record_failure("eth_chainId", "wrong_chain");
            return Err(AdapterError::WrongChain {
                expected: SEPOLIA_CHAIN_ID,
                actual: chain_id,
            });
        }
        Ok(chain_id)
    }

    pub fn latest_block_number(&mut self) -> Result<u64, AdapterError>
    where
        T: RpcTransport,
    {
        self.chain_id()?;
        let block_number =
            parse_quantity(&self.call("eth_blockNumber", Vec::new())?).map_err(|error| {
                self.record_failure("eth_blockNumber", "invalid_quantity");
                error
            })?;
        u64::try_from(block_number).map_err(|_| {
            self.record_failure("eth_blockNumber", "quantity_overflow");
            AdapterError::InvalidHex(block_number.to_string())
        })
    }

    pub fn native_balance(&mut self, address: &str) -> Result<u128, AdapterError>
    where
        T: RpcTransport,
    {
        self.chain_id()?;
        parse_quantity(&self.call(
            "eth_getBalance",
            vec![
                Value::String(address.to_owned()),
                Value::String("latest".to_owned()),
            ],
        )?)
        .map_err(|error| {
            self.record_failure("eth_getBalance", "invalid_quantity");
            error
        })
    }

    /// Reads a contract method without permitting transaction submission.
    pub fn contract_call(&mut self, address: &str, data: &str) -> Result<String, AdapterError>
    where
        T: RpcTransport,
    {
        validate_hex_data(address, "address").map_err(|error| {
            self.record_failure("eth_call", "invalid_address");
            error
        })?;
        validate_hex_data(data, "calldata").map_err(|error| {
            self.record_failure("eth_call", "invalid_calldata");
            error
        })?;
        self.contract_call_at(address, data, "latest")
    }

    fn contract_call_at(
        &mut self,
        address: &str,
        data: &str,
        block_tag: &str,
    ) -> Result<String, AdapterError>
    where
        T: RpcTransport,
    {
        let result = self.call(
            "eth_call",
            vec![
                serde_json::json!({ "to": address, "data": data }),
                Value::String(block_tag.to_owned()),
            ],
        )?;
        let value = result.as_str().map(str::to_owned).ok_or_else(|| {
            self.record_failure("eth_call", "invalid_result_shape");
            AdapterError::MalformedResponse("eth_call result must be a string".to_owned())
        })?;
        validate_hex_data(&value, "market-data value").map_err(|error| {
            self.record_failure("eth_call", "invalid_market_data");
            error
        })?;
        Ok(value)
    }

    pub fn read_market_data(
        &mut self,
        instrument: &str,
        address: &str,
        data: &str,
    ) -> Result<MarketData, AdapterError>
    where
        T: RpcTransport,
    {
        self.read_market_data_with_request(
            instrument,
            address,
            data,
            &ReadRequest {
                api_version: ADAPTER_VERSION,
                capability: MARKET_DATA_CAPABILITY.to_owned(),
            },
        )
    }

    pub fn read_market_data_with_request(
        &mut self,
        instrument: &str,
        address: &str,
        data: &str,
        request: &ReadRequest,
    ) -> Result<MarketData, AdapterError>
    where
        T: RpcTransport,
    {
        if !self.supported_versions().supports(request.api_version) {
            self.record_failure_with_request_id("request", "unsupported_version", None);
            return Err(AdapterError::UnsupportedVersion {
                requested: request.api_version,
                supported: self.supported_versions(),
            });
        }
        if request.capability != MARKET_DATA_CAPABILITY {
            self.record_failure_with_request_id("request", "capability_mismatch", None);
            return Err(AdapterError::CapabilityMismatch {
                capability: request.capability.clone(),
            });
        }
        if instrument.trim().is_empty() {
            self.record_failure("market_data", "invalid_instrument");
            return Err(AdapterError::MalformedResponse(
                "market-data instrument must not be empty".to_owned(),
            ));
        }
        self.chain_id()?;
        let observed_block = self.latest_block_number()?;
        let block_tag = format!("0x{observed_block:x}");
        let value = self.contract_call_at(address, data, &block_tag)?;
        let value_minor =
            u128::from_str_radix(value.trim_start_matches("0x"), 16).map_err(|_| {
                self.record_failure("eth_call", "invalid_market_data_quantity");
                AdapterError::MalformedResponse("market-data value is not numeric".to_owned())
            })?;
        Ok(MarketData {
            instrument: instrument.to_owned(),
            value_minor,
            observed_block,
        })
    }

    fn call(&mut self, method: &str, params: Vec<Value>) -> Result<Value, AdapterError>
    where
        T: RpcTransport,
    {
        self.last_failure = None;
        let request = RpcRequest::new(self.request_id, method, params);
        self.request_id = self.request_id.saturating_add(1);
        let bytes = self
            .transport
            .call(&request, self.timeout_millis)
            .map_err(|error| {
                self.record_failure(method, "transport");
                AdapterError::Transport(error)
            })?;
        if bytes.len() > MAX_RPC_RESPONSE_BYTES {
            self.record_failure(method, "response_too_large");
            return Err(AdapterError::MalformedResponse(
                "RPC response exceeds size limit".to_owned(),
            ));
        }
        let response: RpcResponse = serde_json::from_slice(&bytes).map_err(|error| {
            self.record_failure(method, "malformed_response");
            AdapterError::MalformedResponse(error.to_string())
        })?;
        if response.jsonrpc != "2.0" || response.id != request.id {
            self.record_failure(method, "response_identity_mismatch");
            return Err(AdapterError::MalformedResponse(
                "JSON-RPC version or request id mismatch".to_owned(),
            ));
        }
        if let Some(error) = response.error {
            self.record_failure(method, "rpc_error");
            return Err(AdapterError::Rpc {
                code: error.code,
                message: error.message,
            });
        }
        response.result.ok_or_else(|| {
            self.record_failure(method, "missing_result");
            AdapterError::MalformedResponse("response has neither result nor error".to_owned())
        })
    }
}

fn parse_quantity(value: &Value) -> Result<u128, AdapterError> {
    let value = value.as_str().ok_or_else(|| {
        AdapterError::MalformedResponse("quantity result must be a string".to_owned())
    })?;
    let digits = value
        .strip_prefix("0x")
        .ok_or_else(|| AdapterError::InvalidHex(value.to_owned()))?;
    u128::from_str_radix(digits, 16).map_err(|_| AdapterError::InvalidHex(value.to_owned()))
}

fn validate_hex_data(value: &str, field: &str) -> Result<(), AdapterError> {
    let digits = value.strip_prefix("0x").ok_or_else(|| {
        AdapterError::MalformedResponse(format!("{field} must be 0x-prefixed hexadecimal"))
    })?;
    if digits.len() % 2 != 0 || digits.chars().any(|digit| !digit.is_ascii_hexdigit()) {
        return Err(AdapterError::MalformedResponse(format!(
            "{field} must be valid hexadecimal"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    struct FixtureTransport {
        responses: VecDeque<Vec<u8>>,
        timeout: Option<u64>,
        requests: Vec<RpcRequest>,
    }

    impl FixtureTransport {
        fn new(responses: &[&str]) -> Self {
            Self {
                responses: responses
                    .iter()
                    .map(|response| response.as_bytes().to_vec())
                    .collect(),
                timeout: None,
                requests: Vec::new(),
            }
        }
    }

    impl RpcTransport for FixtureTransport {
        fn call(
            &mut self,
            request: &RpcRequest,
            timeout_millis: u64,
        ) -> Result<Vec<u8>, TransportError> {
            self.requests.push(request.clone());
            self.timeout = Some(timeout_millis);
            self.responses
                .pop_front()
                .ok_or_else(|| TransportError::Unavailable("fixture exhausted".to_owned()))
        }
    }

    #[test]
    fn capability_boundary_has_no_live_funds_authority() {
        let adapter = EthereumSepoliaAdapter::new(FixtureTransport::new(&[]), 500);
        assert!(adapter.capabilities().supports_market_data);
        assert!(!adapter.capabilities().supports_live_funds);
        assert_eq!(adapter.supported_version(), ADAPTER_VERSION);
    }

    #[test]
    fn malformed_json_is_reported_as_auditable_failure() {
        let mut adapter = EthereumSepoliaAdapter::new(FixtureTransport::new(&["not-json"]), 500);
        let error = adapter
            .latest_block_number()
            .expect_err("malformed JSON must fail");
        assert!(matches!(error, AdapterError::MalformedResponse(_)));
    }

    #[test]
    fn invalid_quantity_is_rejected() {
        let mut adapter = EthereumSepoliaAdapter::new(
            FixtureTransport::new(&[r#"{"jsonrpc":"2.0","id":1,"result":"not-hex"}"#]),
            500,
        );
        let error = adapter
            .latest_block_number()
            .expect_err("invalid quantity must fail");
        assert!(matches!(error, AdapterError::InvalidHex(_)));
    }

    #[test]
    fn rpc_error_is_not_treated_as_market_data() {
        let mut adapter = EthereumSepoliaAdapter::new(
            FixtureTransport::new(&[
                r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32000,"message":"upstream failed"}}"#,
            ]),
            500,
        );
        let error = adapter
            .latest_block_number()
            .expect_err("RPC errors must fail closed");
        assert_eq!(
            error,
            AdapterError::Rpc {
                code: -32000,
                message: "upstream failed".to_owned(),
            }
        );
    }

    #[test]
    fn transport_timeout_preserves_timeout_budget() {
        struct TimeoutTransport;

        impl RpcTransport for TimeoutTransport {
            fn call(
                &mut self,
                _request: &RpcRequest,
                timeout_millis: u64,
            ) -> Result<Vec<u8>, TransportError> {
                Err(TransportError::Timeout { timeout_millis })
            }
        }

        let mut adapter = EthereumSepoliaAdapter::new(TimeoutTransport, 275);
        let error = adapter
            .latest_block_number()
            .expect_err("timeout must be visible");
        assert_eq!(
            error,
            AdapterError::Transport(TransportError::Timeout {
                timeout_millis: 275
            })
        );
        assert_eq!(
            adapter.last_failure_audit(),
            Some(&FailureAudit {
                method: "eth_chainId".to_owned(),
                code: "transport".to_owned(),
                request_id: Some(1),
                timeout_millis: 275,
            })
        );
    }

    #[test]
    fn malformed_market_data_result_is_audited() {
        let mut adapter = EthereumSepoliaAdapter::new(
            FixtureTransport::new(&[
                r#"{"jsonrpc":"2.0","id":1,"result":"0xaa36a7"}"#,
                r#"{"jsonrpc":"2.0","id":2,"result":"0xaa36a7"}"#,
                r#"{"jsonrpc":"2.0","id":3,"result":"0x10"}"#,
                r#"{"jsonrpc":"2.0","id":4,"result":"0xzz"}"#,
            ]),
            500,
        );

        let error = adapter
            .read_market_data("ETH/USD", "0x1234", "0xab")
            .expect_err("non-numeric market data must fail");

        assert!(matches!(error, AdapterError::MalformedResponse(_)));
        assert_eq!(
            adapter.last_failure_audit(),
            Some(&FailureAudit {
                method: "eth_call".to_owned(),
                code: "invalid_market_data".to_owned(),
                request_id: Some(4),
                timeout_millis: 500,
            })
        );
    }

    #[test]
    fn unsupported_request_is_rejected_before_transport() {
        let transport = FixtureTransport::new(&[]);
        let mut adapter = EthereumSepoliaAdapter::new(transport, 500);
        let request = ReadRequest {
            api_version: ApiVersion { major: 2, minor: 0 },
            capability: MARKET_DATA_CAPABILITY.to_owned(),
        };

        let error = adapter
            .read_market_data_with_request("ETH/USD", "0x1234", "0xab", &request)
            .expect_err("unsupported versions must fail before transport");

        assert!(matches!(error, AdapterError::UnsupportedVersion { .. }));
        assert_eq!(
            adapter
                .last_failure_audit()
                .map(|audit| audit.code.as_str()),
            Some("unsupported_version")
        );
        assert_eq!(
            adapter
                .last_failure_audit()
                .and_then(|audit| audit.request_id),
            None
        );
    }

    #[test]
    fn unsupported_capability_is_rejected_before_transport() {
        let transport = FixtureTransport::new(&[]);
        let mut adapter = EthereumSepoliaAdapter::new(transport, 500);
        let request = ReadRequest {
            api_version: ADAPTER_VERSION,
            capability: "live_execution".to_owned(),
        };

        let error = adapter
            .read_market_data_with_request("ETH/USD", "0x1234", "0xab", &request)
            .expect_err("unsupported capabilities must fail before transport");

        assert_eq!(
            error,
            AdapterError::CapabilityMismatch {
                capability: "live_execution".to_owned()
            }
        );
        assert_eq!(
            adapter
                .last_failure_audit()
                .map(|audit| audit.code.as_str()),
            Some("capability_mismatch")
        );
        assert_eq!(
            adapter
                .last_failure_audit()
                .and_then(|audit| audit.request_id),
            None
        );
    }

    #[test]
    fn malformed_result_shape_is_audited() {
        let mut adapter = EthereumSepoliaAdapter::new(
            FixtureTransport::new(&[
                r#"{"jsonrpc":"2.0","id":1,"result":"0xaa36a7"}"#,
                r#"{"jsonrpc":"2.0","id":2,"result":"0xaa36a7"}"#,
                r#"{"jsonrpc":"2.0","id":3,"result":"0x10"}"#,
                r#"{"jsonrpc":"2.0","id":4,"result":17}"#,
            ]),
            500,
        );

        let error = adapter
            .read_market_data("ETH/USD", "0x1234", "0xab")
            .expect_err("non-string results must fail");

        assert!(matches!(error, AdapterError::MalformedResponse(_)));
        assert_eq!(
            adapter
                .last_failure_audit()
                .map(|audit| audit.code.as_str()),
            Some("invalid_result_shape")
        );
    }

    #[test]
    fn numeric_overflow_is_audited() {
        let mut adapter = EthereumSepoliaAdapter::new(
            FixtureTransport::new(&[
                r#"{"jsonrpc":"2.0","id":1,"result":"0xaa36a7"}"#,
                r#"{"jsonrpc":"2.0","id":2,"result":"0xaa36a7"}"#,
                r#"{"jsonrpc":"2.0","id":3,"result":"0x10"}"#,
                r#"{"jsonrpc":"2.0","id":4,"result":"0xffffffffffffffffffffffffffffffff00"}"#,
            ]),
            500,
        );

        let error = adapter
            .read_market_data("ETH/USD", "0x1234", "0xab")
            .expect_err("values above u128 must fail");

        assert!(matches!(error, AdapterError::MalformedResponse(_)));
        assert_eq!(
            adapter
                .last_failure_audit()
                .map(|audit| audit.code.as_str()),
            Some("invalid_market_data_quantity")
        );
    }
}
