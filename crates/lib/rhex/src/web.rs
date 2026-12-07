//! `ToWeb`, `FromWeb`, `WebFormItem`, and `WebCodecRegistry` for translating
//! between internal `rt_structs` and populated `LGatewayUI` form/display schemas.

use std::{collections::HashMap, sync::Arc};

use anyhow::{Result, anyhow};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use iroh::{EndpointId, PublicKey};
use rt_structs::{
    identity::{RtIdentityProjection, RtIdentitySelf},
    alias::RtAliasSet,
    data::RtRecordData,
    image::ImageRecordCodec,
    video::VideoRecordCodec,
    swarm::SwarmBootstrapConfig,
    key::{RtKeyGrant, RtKeyRevoke},
    lattice::{RtLatticeGenesis, RtLatticeManifesto},
    policy::{RtPolicySet, Rule},
    request::{RtRequestBlob, RtRequestRhex},
    scope::{RtChainMerge, RtScopeCreate, RtScopeEnd, RtScopeGenesis, RtScopeRequest, RtScopeRevoke, RtScopeUpdate},
    usher::{RtUsherAssign, RtUsherDismiss, RtUsherMirror, UsherRole},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{data::RhexData, rt_structs};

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

    pub fn with_builtins() -> Self {
        let mut reg = Self::new();
        reg.register("policy:set", Arc::new(CborCodec::<RtPolicySet>::default()));
        reg.register("key:grant", Arc::new(CborCodec::<RtKeyGrant>::default()));
        reg.register("key:revoke", Arc::new(CborCodec::<RtKeyRevoke>::default()));
        reg.register("alias:set", Arc::new(CborCodec::<RtAliasSet>::default()));
        reg.register("record:data", Arc::new(CborCodec::<RtRecordData>::default()));
        reg.register("record:image", Arc::new(ImageRecordCodec::default()));
        reg.register("record:video", Arc::new(VideoRecordCodec::default()));
        reg.register("swarm:config", Arc::new(CborCodec::<SwarmBootstrapConfig>::default()));
        reg.register(
            "usher:assign",
            Arc::new(CborCodec::<RtUsherAssign>::default()),
        );
        reg.register(
            "usher:dismiss",
            Arc::new(CborCodec::<RtUsherDismiss>::default()),
        );
        reg.register(
            "usher:mirror",
            Arc::new(CborCodec::<RtUsherMirror>::default()),
        );
        reg.register(
            "scope:genesis",
            Arc::new(JsonCodec::<RtScopeGenesis>::default()),
        );
        reg.register(
            "scope:create",
            Arc::new(CborCodec::<RtScopeCreate>::default()),
        );
        reg.register(
            "scope:request",
            Arc::new(CborCodec::<RtScopeRequest>::default()),
        );
        reg.register("scope:end", Arc::new(CborCodec::<RtScopeEnd>::default()));
        reg.register(
            "scope:update",
            Arc::new(CborCodec::<RtScopeUpdate>::default()),
        );
        reg.register(
            "scope:revoke",
            Arc::new(CborCodec::<RtScopeRevoke>::default()),
        );
        reg.register(
            "chain:merge",
            Arc::new(CborCodec::<RtChainMerge>::default()),
        );
        reg.register(
            "identity:self",
            Arc::new(CborCodec::<RtIdentitySelf>::default()),
        );
        reg.register(
            "identity:projection",
            Arc::new(CborCodec::<RtIdentityProjection>::default()),
        );
        reg.register(
            "lattice:genesis",
            Arc::new(CborCodec::<RtLatticeGenesis>::default()),
        );
        reg.register(
            "lattice:manifesto",
            Arc::new(CborCodec::<RtLatticeManifesto>::default()),
        );
        reg.register(
            "query:rhex",
            Arc::new(CborCodec::<RtRequestRhex>::default()),
        );
        reg.register(
            "query:blob",
            Arc::new(CborCodec::<RtRequestBlob>::default()),
        );
        reg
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

fn b64_to_32(s: &str) -> Result<[u8; 32]> {
    let bytes = URL_SAFE_NO_PAD.decode(s.trim())?;
    bytes
        .try_into()
        .map_err(|_| anyhow!("Expected 32 bytes for base64url value"))
}

fn b64_to_pubkey(s: &str) -> Result<PublicKey> {
    Ok(PublicKey::from_bytes(&b64_to_32(s)?)?)
}

fn pubkeys_to_web(keys: &[PublicKey]) -> Vec<String> {
    keys.iter()
        .map(|k| URL_SAFE_NO_PAD.encode(k.as_bytes()))
        .collect()
}

fn sigils_to_web(keys: &[[u8; 10]]) -> Vec<String> {
    keys.iter().map(crate::signature::format_sigil).collect()
}

fn sigils_from_web(val: &Value, field: &str) -> Result<Vec<[u8; 10]>> {
    let Some(arr) = val.get(field).and_then(|v| v.as_array()) else {
        return Ok(vec![]);
    };
    arr.iter()
        .map(|v| {
            let s = v
                .as_str()
                .ok_or_else(|| anyhow::anyhow!("'{field}' entries must be strings"))?;
            crate::signature::parse_sigil_id(s)
        })
        .collect()
}

fn pq_grant_keys_from_web(val: &Value, field: &str) -> Result<Vec<([u8; 10], Vec<u8>)>> {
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
        let sigil = crate::signature::parse_sigil_id(sig_str)
            .unwrap_or_else(|_| crate::signature::sigil_bytes_for_pk(&pq_bytes));
        out.push((sigil, pq_bytes));
    }
    Ok(out)
}

fn pq_keys_from_web(val: &Value, field: &str) -> Result<Vec<(PublicKey, Vec<u8>)>> {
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

fn pubkeys_from_web(val: &Value, field: &str) -> Result<Vec<PublicKey>> {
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

fn endpoints_to_web(eps: &[EndpointId]) -> Vec<String> {
    eps.iter()
        .map(|e| URL_SAFE_NO_PAD.encode(e.as_bytes()))
        .collect()
}

fn endpoints_from_web(val: &Value, field: &str) -> Result<Vec<EndpointId>> {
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

// ============================================================================
// 1-to-1 `ToWeb` / `FromWeb` Implementations for Every `rt_struct`
// ============================================================================

impl ToWeb for RtPolicySet {
    fn to_web_form(&self) -> Vec<WebFormItem> {
        let rules_val = serde_json::to_value(&self.rules).unwrap_or_else(|_| json!([]));
        vec![
            WebFormItem::Panel(
                WebPanel::new(
                    "Policy Overview",
                    vec![
                        WebFormItem::Field(
                            WebField::new(
                                "desc",
                                "Description",
                                WebFieldKind::Text,
                                json!(self.desc),
                            )
                            .with_width(WebWidth::Half),
                        ),
                        WebFormItem::Field(
                            WebField::new(
                                "tags",
                                "Policy Tags",
                                WebFieldKind::Json,
                                json!(self.tags),
                            )
                            .with_widget(WebWidget::TagChips)
                            .with_width(WebWidth::Half),
                        ),
                    ],
                )
                .with_icon("shield_check"),
            ),
            WebFormItem::Panel(
                WebPanel::new(
                    "Rules & Validity Window",
                    vec![
                        WebFormItem::Field(
                            WebField::new("rules", "Rules (JSON)", WebFieldKind::Json, rules_val)
                                .with_widget(WebWidget::Textarea)
                                .with_width(WebWidth::Full),
                        ),
                        WebFormItem::Field(
                            WebField::new(
                                "eff",
                                "Effective At",
                                WebFieldKind::Number,
                                json!(self.eff),
                            )
                            .with_widget(WebWidget::Datetime)
                            .with_width(WebWidth::Half),
                        ),
                        WebFormItem::Field(
                            WebField::new(
                                "exp",
                                "Expires At",
                                WebFieldKind::Number,
                                json!(self.exp),
                            )
                            .with_widget(WebWidget::Datetime)
                            .with_width(WebWidth::Half),
                        ),
                        WebFormItem::Field(
                            WebField::new(
                                "issued",
                                "Issued At",
                                WebFieldKind::Number,
                                json!(self.issued),
                            )
                            .with_widget(WebWidget::Datetime)
                            .with_width(WebWidth::Half)
                            .read_only(true),
                        ),
                    ],
                )
                .with_icon("calendar"),
            ),
        ]
    }

    fn empty_web_form() -> Vec<WebFormItem> {
        RtPolicySet {
            desc: "Standard scope policy".to_string(),
            rules: vec![],
            eff: 0,
            exp: 1_800_000_000_000,
            tags: vec![],
            issued: 0,
        }
        .to_web_form()
    }
}
impl FromWeb for RtPolicySet {
    fn from_web(val: &Value) -> Result<Self> {
        let rules: Vec<Rule> =
            serde_json::from_value(val.get("rules").cloned().unwrap_or(json!([])))?;
        Ok(Self {
            desc: val
                .get("desc")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string(),
            rules,
            eff: val.get("eff").and_then(|v| v.as_u64()).unwrap_or(0),
            exp: val.get("exp").and_then(|v| v.as_u64()).unwrap_or(0),
            tags: serde_json::from_value(val.get("tags").cloned().unwrap_or(json!([])))?,
            issued: val.get("issued").and_then(|v| v.as_u64()).unwrap_or(0),
        })
    }
}

impl ToWeb for RtKeyGrant {
    fn to_web_form(&self) -> Vec<WebFormItem> {
        vec![
            WebFormItem::Panel(
                WebPanel::new(
                    "Target Keys & Groups",
                    vec![
                        WebFormItem::Field(
                            WebField::new(
                                "groups",
                                "Groups",
                                WebFieldKind::Json,
                                json!(self.groups),
                            )
                            .with_widget(WebWidget::TagChips)
                            .with_width(WebWidth::Half),
                        ),
                        WebFormItem::Field(
                            WebField::new(
                                "keys",
                                "Keys",
                                WebFieldKind::PubkeyList,
                                json!(sigils_to_web(&self.keys)),
                            )
                            .with_widget(WebWidget::Textarea)
                            .with_width(WebWidth::Half),
                        ),
                    ],
                )
                .with_icon("key"),
            ),
            WebFormItem::Panel(
                WebPanel::new(
                    "Grant Lifetime",
                    vec![
                        WebFormItem::Field(
                            WebField::new(
                                "eff",
                                "Effective At",
                                WebFieldKind::Number,
                                json!(self.eff),
                            )
                            .with_widget(WebWidget::Datetime)
                            .with_width(WebWidth::Half),
                        ),
                        WebFormItem::Field(
                            WebField::new(
                                "exp",
                                "Expires At",
                                WebFieldKind::Number,
                                json!(self.exp),
                            )
                            .with_widget(WebWidget::Datetime)
                            .with_tone(WebTone::Warn)
                            .with_width(WebWidth::Half),
                        ),
                    ],
                )
                .with_icon("clock"),
            ),
        ]
    }

    fn empty_web_form() -> Vec<WebFormItem> {
        RtKeyGrant {
            groups: vec!["author".to_string()],
            keys: vec![],
            pq_keys: vec![],
            eff: 0,
            exp: 1_800_000_000_000,
        }
        .to_web_form()
    }
}
impl FromWeb for RtKeyGrant {
    fn from_web(val: &Value) -> Result<Self> {
        Ok(Self {
            groups: serde_json::from_value(val.get("groups").cloned().unwrap_or(json!([])))?,
            keys: sigils_from_web(val, "keys")?,
            pq_keys: pq_grant_keys_from_web(val, "pq_keys")?,
            eff: val.get("eff").and_then(|v| v.as_u64()).unwrap_or(0),
            exp: val.get("exp").and_then(|v| v.as_u64()).unwrap_or(0),
        })
    }
}

impl ToWeb for RtKeyRevoke {
    fn to_web_form(&self) -> Vec<WebFormItem> {
        vec![WebFormItem::Panel(
            WebPanel::new(
                "Revoke Access",
                vec![
                    WebFormItem::Field(
                        WebField::new("groups", "Groups", WebFieldKind::Json, json!(self.groups))
                            .with_widget(WebWidget::TagChips)
                            .with_tone(WebTone::Critical)
                            .with_width(WebWidth::Half),
                    ),
                    WebFormItem::Field(
                        WebField::new(
                            "keys",
                            "Keys to Revoke",
                            WebFieldKind::PubkeyList,
                            json!(sigils_to_web(&self.keys)),
                        )
                        .with_widget(WebWidget::Textarea)
                        .with_tone(WebTone::Critical)
                        .with_width(WebWidth::Half),
                    ),
                ],
            )
            .with_icon("shield_alert")
            .with_tone(WebTone::Critical),
        )]
    }

    fn empty_web_form() -> Vec<WebFormItem> {
        RtKeyRevoke {
            groups: vec!["author".to_string()],
            keys: vec![],
        }
        .to_web_form()
    }
}
impl FromWeb for RtKeyRevoke {
    fn from_web(val: &Value) -> Result<Self> {
        Ok(Self {
            groups: serde_json::from_value(val.get("groups").cloned().unwrap_or(json!([])))?,
            keys: sigils_from_web(val, "keys")?,
        })
    }
}

impl ToWeb for RtAliasSet {
    fn to_web_form(&self) -> Vec<WebFormItem> {
        let addr = if self.address == [0u8; 32] {
            String::new()
        } else {
            hex::encode(self.address)
        };
        vec![
            WebFormItem::Field(
                WebField::new(
                    "label",
                    "Alias Label",
                    WebFieldKind::Text,
                    json!(self.label),
                )
                .with_icon("at_sign")
                .with_width(WebWidth::Half),
            ),
            WebFormItem::Field(
                WebField::new(
                    "address",
                    "Target Record Hash (curr)",
                    WebFieldKind::Text,
                    json!(addr),
                )
                .with_icon("hash")
                .with_width(WebWidth::Half),
            ),
        ]
    }

    fn empty_web_form() -> Vec<WebFormItem> {
        RtAliasSet {
            label: String::new(),
            address: [0u8; 32],
        }
        .to_web_form()
    }
}
impl FromWeb for RtAliasSet {
    fn from_web(val: &Value) -> Result<Self> {
        let label = val
            .get("label")
            .and_then(|v| v.as_str())
            .ok_or_else(|| anyhow!("Missing 'label'"))?
            .to_string();
        let addr_str = val
            .get("address")
            .and_then(|v| v.as_str())
            .ok_or_else(|| anyhow!("Missing 'address'"))?;
        let clean = addr_str.trim();
        let address = if clean.len() == 64 && clean.chars().all(|c| c.is_ascii_hexdigit()) {
            let bytes = hex::decode(clean)?;
            bytes.try_into().map_err(|_| anyhow!("Expected 32-byte hex hash"))?
        } else {
            b64_to_32(clean)?
        };
        Ok(Self { label, address })
    }
}

fn usher_role_options() -> Vec<(String, String)> {
    vec![
        ("actor".into(), "Actor".into()),
        ("quorum".into(), "Quorum".into()),
        ("observer".into(), "Observer".into()),
        ("mirror".into(), "Mirror".into()),
        ("cache".into(), "Cache".into()),
        ("other".into(), "Other".into()),
    ]
}

impl ToWeb for RtUsherAssign {
    fn to_web_form(&self) -> Vec<WebFormItem> {
        let roles: Vec<String> = self.roles.iter().filter_map(|r| r.to_str().ok()).collect();
        vec![
            WebFormItem::Field(
                WebField::new("roles", "Usher Roles", WebFieldKind::Json, json!(roles))
                    .with_widget(WebWidget::MultiSelect {
                        options: usher_role_options(),
                    })
                    .with_width(WebWidth::Half),
            ),
            WebFormItem::Field(
                WebField::new(
                    "keys",
                    "Usher Keys",
                    WebFieldKind::PubkeyList,
                    json!(pubkeys_to_web(&self.keys)),
                )
                .with_width(WebWidth::Half),
            ),
            WebFormItem::Field(
                WebField::new("eff", "Effective At", WebFieldKind::Number, json!(self.eff))
                    .with_widget(WebWidget::Datetime)
                    .with_width(WebWidth::Half),
            ),
            WebFormItem::Field(
                WebField::new("exp", "Expires At", WebFieldKind::Number, json!(self.exp))
                    .with_widget(WebWidget::Datetime)
                    .with_width(WebWidth::Half),
            ),
        ]
    }

    fn empty_web_form() -> Vec<WebFormItem> {
        RtUsherAssign {
            roles: vec![UsherRole::Quorum],
            keys: vec![],
            pq_keys: vec![],
            eff: 0,
            exp: 1_800_000_000_000,
        }
        .to_web_form()
    }
}
impl FromWeb for RtUsherAssign {
    fn from_web(val: &Value) -> Result<Self> {
        let role_strs: Vec<String> =
            serde_json::from_value(val.get("roles").cloned().unwrap_or(json!([])))?;
        let roles = role_strs
            .iter()
            .map(|s| UsherRole::from_string(s))
            .collect::<Result<Vec<_>>>()?;
        Ok(Self {
            roles,
            keys: pubkeys_from_web(val, "keys")?,
            pq_keys: pq_keys_from_web(val, "pq_keys")?,
            eff: val.get("eff").and_then(|v| v.as_u64()).unwrap_or(0),
            exp: val.get("exp").and_then(|v| v.as_u64()).unwrap_or(0),
        })
    }
}

impl ToWeb for RtUsherDismiss {
    fn to_web_form(&self) -> Vec<WebFormItem> {
        let roles: Vec<String> = self.roles.iter().filter_map(|r| r.to_str().ok()).collect();
        vec![
            WebFormItem::Field(
                WebField::new(
                    "roles",
                    "Roles to Dismiss",
                    WebFieldKind::Json,
                    json!(roles),
                )
                .with_widget(WebWidget::MultiSelect {
                    options: usher_role_options(),
                })
                .with_tone(WebTone::Warn)
                .with_width(WebWidth::Half),
            ),
            WebFormItem::Field(
                WebField::new(
                    "keys",
                    "Usher Keys",
                    WebFieldKind::PubkeyList,
                    json!(pubkeys_to_web(&self.keys)),
                )
                .with_tone(WebTone::Warn)
                .with_width(WebWidth::Half),
            ),
        ]
    }

    fn empty_web_form() -> Vec<WebFormItem> {
        RtUsherDismiss {
            roles: vec![],
            keys: vec![],
        }
        .to_web_form()
    }
}
impl FromWeb for RtUsherDismiss {
    fn from_web(val: &Value) -> Result<Self> {
        let role_strs: Vec<String> =
            serde_json::from_value(val.get("roles").cloned().unwrap_or(json!([])))?;
        let roles = role_strs
            .iter()
            .map(|s| UsherRole::from_string(s))
            .collect::<Result<Vec<_>>>()?;
        Ok(Self {
            roles,
            keys: pubkeys_from_web(val, "keys")?,
        })
    }
}

impl ToWeb for RtScopeGenesis {
    fn to_web_form(&self) -> Vec<WebFormItem> {
        vec![WebFormItem::Field(
            WebField::new(
                "desc",
                "Scope Description",
                WebFieldKind::Text,
                json!(self.desc),
            )
            .with_icon("hexagon")
            .with_width(WebWidth::Full),
        )]
    }

    fn empty_web_form() -> Vec<WebFormItem> {
        RtScopeGenesis {
            desc: "Genesis".to_string(),
            parent_create_hash: None,
            parent_at: None,
        }
        .to_web_form()
    }
}
impl FromWeb for RtScopeGenesis {
    fn from_web(val: &Value) -> Result<Self> {
        Ok(serde_json::from_value(val.clone())?)
    }
}

impl ToWeb for RtScopeCreate {
    fn to_web_form(&self) -> Vec<WebFormItem> {
        vec![
            WebFormItem::Field(
                WebField::new("scope", "Scope", WebFieldKind::Text, json!(self.scope))
                    .with_width(WebWidth::Half),
            ),
            WebFormItem::Field(
                WebField::new(
                    "creator",
                    "Creator Key",
                    WebFieldKind::Pubkey,
                    json!(crate::signature::format_sigil(&self.creator)),
                )
                .with_widget(WebWidget::KeyPicker)
                .with_width(WebWidth::Half),
            ),
            WebFormItem::Field(
                WebField::new(
                    "ushers",
                    "Ushers",
                    WebFieldKind::PubkeyList,
                    json!(endpoints_to_web(&self.ushers)),
                )
                .with_width(WebWidth::Full),
            ),
            WebFormItem::Field(
                WebField::new(
                    "open_scope",
                    &format!("Open lattice://{}", self.scope),
                    WebFieldKind::Text,
                    json!(self.scope),
                )
                .with_widget(WebWidget::Button {
                    action: "pin_and_scope".to_string(),
                    target_scope: self.scope.clone(),
                    pin_current: Some(true),
                    variant: Some("primary".to_string()),
                })
                .with_icon("external_link")
                .with_width(WebWidth::Full),
            ),
        ]
    }

    fn empty_web_form() -> Vec<WebFormItem> {
        vec![
            WebFormItem::Field(
                WebField::new("scope", "Scope", WebFieldKind::Text, json!(""))
                    .with_width(WebWidth::Half),
            ),
            WebFormItem::Field(
                WebField::new("creator", "Creator Key", WebFieldKind::Pubkey, json!(""))
                    .with_widget(WebWidget::KeyPicker)
                    .with_width(WebWidth::Half),
            ),
            WebFormItem::Field(
                WebField::new("ushers", "Ushers", WebFieldKind::PubkeyList, json!([]))
                    .with_width(WebWidth::Full),
            ),
        ]
    }
}
impl FromWeb for RtScopeCreate {
    fn from_web(val: &Value) -> Result<Self> {
        Ok(Self {
            scope: val
                .get("scope")
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow!("Missing 'scope'"))?
                .to_string(),
            creator: crate::signature::parse_sigil_id(
                val.get("creator")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| anyhow!("Missing 'creator'"))?,
            )?,
            ushers: endpoints_from_web(val, "ushers")?,
        })
    }
}

impl ToWeb for RtScopeRequest {
    fn to_web_form(&self) -> Vec<WebFormItem> {
        vec![
            WebFormItem::Field(
                WebField::new(
                    "scope",
                    "Subscope Name",
                    WebFieldKind::Text,
                    json!(self.scope),
                )
                .with_width(WebWidth::Half),
            ),
            WebFormItem::Field(
                WebField::new(
                    "token",
                    "Auth Token",
                    WebFieldKind::Binary,
                    json!(URL_SAFE_NO_PAD.encode(&self.token)),
                )
                .with_widget(WebWidget::FileBase64)
                .with_width(WebWidth::Half),
            ),
            WebFormItem::Field(
                WebField::new(
                    "ushers",
                    "Ushers",
                    WebFieldKind::PubkeyList,
                    json!(endpoints_to_web(&self.ushers)),
                )
                .with_width(WebWidth::Full),
            ),
        ]
    }

    fn empty_web_form() -> Vec<WebFormItem> {
        RtScopeRequest {
            scope: String::new(),
            token: vec![],
            ushers: vec![],
        }
        .to_web_form()
    }
}
impl FromWeb for RtScopeRequest {
    fn from_web(val: &Value) -> Result<Self> {
        let tok_str = val.get("token").and_then(|v| v.as_str()).unwrap_or("");
        let token = if tok_str.is_empty() {
            vec![]
        } else {
            URL_SAFE_NO_PAD.decode(tok_str)?
        };
        Ok(Self {
            scope: val
                .get("scope")
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow!("Missing 'scope'"))?
                .to_string(),
            token,
            ushers: endpoints_from_web(val, "ushers")?,
        })
    }
}

impl ToWeb for RtScopeEnd {
    fn to_web_form(&self) -> Vec<WebFormItem> {
        vec![WebFormItem::Panel(
            WebPanel::new(
                "Tombstone Scope (Irreversible)",
                vec![
                    WebFormItem::Field(
                        WebField::new(
                            "by",
                            "Authorizing Key",
                            WebFieldKind::Pubkey,
                            json!(URL_SAFE_NO_PAD.encode(self.by.as_bytes())),
                        )
                        .with_widget(WebWidget::KeyPicker)
                        .with_tone(WebTone::Critical)
                        .with_width(WebWidth::Half),
                    ),
                    WebFormItem::Field(
                        WebField::new(
                            "yes_im_sure",
                            "Confirm Tombstone",
                            WebFieldKind::Boolean,
                            json!(self.yes_im_sure),
                        )
                        .with_widget(WebWidget::Toggle)
                        .with_tone(WebTone::Critical)
                        .with_width(WebWidth::Half),
                    ),
                    WebFormItem::Field(
                        WebField::new(
                            "reason",
                            "Reason",
                            WebFieldKind::Text,
                            json!(self.reason.clone().unwrap_or_default()),
                        )
                        .with_tone(WebTone::Critical)
                        .with_width(WebWidth::Full),
                    ),
                ],
            )
            .with_icon("alert_triangle")
            .with_tone(WebTone::Critical),
        )]
    }

    fn empty_web_form() -> Vec<WebFormItem> {
        vec![WebFormItem::Panel(
            WebPanel::new(
                "Tombstone Scope (Irreversible)",
                vec![
                    WebFormItem::Field(
                        WebField::new("by", "Authorizing Key", WebFieldKind::Pubkey, json!(""))
                            .with_widget(WebWidget::KeyPicker)
                            .with_tone(WebTone::Critical)
                            .with_width(WebWidth::Half),
                    ),
                    WebFormItem::Field(
                        WebField::new(
                            "yes_im_sure",
                            "Confirm Tombstone",
                            WebFieldKind::Boolean,
                            json!(false),
                        )
                        .with_widget(WebWidget::Toggle)
                        .with_tone(WebTone::Critical)
                        .with_width(WebWidth::Half),
                    ),
                    WebFormItem::Field(
                        WebField::new("reason", "Reason", WebFieldKind::Text, json!(""))
                            .with_tone(WebTone::Critical)
                            .with_width(WebWidth::Full),
                    ),
                ],
            )
            .with_icon("alert_triangle")
            .with_tone(WebTone::Critical),
        )]
    }
}
impl FromWeb for RtScopeEnd {
    fn from_web(val: &Value) -> Result<Self> {
        Ok(Self {
            by: b64_to_pubkey(
                val.get("by")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| anyhow!("Missing 'by'"))?,
            )?,
            reason: val
                .get("reason")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            yes_im_sure: val
                .get("yes_im_sure")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
        })
    }
}

