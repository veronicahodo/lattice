use std::sync::Arc;

use anyhow::{Result, anyhow};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use rhex::{
    data::RhexData,
    rt_structs::{
        alias::RtAliasSet,
        data::RtRecordData,
        identity::{RtIdentityProjection, RtIdentitySelf},
        image::RtRecordImage,
        key::{RtKeyGrant, RtKeyRevoke},
        lattice::{RtLatticeGenesis, RtLatticeManifesto},
        policy::{RtPolicySet, Rule},
        request::{RtRequestBlob, RtRequestRhex},
        scope::{RtChainMerge, RtScopeCreate, RtScopeEnd, RtScopeGenesis, RtScopeRequest, RtScopeRevoke, RtScopeUpdate},
        swarm::{ShareAllocation, StorageMedium, StorageShareConfig, SwarmBootstrapConfig},
        usher::{RtUsherAssign, RtUsherDismiss, RtUsherMirror, UsherRole},
        video::RtRecordVideo,
    },
};
use serde_json::{Value, json};

use crate::web::{
    CborCodec, FromWeb, JsonCodec, ToWeb, WebCodecRegistry, WebField, WebFieldKind, WebFormItem,
    WebPanel, WebRecordCodec, WebTone, WebWidget, WebWidth, b64_to_32, b64_to_pubkey,
    endpoints_from_web, endpoints_to_web, pq_grant_keys_from_web, pq_keys_from_web,
    pubkeys_from_web, pubkeys_to_web, sigils_from_web, sigils_to_web,
};

