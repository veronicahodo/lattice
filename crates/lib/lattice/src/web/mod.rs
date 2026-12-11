//! `ToWeb`, `FromWeb`, `WebFormItem`, and `WebCodecRegistry` for translating
//! between internal `rt_structs` and populated `LGatewayUI` form/display schemas.

use std::{collections::HashMap, sync::Arc};

use anyhow::{Result, anyhow};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use iroh::{EndpointId, PublicKey};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use rhex::data::RhexData;

pub mod schema;
#[cfg(feature = "builtins")]
pub mod builtins;

pub use schema::{DynamicSchemaCodec, SchemaEncoding, SchemaField, SchemaPanel, SchemaSpec, WireCodec};

// ============================================================================
// UI Kit Schema Types (Matches `static/ui_kit.js` 1-to-1)
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WebFieldKind {
    Text,
    Number,
    Boolean,
    Pubkey,
    PubkeyList,
    Binary,
    Json,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WebTone {
    Normal,
    Warn,
    Critical,
    Disabled,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WebWidth {
    Sixth,
    Quarter,
    Half,
    Full,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WebWidget {
    Default,
    Slider {
        min: f64,
        max: f64,
        step: f64,
    },
    Dial {
        min: f64,
        max: f64,
        step: f64,
        #[serde(skip_serializing_if = "Option::is_none")]
        unit: Option<String>,
    },
    Toggle,
    Select {
        options: Vec<(String, String)>,
    },
    MultiSelect {
        options: Vec<(String, String)>,
    },
    TagChips,
    KeyPicker,
    FileBase64,
    Datetime,
    Textarea,
    ImageGallery {
        #[serde(skip_serializing_if = "Option::is_none")]
        single: Option<bool>,
        #[serde(skip_serializing_if = "Option::is_none")]
        blob_prefix: Option<String>,
    },
    VideoPlayer {
        #[serde(skip_serializing_if = "Option::is_none")]
        blob_prefix: Option<String>,
    },
    Button {
        action: String,
        target_scope: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        pin_current: Option<bool>,
        #[serde(skip_serializing_if = "Option::is_none")]
        variant: Option<String>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebField {
    pub name: String,
    pub label: String,
    pub kind: WebFieldKind,
    pub default_value: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub widget: Option<WebWidget>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tone: Option<WebTone>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<WebWidth>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(rename = "readOnly", skip_serializing_if = "Option::is_none")]
    pub read_only: Option<bool>,
    #[serde(rename = "showBadge", skip_serializing_if = "Option::is_none")]
    pub show_badge: Option<bool>,
}

impl WebField {
    pub fn new(name: &str, label: &str, kind: WebFieldKind, default_value: Value) -> Self {
        Self {
            name: name.to_string(),
            label: label.to_string(),
            kind,
            default_value,
            widget: None,
            tone: None,
            width: None,
            icon: None,
            read_only: None,
            show_badge: None,
        }
    }

    pub fn with_widget(mut self, widget: WebWidget) -> Self {
        self.widget = Some(widget);
        self
    }

    pub fn with_tone(mut self, tone: WebTone) -> Self {
        self.tone = Some(tone);
        self
    }

    pub fn with_width(mut self, width: WebWidth) -> Self {
        self.width = Some(width);
        self
    }

    pub fn with_icon(mut self, icon: &str) -> Self {
        self.icon = Some(icon.to_string());
        self
    }

    pub fn read_only(mut self, ro: bool) -> Self {
        self.read_only = Some(ro);
        self
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebPanel {
    #[serde(rename = "type")]
    pub kind: String,
    pub label: String,
    pub entries: Vec<WebFormItem>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tone: Option<WebTone>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub collapsible: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub collapsed: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dense: Option<bool>,
}

impl WebPanel {
    pub fn new(label: &str, entries: Vec<WebFormItem>) -> Self {
        Self {
            kind: "panel".to_string(),
            label: label.to_string(),
            entries,
            icon: None,
            tone: None,
            collapsible: None,
            collapsed: None,
            dense: None,
        }
    }

    pub fn with_tone(mut self, tone: WebTone) -> Self {
        self.tone = Some(tone);
        self
    }

    pub fn with_icon(mut self, icon: &str) -> Self {
        self.icon = Some(icon.to_string());
        self
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum WebFormItem {
    Panel(WebPanel),
    Field(WebField),
}

// ============================================================================
// Core Traits (`ToWeb`, `FromWeb`, and `WebRecordCodec`)
// ============================================================================

pub trait ToWeb {
    /// Renders `&self` into populated `WebFormItem` entries (used for Chain display).
    fn to_web_form(&self) -> Vec<WebFormItem>;

    /// Renders an empty/default template form (used by `POST /template` for Append).
    fn empty_web_form() -> Vec<WebFormItem>;
}

pub trait FromWeb: Sized {
    fn from_web(val: &Value) -> Result<Self>;
}

pub trait WebRecordCodec: Send + Sync {
    /// DeCBORs `raw_rhex_data` into the typed `rt_struct` and returns its populated `WebFormItem`s.
    fn decode_to_web(&self, raw_rhex_data: &[u8]) -> Result<Vec<WebFormItem>>;
    fn encode_from_web(&self, val: &Value) -> Result<RhexData>;
    fn web_form(&self) -> Vec<WebFormItem>;
}

// ============================================================================
// Registry
// ============================================================================

#[derive(Clone, Default)]
pub struct WebCodecRegistry {
    codecs: HashMap<String, Arc<dyn WebRecordCodec>>,
}

impl WebCodecRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register_schema(&mut self, key: impl Into<String>, spec: SchemaSpec) {
        self.register(key, Arc::new(DynamicSchemaCodec::new(spec)));
    }

    pub fn register(&mut self, rt: impl Into<String>, codec: Arc<dyn WebRecordCodec>) {
        self.codecs.insert(rt.into(), codec);
    }

    pub fn decode_to_web(
        &self,
        rt: &str,
        raw_rhex_data: &[u8],
    ) -> Option<Result<Vec<WebFormItem>>> {
        self.codecs.get(rt).map(|c| c.decode_to_web(raw_rhex_data))
    }

    pub fn encode_from_web(&self, rt: &str, val: &Value) -> Option<Result<RhexData>> {
        self.codecs.get(rt).map(|c| c.encode_from_web(val))
    }

    pub fn web_form(&self, rt: &str) -> Option<Vec<WebFormItem>> {
        self.codecs.get(rt).map(|c| c.web_form())
    }
}

// ============================================================================
// Generic Adapters (DeCBOR -> Populated `Vec<WebFormItem>`)
// ============================================================================

pub struct CborCodec<T>(std::marker::PhantomData<T>);
impl<T> Default for CborCodec<T> {
    fn default() -> Self {
        Self(std::marker::PhantomData)
    }
}

impl<T> WebRecordCodec for CborCodec<T>
where
    T: serde::Serialize + serde::de::DeserializeOwned + ToWeb + FromWeb + Send + Sync,
{
    fn decode_to_web(&self, raw_rhex_data: &[u8]) -> Result<Vec<WebFormItem>> {
        let rd: RhexData = cbor2::from_slice(raw_rhex_data)?;
        match rd {
            RhexData::Binary(bytes) => {
                let item: T = cbor2::from_slice(&bytes)?;
                Ok(item.to_web_form())
            }
            _ => Err(anyhow!("Expected RhexData::Binary for CBOR record type")),
        }
    }

    fn encode_from_web(&self, val: &Value) -> Result<RhexData> {
        let item = T::from_web(val)?;
        let bytes = cbor2::to_canonical_vec(&item)?;
        Ok(RhexData::Binary(bytes))
    }

    fn web_form(&self) -> Vec<WebFormItem> {
        T::empty_web_form()
    }
}

pub struct JsonCodec<T>(std::marker::PhantomData<T>);
impl<T> Default for JsonCodec<T> {
    fn default() -> Self {
        Self(std::marker::PhantomData)
    }
}

impl<T> WebRecordCodec for JsonCodec<T>
where
    T: serde::Serialize + serde::de::DeserializeOwned + ToWeb + FromWeb + Send + Sync,
{
    fn decode_to_web(&self, raw_rhex_data: &[u8]) -> Result<Vec<WebFormItem>> {
        let rd: RhexData = cbor2::from_slice(raw_rhex_data)?;
        match rd {
            RhexData::Json(bytes) => {
                let item: T = serde_json::from_slice(&bytes)?;
                Ok(item.to_web_form())
            }
            _ => Err(anyhow!("Expected RhexData::Json")),
        }
    }

    fn encode_from_web(&self, val: &Value) -> Result<RhexData> {
        let item = T::from_web(val)?;
        let bytes = serde_json::to_vec(&item)?;
        Ok(RhexData::Json(bytes))
    }

    fn web_form(&self) -> Vec<WebFormItem> {
        T::empty_web_form()
    }
}

// ============================================================================
// Key / Byte Helpers
// ============================================================================

pub(crate) fn b64_to_32(s: &str) -> Result<[u8; 32]> {
    let bytes = URL_SAFE_NO_PAD.decode(s.trim())?;
    bytes
        .try_into()
        .map_err(|_| anyhow!("Expected 32 bytes for base64url value"))
}

pub(crate) fn b64_to_pubkey(s: &str) -> Result<PublicKey> {
    Ok(PublicKey::from_bytes(&b64_to_32(s)?)?)
}

pub(crate) fn pubkeys_to_web(keys: &[PublicKey]) -> Vec<String> {
    keys.iter()
        .map(|k| URL_SAFE_NO_PAD.encode(k.as_bytes()))
        .collect()
}

pub(crate) fn sigils_to_web(keys: &[[u8; 10]]) -> Vec<String> {
    keys.iter().map(rhex::signature::format_sigil).collect()
}

pub(crate) fn sigils_from_web(val: &Value, field: &str) -> Result<Vec<[u8; 10]>> {
    let Some(arr) = val.get(field).and_then(|v| v.as_array()) else {
        return Ok(vec![]);
    };
    arr.iter()
        .map(|v| {
            let s = v
                .as_str()
                .ok_or_else(|| anyhow::anyhow!("'{field}' entries must be strings"))?;
            rhex::signature::parse_sigil_id(s)
        })
        .collect()
}

pub(crate) fn pq_grant_keys_from_web(val: &Value, field: &str) -> Result<Vec<([u8; 10], Vec<u8>)>> {
    let Some(arr) = val.get(field).and_then(|v| v.as_array()) else {
        return Ok(vec![]);
    };
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let Some(pair) = item.as_array() else {
            anyhow::bail!("Each entry in '{field}' must be [sigil_or_pk, pq_pk_b64]");
        };
        if pair.len() != 2 {
            anyhow::bail!("Each entry in '{field}' must have 2 elements");
        }
        let sig_str = pair[0].as_str().ok_or_else(|| anyhow::anyhow!("sigil must be string"))?;
        let pq_str = pair[1].as_str().ok_or_else(|| anyhow::anyhow!("pq key must be string"))?;
        let pq_bytes = URL_SAFE_NO_PAD.decode(pq_str.trim())?;
        let sigil = rhex::signature::parse_sigil_id(sig_str)
            .unwrap_or_else(|_| rhex::signature::sigil_bytes_for_pk(&pq_bytes));
        out.push((sigil, pq_bytes));
    }
    Ok(out)
}

pub(crate) fn pq_keys_from_web(val: &Value, field: &str) -> Result<Vec<(PublicKey, Vec<u8>)>> {
    let Some(arr) = val.get(field).and_then(|v| v.as_array()) else {
        return Ok(vec![]);
    };
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let Some(pair) = item.as_array() else {
            anyhow::bail!("Each entry in '{field}' must be [iroh_pk_b64, pq_pk_b64]");
        };
        if pair.len() != 2 {
            anyhow::bail!("Each entry in '{field}' must have 2 elements");
        }
        let pk_str = pair[0].as_str().ok_or_else(|| anyhow::anyhow!("iroh key must be string"))?;
        let pq_str = pair[1].as_str().ok_or_else(|| anyhow::anyhow!("pq key must be string"))?;
        let pk_bytes: [u8; 32] = URL_SAFE_NO_PAD
            .decode(pk_str.trim())?
            .try_into()
            .map_err(|_| anyhow::anyhow!("iroh key must be 32 bytes"))?;
        let pk = PublicKey::from_bytes(&pk_bytes)?;
        let pq_bytes = URL_SAFE_NO_PAD.decode(pq_str.trim())?;
        out.push((pk, pq_bytes));
    }
    Ok(out)
}

pub(crate) fn pubkeys_from_web(val: &Value, field: &str) -> Result<Vec<PublicKey>> {
    let arr = val
        .get(field)
        .and_then(|v| v.as_array())
        .ok_or_else(|| anyhow!("Missing array field '{field}'"))?;
    arr.iter()
        .map(|v| {
            let s = v
                .as_str()
                .ok_or_else(|| anyhow!("Expected base64url string in '{field}'"))?;
            b64_to_pubkey(s)
        })
        .collect()
}

pub(crate) fn endpoints_to_web(eps: &[EndpointId]) -> Vec<String> {
    eps.iter()
        .map(|e| URL_SAFE_NO_PAD.encode(e.as_bytes()))
        .collect()
}

pub(crate) fn endpoints_from_web(val: &Value, field: &str) -> Result<Vec<EndpointId>> {
    let Some(arr) = val.get(field).and_then(|v| v.as_array()) else {
        return Ok(vec![]);
    };
    arr.iter()
        .map(|v| {
            let s = v
                .as_str()
                .ok_or_else(|| anyhow!("Expected base64url string in '{field}'"))?;
            Ok(EndpointId::from_bytes(&b64_to_32(s)?)?)
        })
        .collect()
}