impl ToWeb for RtScopeUpdate {
    fn to_web_form(&self) -> Vec<WebFormItem> {
        vec![
            WebFormItem::Field(
                WebField::new(
                    "subscope",
                    "Subscope",
                    WebFieldKind::Text,
                    json!(self.subscope),
                )
                .with_width(WebWidth::Half),
            ),
            WebFormItem::Field(
                WebField::new(
                    "ushers",
                    "Ushers",
                    WebFieldKind::PubkeyList,
                    json!(endpoints_to_web(&self.ushers)),
                )
                .with_width(WebWidth::Half),
            ),
        ]
    }

    fn empty_web_form() -> Vec<WebFormItem> {
        RtScopeUpdate {
            subscope: String::new(),
            ushers: vec![],
        }
        .to_web_form()
    }
}
impl FromWeb for RtScopeUpdate {
    fn from_web(val: &Value) -> Result<Self> {
        Ok(Self {
            subscope: val
                .get("subscope")
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow!("Missing 'subscope'"))?
                .to_string(),
            ushers: endpoints_from_web(val, "ushers")?,
        })
    }
}

impl ToWeb for RtLatticeGenesis {
    fn to_web_form(&self) -> Vec<WebFormItem> {
        vec![
            WebFormItem::Field(
                WebField::new(
                    "at",
                    "Genesis Timestamp",
                    WebFieldKind::Number,
                    json!(self.at),
                )
                .with_widget(WebWidget::Datetime)
                .with_width(WebWidth::Half),
            ),
            WebFormItem::Field(
                WebField::new(
                    "genesis_key",
                    "Genesis Key",
                    WebFieldKind::Pubkey,
                    json!(URL_SAFE_NO_PAD.encode(self.genesis_key.as_bytes())),
                )
                .with_widget(WebWidget::KeyPicker)
                .with_width(WebWidth::Half),
            ),
        ]
    }