impl WebCodecRegistry {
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
                    json!(rhex::signature::format_sigil(&self.creator)),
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
            creator: rhex::signature::parse_sigil_id(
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

impl ToWeb for SwarmBootstrapConfig {
    fn to_web_form(&self) -> Vec<WebFormItem> {
        let (medium, mode, amount) = match &self.storage_share {
            Some(s) => match s.allocation {
                ShareAllocation::FixedBytes { bytes } => (
                    if s.medium == StorageMedium::Ram { "ram" } else { "disk" },
                    "fixed_bytes",
                    bytes as f64,
                ),
                ShareAllocation::Percent { percent } => (
                    if s.medium == StorageMedium::Ram { "ram" } else { "disk" },
                    "percent",
                    percent as f64,
                ),
            },
            None => ("disk", "percent", 10.0),
        };
        vec![WebFormItem::Panel(
            WebPanel::new(
                "Swarm Bootstrap Config",
                vec![
                    WebFormItem::Field(
                        WebField::new("swarm_scope", "Swarm Scope", WebFieldKind::Text, json!(self.swarm_scope))
                            .with_width(WebWidth::Half),
                    ),
                    WebFormItem::Field(
                        WebField::new("role", "Node Role", WebFieldKind::Text, json!(self.role.clone().unwrap_or_else(|| "usher".to_string())))
                            .with_width(WebWidth::Half),
                    ),
                    WebFormItem::Field(
                        WebField::new("medium", "Storage Medium", WebFieldKind::Text, json!(medium))
                            .with_widget(WebWidget::Select {
                                options: vec![
                                    ("disk".to_string(), "Mass Storage (Disk)".to_string()),
                                    ("ram".to_string(), "RAM (Diskless)".to_string()),
                                ],
                            })
                            .with_width(WebWidth::Quarter),
                    ),
                    WebFormItem::Field(
                        WebField::new("alloc_mode", "Allocation Mode", WebFieldKind::Text, json!(mode))
                            .with_widget(WebWidget::Select {
                                options: vec![
                                    ("percent".to_string(), "Percentage (%)".to_string()),
                                    ("fixed_bytes".to_string(), "Fixed Bytes".to_string()),
                                ],
                            })
                            .with_width(WebWidth::Quarter),
                    ),
                    WebFormItem::Field(
                        WebField::new("amount", "Share Amount", WebFieldKind::Number, json!(amount))
                            .with_width(WebWidth::Half),
                    ),
                    WebFormItem::Field(
                        WebField::new("linked_scopes", "Linked Scopes", WebFieldKind::Json, json!(self.linked_scopes))
                            .with_widget(WebWidget::TagChips)
                            .with_width(WebWidth::Full),
                    ),
                ],
            )
            .with_icon("server"),
        )]
    }

    fn empty_web_form() -> Vec<WebFormItem> {
        SwarmBootstrapConfig {
            swarm_scope: "swarm.control".to_string(),
            linked_scopes: vec![],
            gossip_peers: vec![],
            storage_share: Some(StorageShareConfig::default()),
            role: Some("usher".to_string()),
            labels: vec![],
            poll_interval_ms: Some(15_000),
        }
        .to_web_form()
    }
}

impl FromWeb for SwarmBootstrapConfig {
    fn from_web(val: &Value) -> Result<Self> {
        if val.get("storage_share").is_some() {
            return Ok(serde_json::from_value(val.clone())?);
        }
        let medium = match val.get("medium").and_then(|v| v.as_str()).unwrap_or("disk") {
            "ram" => StorageMedium::Ram,
            _ => StorageMedium::Disk,
        };
        let amount = val.get("amount").and_then(|v| v.as_f64()).unwrap_or(10.0);
        let allocation = match val.get("alloc_mode").and_then(|v| v.as_str()).unwrap_or("percent") {
            "fixed_bytes" => ShareAllocation::FixedBytes {
                bytes: amount.max(0.0) as u64,
            },
            _ => ShareAllocation::Percent {
                percent: amount.clamp(0.0, 100.0) as f32,
            },
        };
        Ok(Self {
            swarm_scope: val
                .get("swarm_scope")
                .and_then(|v| v.as_str())
                .unwrap_or("swarm.control")
                .to_string(),
            linked_scopes: val
                .get("linked_scopes")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default(),
            gossip_peers: val
                .get("gossip_peers")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default(),
            storage_share: Some(StorageShareConfig { medium, allocation }),
            role: val
                .get("role")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            labels: val
                .get("labels")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default(),
            poll_interval_ms: val.get("poll_interval_ms").and_then(|v| v.as_u64()),
        })
    }
}


impl ToWeb for RtRecordImage {
    fn to_web_form(&self) -> Vec<WebFormItem> {
        let src = self.display_src();
        let label = if self.title.trim().is_empty() {
            "Image"
        } else {
            self.title.trim()
        };
        let mut entries = vec![
            WebFormItem::Field(
                WebField::new("title", "Title", WebFieldKind::Text, json!(self.title))
                    .with_width(WebWidth::Half),
            ),
            WebFormItem::Field(
                WebField::new("mime", "MIME Type", WebFieldKind::Text, json!(self.mime))
                    .with_width(WebWidth::Half),
            ),
            WebFormItem::Field(
                WebField::new(
                    "image",
                    label,
                    WebFieldKind::Text,
                    if src.is_empty() {
                        json!([])
                    } else {
                        json!([src])
                    },
                )
                .with_widget(WebWidget::ImageGallery {
                    single: Some(true),
                    blob_prefix: None,
                })
                .with_width(WebWidth::Full)
                .read_only(true),
            ),
        ];
        if !self.caption.trim().is_empty() {
            entries.push(WebFormItem::Field(
                WebField::new("caption", "Caption", WebFieldKind::Text, json!(self.caption))
                    .with_width(WebWidth::Full),
            ));
        }
        vec![WebFormItem::Panel(
            WebPanel::new("Image Record", entries).with_icon("image"),
        )]
    }

    fn empty_web_form() -> Vec<WebFormItem> {
        vec![WebFormItem::Panel(
            WebPanel::new(
                "Image Record",
                vec![
                    WebFormItem::Field(
                        WebField::new("title", "Title", WebFieldKind::Text, json!(""))
                            .with_width(WebWidth::Half),
                    ),
                    WebFormItem::Field(
                        WebField::new("mime", "MIME Type", WebFieldKind::Text, json!("image/png"))
                            .with_width(WebWidth::Half),
                    ),
                    WebFormItem::Field(
                        WebField::new(
                            "data",
                            "Image File (or URL / Blob Ticket)",
                            WebFieldKind::Binary,
                            json!(""),
                        )
                        .with_widget(WebWidget::FileBase64)
                        .with_width(WebWidth::Full),
                    ),
                    WebFormItem::Field(
                        WebField::new("caption", "Caption", WebFieldKind::Text, json!(""))
                            .with_width(WebWidth::Full),
                    ),
                ],
            )
            .with_icon("image"),
        )]
    }
}

impl FromWeb for RtRecordImage {
    fn from_web(val: &Value) -> Result<Self> {
        let data = val
            .get("data")
            .or_else(|| val.get("image"))
            .or_else(|| val.get("url"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .unwrap_or("")
            .to_string();
        if data.is_empty() {
            return Err(anyhow!("Missing image 'data'"));
        }
        Ok(Self {
            title: val
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string(),
            mime: val
                .get("mime")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("image/png")
                .to_string(),
            caption: val
                .get("caption")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string(),
            data,
        })
    }
}

#[derive(Default)]
pub struct ImageRecordCodec;

impl WebRecordCodec for ImageRecordCodec {
    fn decode_to_web(&self, raw_rhex_data: &[u8]) -> Result<Vec<WebFormItem>> {
        let rd: RhexData = cbor2::from_slice(raw_rhex_data)?;
        let item = match rd {
            RhexData::Binary(bytes) => cbor2::from_slice::<RtRecordImage>(&bytes)?,
            RhexData::Json(bytes) => serde_json::from_slice::<RtRecordImage>(&bytes)?,
            RhexData::BlobRef { hash, mime, .. } => RtRecordImage {
                title: String::new(),
                mime: if mime.is_empty() { "image/png".to_string() } else { mime },
                caption: String::new(),
                data: URL_SAFE_NO_PAD.encode(hash),
            },
            _ => return Err(anyhow!("Unsupported RhexData variant for record:image")),
        };
        Ok(item.to_web_form())
    }

    fn encode_from_web(&self, val: &Value) -> Result<RhexData> {
        let item = RtRecordImage::from_web(val)?;
        Ok(RhexData::Binary(cbor2::to_canonical_vec(&item)?))
    }

    fn web_form(&self) -> Vec<WebFormItem> {
        RtRecordImage::empty_web_form()
    }
}

impl ToWeb for RtRecordVideo {
    fn to_web_form(&self) -> Vec<WebFormItem> {
        let src = self.display_src();
        let label = if self.title.trim().is_empty() {
            "Video"
        } else {
            self.title.trim()
        };
        let mut entries = vec![
            WebFormItem::Field(
                WebField::new("title", "Title", WebFieldKind::Text, json!(self.title))
                    .with_width(WebWidth::Half),
            ),
            WebFormItem::Field(
                WebField::new("mime", "MIME Type", WebFieldKind::Text, json!(self.mime))
                    .with_width(WebWidth::Half),
            ),
            WebFormItem::Field(
                WebField::new(
                    "video",
                    label,
                    WebFieldKind::Text,
                    if src.is_empty() { json!("") } else { json!(src) },
                )
                .with_widget(WebWidget::VideoPlayer { blob_prefix: None })
                .with_width(WebWidth::Full)
                .read_only(true),
            ),
        ];
        if !self.caption.trim().is_empty() {
            entries.push(WebFormItem::Field(
                WebField::new("caption", "Caption", WebFieldKind::Text, json!(self.caption))
                    .with_width(WebWidth::Full),
            ));
        }
        vec![WebFormItem::Panel(
            WebPanel::new("Video Record", entries).with_icon("video"),
        )]
    }

    fn empty_web_form() -> Vec<WebFormItem> {
        vec![WebFormItem::Panel(
            WebPanel::new(
                "Video Record",
                vec![
                    WebFormItem::Field(
                        WebField::new("title", "Title", WebFieldKind::Text, json!(""))
                            .with_width(WebWidth::Half),
                    ),
                    WebFormItem::Field(
                        WebField::new("mime", "MIME Type", WebFieldKind::Text, json!("video/mp4"))
                            .with_width(WebWidth::Half),
                    ),
                    WebFormItem::Field(
                        WebField::new(
                            "data",
                            "Video File (streams via /blob) or Blob Hash",
                            WebFieldKind::Binary,
                            json!(""),
                        )
                        .with_widget(WebWidget::FileBase64)
                        .with_width(WebWidth::Full),
                    ),
                    WebFormItem::Field(
                        WebField::new("caption", "Caption", WebFieldKind::Text, json!(""))
                            .with_width(WebWidth::Full),
                    ),
                ],
            )
            .with_icon("video"),
        )]
    }
}

impl FromWeb for RtRecordVideo {
    fn from_web(val: &Value) -> Result<Self> {
        let data = val
            .get("data")
            .or_else(|| val.get("video"))
            .or_else(|| val.get("url"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .unwrap_or("")
            .to_string();
        if data.is_empty() {
            return Err(anyhow!("Missing video 'data'"));
        }
        Ok(Self {
            title: val
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string(),
            mime: val
                .get("mime")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("video/mp4")
                .to_string(),
            size: val.get("size").and_then(|v| v.as_u64()).unwrap_or(0),
            caption: val
                .get("caption")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string(),
            data,
        })
    }
}

#[derive(Default)]
pub struct VideoRecordCodec;

impl WebRecordCodec for VideoRecordCodec {
    fn decode_to_web(&self, raw_rhex_data: &[u8]) -> Result<Vec<WebFormItem>> {
        let rd: RhexData = cbor2::from_slice(raw_rhex_data)?;
        let item = match rd {
            RhexData::Binary(bytes) => cbor2::from_slice::<RtRecordVideo>(&bytes)?,
            RhexData::Json(bytes) => serde_json::from_slice::<RtRecordVideo>(&bytes)?,
            RhexData::BlobRef { hash, size, mime } => RtRecordVideo {
                title: String::new(),
                mime: if mime.is_empty() {
                    "video/mp4".to_string()
                } else {
                    mime
                },
                size,
                caption: String::new(),
                data: URL_SAFE_NO_PAD.encode(hash),
            },
            _ => return Err(anyhow!("Unsupported RhexData variant for record:video")),
        };
        Ok(item.to_web_form())
    }

    fn encode_from_web(&self, val: &Value) -> Result<RhexData> {
        let item = RtRecordVideo::from_web(val)?;
        Ok(RhexData::Binary(cbor2::to_canonical_vec(&item)?))
    }

    fn web_form(&self) -> Vec<WebFormItem> {
        RtRecordVideo::empty_web_form()
    }
}

impl ToWeb for RtRecordData {
    fn to_web_form(&self) -> Vec<WebFormItem> {
        match self {
            Self::Plain {
                content_type,
                payload,
            } => vec![WebFormItem::Panel(
                WebPanel::new(
                    "Record Data (Plaintext)",
                    vec![
                        WebFormItem::Field(
                            WebField::new(
                                "content_type",
                                "Content Type",
                                WebFieldKind::Text,
                                json!(content_type),
                            )
                            .with_width(WebWidth::Half)
                            .read_only(true),
                        ),
                        WebFormItem::Field(
                            WebField::new("encrypted", "Encrypted", WebFieldKind::Boolean, json!(false))
                                .with_widget(WebWidget::Toggle)
                                .with_width(WebWidth::Half)
                                .read_only(true),
                        ),
                        WebFormItem::Field(
                            WebField::new("payload", "Payload (JSON)", WebFieldKind::Json, payload.clone())
                                .with_width(WebWidth::Full),
                        ),
                    ],
                )
                .with_icon("file_text"),
            )],
            Self::Encrypted { envelope } => vec![WebFormItem::Panel(
                WebPanel::new(
                    "Record Data (Encrypted)",
                    vec![
                        WebFormItem::Field(
                            WebField::new("algo", "Algorithm", WebFieldKind::Text, json!(envelope.algo))
                                .with_width(WebWidth::Half)
                                .read_only(true),
                        ),
                        WebFormItem::Field(
                            WebField::new("key_id", "Key ID", WebFieldKind::Pubkey, json!(envelope.key_id))
                                .with_widget(WebWidget::KeyPicker)
                                .with_width(WebWidth::Half)
                                .read_only(true),
                        ),
                        WebFormItem::Field(
                            WebField::new("scope", "Bound Scope", WebFieldKind::Text, json!(envelope.scope))
                                .with_width(WebWidth::Half)
                                .read_only(true),
                        ),
                        WebFormItem::Field(
                            WebField::new(
                                "ciphertext_b64",
                                "Ciphertext (base64url)",
                                WebFieldKind::Text,
                                json!(URL_SAFE_NO_PAD.encode(&envelope.ciphertext)),
                            )
                            .with_widget(WebWidget::Textarea)
                            .with_width(WebWidth::Full)
                            .read_only(true),
                        ),
                    ],
                )
                .with_icon("lock")
                .with_tone(WebTone::Warn),
            )],
        }
    }

    fn empty_web_form() -> Vec<WebFormItem> {
        vec![WebFormItem::Panel(
            WebPanel::new(
                "Record Data",
                vec![
                    WebFormItem::Field(
                        WebField::new(
                            "content_type",
                            "Content Type",
                            WebFieldKind::Text,
                            json!("application/json"),
                        )
                        .with_width(WebWidth::Half),
                    ),
                    WebFormItem::Field(
                        WebField::new("encrypt", "Encrypt with Scope Key", WebFieldKind::Boolean, json!(true))
                            .with_widget(WebWidget::Toggle)
                            .with_width(WebWidth::Half),
                    ),
                    WebFormItem::Field(
                        WebField::new("payload", "Payload (JSON)", WebFieldKind::Json, json!({}))
                            .with_width(WebWidth::Full),
                    ),
                ],
            )
            .with_icon("lock"),
        )]
    }
}

impl FromWeb for RtRecordData {
    fn from_web(val: &Value) -> Result<Self> {
        if val.get("mode").is_some() {
            return Ok(serde_json::from_value(val.clone())?);
        }
        let content_type = val
            .get("content_type")
            .and_then(|v| v.as_str())
            .unwrap_or("application/json")
            .to_string();
        let payload = val.get("payload").cloned().unwrap_or_else(|| json!({}));
        Ok(Self::Plain {
            content_type,
            payload,
        })
    }
}
