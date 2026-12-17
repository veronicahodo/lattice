use lattice::web::WebFormItem;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredKeyInfo {
    pub label: String,
    pub pubkey: String,
    pub sigil: String,
    pub role: String,
}

#[derive(Debug, Serialize)]
pub struct GetKeysResponse {
    pub keys: Vec<StoredKeyInfo>,
    pub ushers: Vec<StoredKeyInfo>,
    pub genesis_ms: Option<i64>,
    pub default_usher: String,
}

#[derive(Debug, Deserialize)]
pub struct PostScopeHead {
    pub scope: String,
    pub as_key: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct PostScopeHeadResponse {
    pub head: Option<String>,
    /// 0: Success (head is accurate)
    /// 1: Usher doesn't have a scope named `scope`
    /// 2: Unknown
    pub status: u8,
}

#[derive(Debug, Deserialize)]
pub struct PostScope {
    pub scope: String,
    pub identifiers: Vec<String>,
    pub as_key: Option<String>,
    #[serde(default)]
    pub include_data: Option<bool>,
}

#[derive(Debug, Serialize)]
pub struct PostScopeResponse {
    pub rhex: Vec<WebRhex>,
    pub response: String,
}

#[derive(Debug, Deserialize)]
pub struct PostTemplate {
    pub record_type: String,
    pub version: u16,
}

#[derive(Debug, Serialize)]
pub struct GetTemplateResponse {
    pub fields: Vec<WebFormItem>,
}

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AppendStage {
    Awaiting = 0,
    AuthorSigned = 1,
    UsherSigned = 2,
    QuorumAcquiringOrMet = 3,
    FinalSubmissionSuccessful = 4,
}

#[derive(Debug, Deserialize)]
pub struct PostAppend {
    pub input: WebRhexIntent,
    #[serde(default)]
    pub request_type: u8,
    pub token: Option<String>,
    /// Optional JSON payload from the UI template builder; encoded via `WebCodecRegistry`
    /// (or `RhexData::Json`) on the backend so `data_hash` is computed after canonical CBOR.
    pub data_json: Option<serde_json::Value>,
}

#[derive(Debug, Serialize)]
pub struct PostAppendResponse {
    pub action: u8,
    pub status: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub final_hash: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payload: Option<Vec<WebRhex>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum WebRhexData {
    None,
    Json {
        json: serde_json::Value,
    },
    Binary {
        base64url: String,
    },
    Mixed {
        meta: serde_json::Value,
        base64url: String,
    },
    Removed {
        reason: String,
    },
    BlobRef {
        hash: String,
        size: u64,
        mime: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebRhex {
    pub curr: String,
    pub intent: WebRhexIntent,
    pub context: Option<WebRhexContext>,
    pub sigs: Vec<WebRhexSignature>,
    pub data: Vec<u8>,
    pub data_view: WebRhexData,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display: Option<Vec<WebFormItem>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebRhexIntent {
    #[serde(default)]
    pub prev: String,
    pub scope: String,
    pub author: String,
    pub usher: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author_sigil: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usher_sigil: Option<String>,
    #[serde(default)]
    pub schema: String,
    pub rt: String,
    #[serde(default)]
    pub data_hash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebRhexContext {
    pub at: u64,
    pub s: Option<(String, String)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebAgileKey {
    pub kind: String,
    pub key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sigil: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebRhexSignature {
    pub key: WebAgileKey,
    pub sig: String,
    pub t: String,
}

// ============================================================================