    fn empty_web_form() -> Vec<WebFormItem> {
        vec![
            WebFormItem::Field(
                WebField::new("at", "Genesis Timestamp", WebFieldKind::Number, json!(0))
                    .with_widget(WebWidget::Datetime)
                    .with_width(WebWidth::Half),
            ),
            WebFormItem::Field(
                WebField::new(
                    "genesis_key",
                    "Genesis Key",
                    WebFieldKind::Pubkey,
                    json!(""),
                )
                .with_widget(WebWidget::KeyPicker)
                .with_width(WebWidth::Half),
            ),
        ]
    }
}
impl FromWeb for RtLatticeGenesis {
    fn from_web(val: &Value) -> Result<Self> {
        Ok(Self {
            at: val.get("at").and_then(|v| v.as_i64()).unwrap_or(0),
            genesis_key: b64_to_pubkey(
                val.get("genesis_key")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| anyhow!("Missing 'genesis_key'"))?,
            )?,
        })
    }
}

impl ToWeb for RtLatticeManifesto {
    fn to_web_form(&self) -> Vec<WebFormItem> {
        vec![WebFormItem::Field(
            WebField::new(
                "text",
                "Manifesto Text",
                WebFieldKind::Text,
                json!(self.text),
            )
            .with_widget(WebWidget::Textarea)
            .with_width(WebWidth::Full),
        )]
    }

