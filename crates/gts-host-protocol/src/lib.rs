//! Versioned newline-delimited JSON-RPC protocol for local host plugins.

use gts_model::{ActorIdentity, ActorRole};
use serde::de::{self, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;
use std::fmt;

pub const PROTOCOL_VERSION: &str = "goodtime-spec.host/v1";
pub const MAX_FRAME_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Request {
    pub jsonrpc: String,
    pub id: u64,
    pub method: String,
    #[serde(default)]
    pub params: Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Response {
    pub jsonrpc: String,
    pub id: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<RpcError>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RpcError {
    pub code: i32,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

impl Response {
    pub fn ok(id: u64, result: Value) -> Self {
        Self {
            jsonrpc: "2.0".into(),
            id,
            result: Some(result),
            error: None,
        }
    }

    pub fn error(id: u64, code: i32, message: impl Into<String>) -> Self {
        Self {
            jsonrpc: "2.0".into(),
            id,
            result: None,
            error: Some(RpcError {
                code,
                message: message.into(),
                data: None,
            }),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct InitializeParams {
    pub protocol: String,
    pub capabilities: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SpawnParams {
    pub actor: ActorIdentity,
    #[serde(default)]
    pub role: Option<ActorRole>,
    pub session: String,
    pub node: String,
    pub parent: String,
    #[serde(default)]
    pub worktree: Option<String>,
    #[serde(default)]
    pub operation_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct WaitParams {
    pub session: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CancelParams {
    pub actor: ActorIdentity,
    pub session: String,
    pub reason: String,
    #[serde(default)]
    pub operation_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct NotifyParams {
    pub message: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AppInvokeParams {
    pub actor: ActorIdentity,
    pub command: String,
    #[serde(default)]
    pub args: Value,
    #[serde(default)]
    pub operation_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ApprovalChallengeParams {
    pub actor: ActorIdentity,
    pub gate: String,
    #[serde(default)]
    pub operation_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CapabilityIssueParams {
    pub actor: ActorIdentity,
    pub kind: String,
    #[serde(default)]
    pub node: Option<String>,
    #[serde(default)]
    pub round: Option<u32>,
    #[serde(default)]
    pub tree_sha256: Option<String>,
    #[serde(default)]
    pub subject: Option<String>,
    pub operation: String,
    pub scope: String,
    pub ttl_secs: u64,
    #[serde(default)]
    pub operation_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CapabilityRevokeParams {
    pub token: String,
    #[serde(default)]
    pub operation_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ApprovalApproveParams {
    pub actor: ActorIdentity,
    pub gate: String,
    pub approved_by: String,
    pub token: String,
    pub details: String,
    #[serde(default)]
    pub operation_id: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum ProtocolError {
    #[error("frame exceeds {MAX_FRAME_BYTES} bytes")]
    TooLarge,
    #[error("frame is not valid UTF-8")]
    Utf8,
    #[error("invalid JSON: {0}")]
    Json(String),
    #[error("duplicate JSON key: {0}")]
    DuplicateKey(String),
    #[error("frame must contain exactly one newline-terminated JSON value")]
    Framing,
}

pub fn encode_request(request: &Request) -> Result<Vec<u8>, ProtocolError> {
    encode(request)
}

pub fn encode_response(response: &Response) -> Result<Vec<u8>, ProtocolError> {
    encode(response)
}

fn encode(value: &impl Serialize) -> Result<Vec<u8>, ProtocolError> {
    let mut bytes =
        serde_json::to_vec(value).map_err(|error| ProtocolError::Json(error.to_string()))?;
    if bytes.len() + 1 > MAX_FRAME_BYTES {
        return Err(ProtocolError::TooLarge);
    }
    bytes.push(b'\n');
    Ok(bytes)
}

pub fn decode_frame(bytes: &[u8]) -> Result<Value, ProtocolError> {
    if bytes.len() > MAX_FRAME_BYTES {
        return Err(ProtocolError::TooLarge);
    }
    if !bytes.ends_with(b"\n") || bytes[..bytes.len() - 1].contains(&b'\n') {
        return Err(ProtocolError::Framing);
    }
    let text = std::str::from_utf8(&bytes[..bytes.len() - 1]).map_err(|_| ProtocolError::Utf8)?;
    let mut deserializer = serde_json::Deserializer::from_str(text);
    let value = UniqueValue::deserialize(UniqueValue, &mut deserializer).map_err(|error| {
        if let Some(message) = error.to_string().strip_prefix("duplicate key: ") {
            ProtocolError::DuplicateKey(message.to_string())
        } else {
            ProtocolError::Json(error.to_string())
        }
    })?;
    deserializer
        .end()
        .map_err(|error| ProtocolError::Json(error.to_string()))?;
    Ok(value)
}

struct UniqueValue;

impl<'de> DeserializeSeed<'de> for UniqueValue {
    type Value = Value;

    fn deserialize<D>(self, deserializer: D) -> Result<Value, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        deserializer.deserialize_any(UniqueVisitor)
    }
}

use serde::de::DeserializeSeed;

struct UniqueVisitor;

impl<'de> Visitor<'de> for UniqueVisitor {
    type Value = Value;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a JSON value with unique object keys")
    }

    fn visit_bool<E>(self, value: bool) -> Result<Value, E> {
        Ok(Value::Bool(value))
    }
    fn visit_i64<E>(self, value: i64) -> Result<Value, E> {
        Ok(Value::Number(value.into()))
    }
    fn visit_u64<E>(self, value: u64) -> Result<Value, E> {
        Ok(Value::Number(value.into()))
    }
    fn visit_f64<E: de::Error>(self, value: f64) -> Result<Value, E> {
        Ok(Value::Number(
            serde_json::Number::from_f64(value)
                .ok_or_else(|| de::Error::custom("non-finite number"))?,
        ))
    }
    fn visit_str<E>(self, value: &str) -> Result<Value, E> {
        Ok(Value::String(value.to_string()))
    }
    fn visit_string<E>(self, value: String) -> Result<Value, E> {
        Ok(Value::String(value))
    }
    fn visit_none<E>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }
    fn visit_unit<E>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }
    fn visit_seq<A>(self, mut seq: A) -> Result<Value, A::Error>
    where
        A: SeqAccess<'de>,
    {
        let mut values = Vec::new();
        while let Some(value) = seq.next_element_seed(UniqueValue)? {
            values.push(value);
        }
        Ok(Value::Array(values))
    }
    fn visit_map<A>(self, mut map: A) -> Result<Value, A::Error>
    where
        A: MapAccess<'de>,
    {
        let mut values = serde_json::Map::new();
        let mut keys = HashSet::new();
        while let Some(key) = map.next_key::<String>()? {
            if !keys.insert(key.clone()) {
                return Err(de::Error::custom(format!("duplicate key: {key}")));
            }
            values.insert(key, map.next_value_seed(UniqueValue)?);
        }
        Ok(Value::Object(values))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn frames_roundtrip_and_reject_duplicates() {
        let request = Request {
            jsonrpc: "2.0".into(),
            id: 1,
            method: "wait".into(),
            params: json!({"session":"s"}),
        };
        let bytes = encode_request(&request).unwrap();
        let value = decode_frame(&bytes).unwrap();
        assert_eq!(serde_json::from_value::<Request>(value).unwrap(), request);
        assert!(matches!(
            decode_frame(b"{\"id\":1,\"id\":2}\n"),
            Err(ProtocolError::DuplicateKey(_))
        ));
    }

    #[test]
    fn oversized_and_malformed_frames_are_rejected() {
        assert!(matches!(
            decode_frame(&vec![b'x'; MAX_FRAME_BYTES + 1]),
            Err(ProtocolError::TooLarge)
        ));
        assert!(matches!(decode_frame(b"{}"), Err(ProtocolError::Framing)));
        assert!(matches!(
            decode_frame(b"{bad}\n"),
            Err(ProtocolError::Json(_))
        ));
    }
}
