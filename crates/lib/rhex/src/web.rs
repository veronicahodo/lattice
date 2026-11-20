//! `ToWeb`, `FromWeb`, `WebFormItem`, and `WebCodecRegistry` for translating
//! between internal `rt_structs` and JSON + `LGatewayUI` widget/panel schemas.

use std::{collections::HashMap, sync::Arc};

use anyhow::{Result, anyhow};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use iroh::PublicKey;
use rt_structs::{
    alias::RtAliasSet,
    key::{RtKeyGrant, RtKeyRevoke},
    policy::RtPolicySet,
    scope::{RtScopeCreate, RtScopeEnd, RtScopeGenesis, RtScopeRequest, RtScopeUpdate},
    usher::{RtUsherAssign, RtUsherDismiss, UsherRole},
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
    pub tone: Option<WebTone>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub collapsible: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub collapsed: Option<bool>,
}

impl WebPanel {
    pub fn new(label: &str, entries: Vec<WebFormItem>) -> Self {
        Self {
            kind: "panel".to_string(),
            label: label.to_string(),
            entries,
            tone: None,
            collapsible: None,
            collapsed: None,
        }
    }

    pub fn with_tone(mut self, tone: WebTone) -> Self {
        self.tone = Some(tone);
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
// Core Traits (`ToWeb`, `FromWeb`, and Plugin-Ready `WebRecordCodec`)
// ============================================================================

pub trait ToWeb {
    fn to_web(&self) -> Result<Value>;

    fn web_form() -> Vec<WebFormItem> {
        vec![]
    }
}

pub trait FromWeb: Sized {
    fn from_web(val: &Value) -> Result<Self>;
}

pub trait WebRecordCodec: Send + Sync {
    fn decode_to_web(&self, raw_rhex_data: &[u8]) -> Result<Value>;
    fn encode_from_web(&self, val: &Value) -> Result<RhexData>;
    fn web_form(&self) -> Vec<WebFormItem>;
}

// ============================================================================
// Registry (Built-ins + Future Plugins)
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
        reg.register(
            "usher:assign",
            Arc::new(CborCodec::<RtUsherAssign>::default()),
        );
        reg.register(
            "usher:dismiss",
            Arc::new(CborCodec::<RtUsherDismiss>::default()),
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
        reg
    }

    pub fn register(&mut self, rt: impl Into<String>, codec: Arc<dyn WebRecordCodec>) {
        self.codecs.insert(rt.into(), codec);
    }

    pub fn decode_to_web(&self, rt: &str, raw_rhex_data: &[u8]) -> Option<Result<Value>> {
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
// Generic Adapters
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
    fn decode_to_web(&self, raw_rhex_data: &[u8]) -> Result<Value> {
        let rd: RhexData = cbor2::from_slice(raw_rhex_data)?;
        match rd {
            RhexData::Binary(bytes) => {
                let item: T = cbor2::from_slice(&bytes)?;
                item.to_web()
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
        T::web_form()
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
    fn decode_to_web(&self, raw_rhex_data: &[u8]) -> Result<Value> {
        let rd: RhexData = cbor2::from_slice(raw_rhex_data)?;
        match rd {
            RhexData::Json(bytes) => {
                let item: T = serde_json::from_slice(&bytes)?;
                item.to_web()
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
        T::web_form()
    }
}

// ============================================================================
// Key / Byte Helpers
// ============================================================================

fn b64_to_32(s: &str) -> Result<[u8; 32]> {
    let bytes = URL_SAFE_NO_PAD.decode(s.trim())?;
    bytes
        .try_into()
        .map_err(|_| anyhow!("Expected 32-byte base64url value"))
}

fn b64_to_pubkey(s: &str) -> Result<PublicKey> {
    Ok(PublicKey::from_bytes(&b64_to_32(s)?)?)
}

fn pubkeys_to_web(keys: &[PublicKey]) -> Vec<String> {
    keys.iter()
        .map(|k| URL_SAFE_NO_PAD.encode(k.as_bytes()))
        .collect()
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

// ============================================================================
// Built-in `ToWeb` / `FromWeb` Implementations (with `LGatewayUI` Panel Forms)
// ============================================================================

impl ToWeb for RtPolicySet {
    fn web_form() -> Vec<WebFormItem> {
        vec![
            WebFormItem::Panel(WebPanel::new(
                "Policy Overview",
                vec![
                    WebFormItem::Field(WebField::new(
                        "desc",
                        "Description",
                        WebFieldKind::Text,
                        json!("Standard scope policy"),
                    )),
                    WebFormItem::Field(
                        WebField::new("tags", "Policy Tags", WebFieldKind::Json, json!([]))
                            .with_widget(WebWidget::TagChips),
                    ),
                ],
            )),
            WebFormItem::Panel(WebPanel::new(
                "Rules & Validity Window",
                vec![
                    WebFormItem::Field(
                        WebField::new("rules", "Rules (JSON)", WebFieldKind::Json, json!([]))
                            .with_widget(WebWidget::Textarea),
                    ),
                    WebFormItem::Field(
                        WebField::new("eff", "Effective At", WebFieldKind::Number, json!(0))
                            .with_widget(WebWidget::Datetime),
                    ),
                    WebFormItem::Field(
                        WebField::new(
                            "exp",
                            "Expires At",
                            WebFieldKind::Number,
                            json!(1_800_000_000_000u64),
                        )
                        .with_widget(WebWidget::Datetime),
                    ),
                    WebFormItem::Field(
                        WebField::new("issued", "Issued At", WebFieldKind::Number, json!(0))
                            .with_widget(WebWidget::Datetime)
                            .read_only(true),
                    ),
                ],
            )),
        ]
    }

    fn to_web(&self) -> Result<Value> {
        Ok(serde_json::to_value(self)?)
    }
}
impl FromWeb for RtPolicySet {
    fn from_web(val: &Value) -> Result<Self> {
        Ok(serde_json::from_value(val.clone())?)
    }
}

impl ToWeb for RtKeyGrant {
    fn web_form() -> Vec<WebFormItem> {
        vec![
            WebFormItem::Panel(WebPanel::new(
                "Target Keys & Groups",
                vec![
                    WebFormItem::Field(
                        WebField::new("groups", "Groups", WebFieldKind::Json, json!(["author"]))
                            .with_widget(WebWidget::TagChips),
                    ),
                    WebFormItem::Field(
                        WebField::new(
                            "keys",
                            "Keys (comma-separated base64url)",
                            WebFieldKind::PubkeyList,
                            json!([]),
                        )
                        .with_widget(WebWidget::Textarea),
                    ),
                ],
            )),
            WebFormItem::Panel(
                WebPanel::new(
                    "Grant Lifetime",
                    vec![
                        WebFormItem::Field(
                            WebField::new("eff", "Effective At", WebFieldKind::Number, json!(0))
                                .with_widget(WebWidget::Datetime),
                        ),
                        WebFormItem::Field(
                            WebField::new(
                                "exp",
                                "Expires At",
                                WebFieldKind::Number,
                                json!(1_800_000_000_000u64),
                            )
                            .with_widget(WebWidget::Datetime)
                            .with_tone(WebTone::Warn),
                        ),
                    ],
                )
                .with_tone(WebTone::Normal),
            ),
        ]
    }

    fn to_web(&self) -> Result<Value> {
        Ok(json!({
            "groups": self.groups,
            "keys": pubkeys_to_web(&self.keys),
            "eff": self.eff,
            "exp": self.exp,
        }))
    }
}
impl FromWeb for RtKeyGrant {
    fn from_web(val: &Value) -> Result<Self> {
        Ok(Self {
            groups: serde_json::from_value(val.get("groups").cloned().unwrap_or(json!([])))?,
            keys: pubkeys_from_web(val, "keys")?,
            eff: val.get("eff").and_then(|v| v.as_u64()).unwrap_or(0),
            exp: val.get("exp").and_then(|v| v.as_u64()).unwrap_or(0),
        })
    }
}

impl ToWeb for RtKeyRevoke {
    fn web_form() -> Vec<WebFormItem> {
        vec![WebFormItem::Panel(
            WebPanel::new(
                "Revoke Access",
                vec![
                    WebFormItem::Field(
                        WebField::new("groups", "Groups", WebFieldKind::Json, json!(["author"]))
                            .with_widget(WebWidget::TagChips)
                            .with_tone(WebTone::Critical),
                    ),
                    WebFormItem::Field(
                        WebField::new(
                            "keys",
                            "Keys to Revoke",
                            WebFieldKind::PubkeyList,
                            json!([]),
                        )
                        .with_widget(WebWidget::Textarea)
                        .with_tone(WebTone::Critical),
                    ),
                ],
            )
            .with_tone(WebTone::Critical),
        )]
    }

    fn to_web(&self) -> Result<Value> {
        Ok(json!({
            "groups": self.groups,
            "keys": pubkeys_to_web(&self.keys),
        }))
    }
}
impl FromWeb for RtKeyRevoke {
    fn from_web(val: &Value) -> Result<Self> {
        Ok(Self {
            groups: serde_json::from_value(val.get("groups").cloned().unwrap_or(json!([])))?,
            keys: pubkeys_from_web(val, "keys")?,
        })
    }
}

impl ToWeb for RtAliasSet {
    fn web_form() -> Vec<WebFormItem> {
        vec![
            WebFormItem::Field(WebField::new(
                "label",
                "Alias Label",
                WebFieldKind::Text,
                json!(""),
            )),
            WebFormItem::Field(
                WebField::new("address", "Target Address", WebFieldKind::Pubkey, json!(""))
                    .with_widget(WebWidget::KeyPicker),
            ),
        ]
    }

    fn to_web(&self) -> Result<Value> {
        Ok(json!({
            "label": self.label,
            "address": URL_SAFE_NO_PAD.encode(self.address),
        }))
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
        Ok(Self {
            label,
            address: b64_to_32(addr_str)?,
        })
    }
}

impl ToWeb for RtUsherAssign {
    fn web_form() -> Vec<WebFormItem> {
        let role_opts = vec![
            ("actor".into(), "Actor".into()),
            ("quorum".into(), "Quorum".into()),
            ("observer".into(), "Observer".into()),
            ("mirror".into(), "Mirror".into()),
            ("cache".into(), "Cache".into()),
        ];
        vec![
            WebFormItem::Field(
                WebField::new(
                    "roles",
                    "Usher Roles",
                    WebFieldKind::Json,
                    json!(["quorum"]),
                )
                .with_widget(WebWidget::MultiSelect { options: role_opts }),
            ),
            WebFormItem::Field(WebField::new(
                "keys",
                "Usher Keys",
                WebFieldKind::PubkeyList,
                json!([]),
            )),
            WebFormItem::Field(
                WebField::new("eff", "Effective At", WebFieldKind::Number, json!(0))
                    .with_widget(WebWidget::Datetime),
            ),
            WebFormItem::Field(
                WebField::new(
                    "exp",
                    "Expires At",
                    WebFieldKind::Number,
                    json!(1_800_000_000_000u64),
                )
                .with_widget(WebWidget::Datetime),
            ),
        ]
    }

    fn to_web(&self) -> Result<Value> {
        let roles = self
            .roles
            .iter()
            .map(|r| r.to_str())
            .collect::<Result<Vec<_>>>()?;
        Ok(
            json!({ "roles": roles, "keys": pubkeys_to_web(&self.keys), "eff": self.eff, "exp": self.exp }),
        )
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
            eff: val.get("eff").and_then(|v| v.as_u64()).unwrap_or(0),
            exp: val.get("exp").and_then(|v| v.as_u64()).unwrap_or(0),
        })
    }
}

impl ToWeb for RtUsherDismiss {
    fn to_web(&self) -> Result<Value> {
        let roles = self
            .roles
            .iter()
            .map(|r| r.to_str())
            .collect::<Result<Vec<_>>>()?;
        Ok(json!({ "roles": roles, "keys": pubkeys_to_web(&self.keys) }))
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
    fn web_form() -> Vec<WebFormItem> {
        vec![WebFormItem::Field(WebField::new(
            "desc",
            "Scope Description",
            WebFieldKind::Text,
            json!("Genesis"),
        ))]
    }
    fn to_web(&self) -> Result<Value> {
        Ok(serde_json::to_value(self)?)
    }
}
impl FromWeb for RtScopeGenesis {
    fn from_web(val: &Value) -> Result<Self> {
        Ok(serde_json::from_value(val.clone())?)
    }
}

impl ToWeb for RtScopeCreate {
    fn to_web(&self) -> Result<Value> {
        Ok(
            json!({ "scope": self.scope, "creator": URL_SAFE_NO_PAD.encode(self.creator.as_bytes()), "ushers": pubkeys_to_web(&self.ushers) }),
        )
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
            creator: b64_to_pubkey(
                val.get("creator")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| anyhow!("Missing 'creator'"))?,
            )?,
            ushers: pubkeys_from_web(val, "ushers")?,
        })
    }
}

impl ToWeb for RtScopeRequest {
    fn web_form() -> Vec<WebFormItem> {
        vec![
            WebFormItem::Field(WebField::new(
                "scope",
                "Subscope Name",
                WebFieldKind::Text,
                json!(""),
            )),
            WebFormItem::Field(
                WebField::new("token", "Auth Token", WebFieldKind::Binary, json!(""))
                    .with_widget(WebWidget::FileBase64),
            ),
            WebFormItem::Field(WebField::new(
                "ushers",
                "Ushers",
                WebFieldKind::PubkeyList,
                json!([]),
            )),
        ]
    }
    fn to_web(&self) -> Result<Value> {
        Ok(
            json!({ "scope": self.scope, "token": URL_SAFE_NO_PAD.encode(&self.token), "ushers": pubkeys_to_web(&self.ushers) }),
        )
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
            ushers: pubkeys_from_web(val, "ushers")?,
        })
    }
}

impl ToWeb for RtScopeEnd {
    fn web_form() -> Vec<WebFormItem> {
        vec![WebFormItem::Panel(
            WebPanel::new(
                "Tombstone Scope (Irreversible)",
                vec![
                    WebFormItem::Field(
                        WebField::new("by", "Authorizing Key", WebFieldKind::Pubkey, json!(""))
                            .with_widget(WebWidget::KeyPicker)
                            .with_tone(WebTone::Critical),
                    ),
                    WebFormItem::Field(
                        WebField::new("reason", "Reason", WebFieldKind::Text, json!(""))
                            .with_tone(WebTone::Critical),
                    ),
                    WebFormItem::Field(
                        WebField::new(
                            "yes_im_sure",
                            "Confirm Tombstone",
                            WebFieldKind::Boolean,
                            json!(false),
                        )
                        .with_widget(WebWidget::Toggle)
                        .with_tone(WebTone::Critical),
                    ),
                ],
            )
            .with_tone(WebTone::Critical),
        )]
    }
    fn to_web(&self) -> Result<Value> {
        Ok(
            json!({ "by": URL_SAFE_NO_PAD.encode(self.by.as_bytes()), "reason": self.reason, "yes_im_sure": self.yes_im_sure }),
        )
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
    fn to_web(&self) -> Result<Value> {
        Ok(json!({ "subscope": self.subscope, "ushers": pubkeys_to_web(&self.ushers) }))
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
            ushers: pubkeys_from_web(val, "ushers")?,
        })
    }
}