    fn empty_web_form() -> Vec<WebFormItem> {
        RtLatticeManifesto {
            text: String::new(),
        }
        .to_web_form()
    }
}
impl FromWeb for RtLatticeManifesto {
    fn from_web(val: &Value) -> Result<Self> {
        Ok(serde_json::from_value(val.clone())?)
    }
}

impl ToWeb for RtRequestRhex {
    fn to_web_form(&self) -> Vec<WebFormItem> {
        vec![WebFormItem::Field(
            WebField::new(
                "identifiers",
                "Identifiers (@alias, hex:..., base64:...)",
                WebFieldKind::Json,
                json!(self.identifiers),
            )
            .with_widget(WebWidget::TagChips)
            .with_width(WebWidth::Full),
        )]
    }

    fn empty_web_form() -> Vec<WebFormItem> {
        RtRequestRhex {
            identifiers: vec![],
            include_data: None,
            max_inline_bytes: None,
        }
        .to_web_form()
    }
}
impl FromWeb for RtRequestRhex {
    fn from_web(val: &Value) -> Result<Self> {
        Ok(serde_json::from_value(val.clone())?)
    }
}

impl ToWeb for RtUsherMirror {
    fn to_web_form(&self) -> Vec<WebFormItem> {
        vec![
            WebFormItem::Field(
                WebField::new("keys", "Mirror Usher Keys", WebFieldKind::PubkeyList, json!(pubkeys_to_web(&self.keys)))
                    .with_width(WebWidth::Full),
            ),
            WebFormItem::Field(
                WebField::new("eff", "Effective At", WebFieldKind::Number, json!(self.eff))
                    .with_widget(WebWidget::Datetime)
                    .with_width(WebWidth::Half),
            ),
            WebFormItem::Field(
                WebField::new("exp", "Expires At", WebFieldKind::Number, json!(self.exp))
                    .with_widget(WebWidget::Datetime)
                    .with_width(WebWidth::Half),
            ),
        ]
    }

    fn empty_web_form() -> Vec<WebFormItem> {
        RtUsherMirror {
            keys: vec![],
            eff: 0,
            exp: 1_000_000_000_000_000,
        }
        .to_web_form()
    }
}
impl FromWeb for RtUsherMirror {
    fn from_web(val: &Value) -> Result<Self> {
        Ok(Self {
            keys: pubkeys_from_web(val, "keys")?,
            eff: val.get("eff").and_then(|v| v.as_u64()).unwrap_or(0),
            exp: val.get("exp").and_then(|v| v.as_u64()).unwrap_or(1_000_000_000_000_000),
        })
    }
}

impl ToWeb for RtRequestBlob {
    fn to_web_form(&self) -> Vec<WebFormItem> {
        let hash_str = if self.hash == [0u8; 32] {
            String::new()
        } else {
            hex::encode(self.hash)
        };
        vec![
            WebFormItem::Field(
                WebField::new("hash", "Blob BLAKE3 Hash (hex or base64url)", WebFieldKind::Text, json!(hash_str))
                    .with_width(WebWidth::Full),
            ),
            WebFormItem::Field(
                WebField::new("offset", "Byte Offset", WebFieldKind::Number, json!(self.offset))
                    .with_width(WebWidth::Half),
            ),
            WebFormItem::Field(
                WebField::new("len", "Max Length (optional)", WebFieldKind::Number, json!(self.len))
                    .with_width(WebWidth::Half),
            ),
        ]
    }

    fn empty_web_form() -> Vec<WebFormItem> {
        RtRequestBlob {
            hash: [0u8; 32],
            offset: 0,
            len: None,
        }
        .to_web_form()
    }
}
impl FromWeb for RtRequestBlob {
    fn from_web(val: &Value) -> Result<Self> {
        let raw = val
            .get("hash")
            .and_then(|v| v.as_str())
            .ok_or_else(|| anyhow!("Missing 'hash'"))?
            .trim();
        let hash = if raw.len() == 64 && raw.chars().all(|c| c.is_ascii_hexdigit()) {
            let b = hex::decode(raw)?;
            b.try_into().map_err(|_| anyhow!("Expected 32-byte hex hash"))?
        } else {
            b64_to_32(raw)?
        };
        let offset = val.get("offset").and_then(|v| v.as_u64()).unwrap_or(0);
        let len = val.get("len").and_then(|v| v.as_u64()).filter(|&n| n > 0);
        Ok(Self { hash, offset, len })
    }
}

impl ToWeb for RtScopeRevoke {
    fn to_web_form(&self) -> Vec<WebFormItem> {
        vec![WebFormItem::Panel(
            WebPanel::new(
                "Revoke Scope",
                vec![WebFormItem::Field(
                    WebField::new("reason", "Reason", WebFieldKind::Text, json!(self.reason))
                        .with_width(WebWidth::Full),
                )],
            )
            .with_icon("shield_alert")
            .with_tone(WebTone::Critical),
        )]
    }

    fn empty_web_form() -> Vec<WebFormItem> {
        Self { reason: String::new() }.to_web_form()
    }
}

impl FromWeb for RtScopeRevoke {
    fn from_web(val: &Value) -> Result<Self> {
        Ok(Self {
            reason: val
                .get("reason")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string(),
        })
    }
}

impl ToWeb for RtIdentitySelf {
    fn to_web_form(&self) -> Vec<WebFormItem> {
        vec![WebFormItem::Panel(
            WebPanel::new(
                "SigilID Identity",
                vec![
                    WebFormItem::Field(
                        WebField::new("sigil_id", "SigilID", WebFieldKind::Text, json!(self.sigil_id))
                            .with_width(WebWidth::Half),
                    ),
                    WebFormItem::Field(
                        WebField::new("display_name", "Display Name", WebFieldKind::Text, json!(self.display_name))
                            .with_width(WebWidth::Half),
                    ),
                    WebFormItem::Field(
                        WebField::new("bio", "Bio", WebFieldKind::Text, json!(self.bio))
                            .with_widget(WebWidget::Textarea)
                            .with_width(WebWidth::Full),
                    ),
                ],
            )
            .with_icon("user"),
        )]
    }

    fn empty_web_form() -> Vec<WebFormItem> {
        Self {
            sigil_id: String::new(),
            display_name: String::new(),
            bio: String::new(),
        }
        .to_web_form()
    }
}

impl FromWeb for RtIdentitySelf {
    fn from_web(val: &Value) -> Result<Self> {
        Ok(Self {
            sigil_id: val.get("sigil_id").and_then(|v| v.as_str()).unwrap_or_default().to_string(),
            display_name: val.get("display_name").and_then(|v| v.as_str()).unwrap_or_default().to_string(),
            bio: val.get("bio").and_then(|v| v.as_str()).unwrap_or_default().to_string(),
        })
    }
}

impl ToWeb for RtIdentityProjection {
    fn to_web_form(&self) -> Vec<WebFormItem> {
        vec![WebFormItem::Panel(
            WebPanel::new(
                "Identity Projection",
                vec![
                    WebFormItem::Field(
                        WebField::new("target_scope", "Target Scope", WebFieldKind::Text, json!(self.target_scope))
                            .with_width(WebWidth::Half),
                    ),
                    WebFormItem::Field(
                        WebField::new("proof_hash", "Proof Hash", WebFieldKind::Text, json!(self.proof_hash.map(|h| URL_SAFE_NO_PAD.encode(h)).unwrap_or_default()))
                            .with_width(WebWidth::Half),
                    ),
                    WebFormItem::Field(
                        WebField::new("claim", "Claim", WebFieldKind::Text, json!(self.claim))
                            .with_widget(WebWidget::Textarea)
                            .with_width(WebWidth::Full),
                    ),
                ],
            )
            .with_icon("share"),
        )]
    }

    fn empty_web_form() -> Vec<WebFormItem> {
        Self {
            target_scope: String::new(),
            claim: String::new(),
            proof_hash: None,
        }
        .to_web_form()
    }
}

impl FromWeb for RtIdentityProjection {
    fn from_web(val: &Value) -> Result<Self> {
        let proof_hash = val
            .get("proof_hash")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .and_then(|s| URL_SAFE_NO_PAD.decode(s).ok())
            .and_then(|b| <[u8; 32]>::try_from(b.as_slice()).ok());
        Ok(Self {
            target_scope: val.get("target_scope").and_then(|v| v.as_str()).unwrap_or_default().to_string(),
            claim: val.get("claim").and_then(|v| v.as_str()).unwrap_or_default().to_string(),
            proof_hash,
        })
    }
}

impl ToWeb for RtChainMerge {
    fn to_web_form(&self) -> Vec<WebFormItem> {
        vec![WebFormItem::Panel(
            WebPanel::new(
                "Chain Fork Merge",
                vec![
                    WebFormItem::Field(
                        WebField::new("winning_tip", "Winning Tip", WebFieldKind::Text, json!(URL_SAFE_NO_PAD.encode(self.winning_tip)))
                            .with_width(WebWidth::Half),
                    ),
                    WebFormItem::Field(
                        WebField::new("losing_tip", "Losing Tip", WebFieldKind::Text, json!(URL_SAFE_NO_PAD.encode(self.losing_tip)))
                            .with_width(WebWidth::Half),
                    ),
                    WebFormItem::Field(
                        WebField::new("losing_blob_hash", "Archived Losing Blob", WebFieldKind::Text, json!(hex::encode(self.losing_blob_hash)))
                            .with_width(WebWidth::Half),
                    ),
                    WebFormItem::Field(
                        WebField::new("losing_blob_size", "Blob Size (B)", WebFieldKind::Number, json!(self.losing_blob_size))
                            .with_width(WebWidth::Half),
                    ),
                ],
            )
            .with_icon("git_merge"),
        )]
    }

    fn empty_web_form() -> Vec<WebFormItem> {
        Self {
            fork_prev: None,
            winning_tip: [0u8; 32],
            losing_tip: [0u8; 32],
            losing_blob_hash: [0u8; 32],
            losing_blob_size: 0,
        }
        .to_web_form()
    }
}

impl FromWeb for RtChainMerge {
    fn from_web(val: &Value) -> Result<Self> {
        let dec = |k: &str| -> [u8; 32] {
            val.get(k)
                .and_then(|v| v.as_str())
                .and_then(|s| URL_SAFE_NO_PAD.decode(s.trim()).ok())
                .and_then(|b| <[u8; 32]>::try_from(b.as_slice()).ok())
                .unwrap_or([0u8; 32])
        };
        Ok(Self {
            fork_prev: None,
            winning_tip: dec("winning_tip"),
            losing_tip: dec("losing_tip"),
            losing_blob_hash: dec("losing_blob_hash"),
            losing_blob_size: val.get("losing_blob_size").and_then(|v| v.as_u64()).unwrap_or(0),
        })
    }
}
