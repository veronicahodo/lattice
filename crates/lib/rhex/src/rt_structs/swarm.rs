use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::web::{
    FromWeb, ToWeb, WebField, WebFieldKind, WebFormItem, WebPanel, WebWidget, WebWidth,
};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum StorageMedium {
    Disk,
    Ram,
}

impl Default for StorageMedium {
    fn default() -> Self {
        Self::Disk
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum ShareAllocation {
    FixedBytes { bytes: u64 },
    Percent { percent: f32 },
}

impl Default for ShareAllocation {
    fn default() -> Self {
        Self::Percent { percent: 10.0 }
    }
}

/// Per-node mass storage or RAM sharing configuration (for diskless devices).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StorageShareConfig {
    pub medium: StorageMedium,
    pub allocation: ShareAllocation,
}

impl Default for StorageShareConfig {
    fn default() -> Self {
        Self {
            medium: StorageMedium::Disk,
            allocation: ShareAllocation::Percent { percent: 10.0 },
        }
    }
}

impl StorageShareConfig {
    /// Computes the byte quota given the host's `total_bytes` and `available_bytes`.
    pub fn resolve_quota_bytes(&self, total_bytes: u64, available_bytes: u64) -> u64 {
        match self.allocation {
            ShareAllocation::FixedBytes { bytes } => bytes.min(available_bytes),
            ShareAllocation::Percent { percent } => {
                let clamped = percent.clamp(0.0, 100.0) as f64;
                let target = ((total_bytes as f64) * (clamped / 100.0)).round() as u64;
                target.min(available_bytes)
            }
        }
    }
}

/// Trusted node configuration pulled from a bootstrap scope (typically encrypted as `record:data`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SwarmBootstrapConfig {
    pub swarm_scope: String,
    #[serde(default)]
    pub linked_scopes: Vec<String>,
    #[serde(default)]
    pub gossip_peers: Vec<String>,
    #[serde(default)]
    pub storage_share: Option<StorageShareConfig>,
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub labels: Vec<String>,
    #[serde(default)]
    pub poll_interval_ms: Option<u64>,
}

/// Live telemetry & storage/RAM sharing status reported by a swarm node.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SwarmNodeStatus {
    pub node_id: String,
    pub sigil: String,
    pub role: String,
    pub medium: StorageMedium,
    pub diskless: bool,
    pub allocation: ShareAllocation,
    pub total_bytes: u64,
    pub available_bytes: u64,
    pub shared_quota_bytes: u64,
    pub used_bytes: u64,
    pub bootstrap_scope: Option<String>,
    pub scopes: Vec<String>,
    pub updated_at: u64,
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

/// Peer entry tracked by an approving usher in the swarm.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SwarmPeerEntry {
    pub status: SwarmNodeStatus,
    pub approved: bool,
    pub first_seen: u64,
    pub last_seen: u64,
}

/// Response returned by an usher to a joining node's `request:swarm_join`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SwarmJoinResponse {
    pub approved: bool,
    pub usher_sigil: String,
    pub bootstrap_scope: Option<String>,
    pub message: String,
}

/// Encrypted one-time invite payload stored as a `record:data` R⬢ in the `swarm` scope.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SwarmInvitePayload {
    pub invite_id_hex: String,
    pub swarm_scope: String,
    #[serde(default)]
    pub linked_scopes: Vec<String>,
    #[serde(default)]
    pub gossip_peers: Vec<String>,
    #[serde(default)]
    pub role: String,
    pub issued_at_ms: u64,
    pub expires_at_ms: u64,
}

/// Signed join claim posted by a joining node to the `swarm` scope after decrypting an invite.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SwarmJoinClaim {
    pub kind: String, // "swarm:join_claim"
    pub node_id: String,
    pub sigil: String,
    pub pq_pk_b64: String,
    pub invite_id_hex: String,
    #[serde(default)]
    pub invite_secret_b64: String,
    pub proof_hex: String,
    pub medium: StorageMedium,
    pub allocation: ShareAllocation,
    pub claimed_at_ms: u64,
}

pub fn compute_invite_id(invite_secret: &[u8; 32]) -> [u8; 32] {
    *blake3::hash(invite_secret).as_bytes()
}

pub fn compute_join_proof(invite_secret: &[u8; 32], node_id_b64: &str) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"LATTICE_SWARM_JOIN_V1");
    hasher.update(invite_secret);
    hasher.update(node_id_b64.as_bytes());
    *hasher.finalize().as_bytes()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedLatticeUri {
    pub sigil: Option<[u8; 10]>,
    pub scope: String,
    pub id: Option<String>,
}

pub fn format_lattice_uri(sigil: Option<&[u8; 10]>, scope: &str, id: Option<&str>) -> String {
    let sc = if scope.is_empty() { "-root-" } else { scope }.to_ascii_lowercase();
    let authority = match sigil {
        Some(s) => format!("{}:", crate::signature::format_sigil(s).to_ascii_lowercase()),
        None => String::new(),
    };
    match id {
        Some(raw_id) if !raw_id.is_empty() => {
            let norm_id = if raw_id.starts_with("base64:") {
                raw_id.to_string()
            } else {
                raw_id.to_ascii_lowercase()
            };
            format!("lattice://{authority}{sc}/{norm_id}")
        }
        _ => format!("lattice://{authority}{sc}/"),
    }
}

/// Parses `lattice://[<sigil>:]<scope>/[<id>]`, normalizing scheme, sigil, scope,
/// `@alias`, and hex IDs to lowercase while preserving `base64:` payload case.
pub fn parse_lattice_uri(uri: &str) -> Result<ParsedLatticeUri> {
    let trimmed = uri.trim();
    let rest = if let Some(r) = trimmed.get(..10).filter(|p| p.eq_ignore_ascii_case("lattice://")) {
        let _ = r;
        &trimmed[10..]
    } else if trimmed.get(..7).is_some_and(|p| p.eq_ignore_ascii_case("rhex://")) {
        &trimmed[7..]
    } else {
        anyhow::bail!("Invalid Lattice URI '{uri}'; expected lattice://[<sigil>:]<scope>/[<id>]");
    };

    let (head, raw_id) = match rest.split_once('/') {
        Some((h, id_part)) => {
            let clean_id = id_part.trim();
            (h, if clean_id.is_empty() { None } else { Some(clean_id) })
        }
        None => (rest, None),
    };

    let (sigil, raw_scope) = match head.split_once(':') {
        Some((sig_str, sc_str)) => {
            let sig = crate::signature::parse_sigil_id(&sig_str.trim().to_ascii_uppercase())?;
            (Some(sig), sc_str)
        }
        None => (None, head),
    };

    let sc_lower = raw_scope.trim().to_ascii_lowercase();
    let scope = if sc_lower == "-root-" { String::new() } else { sc_lower };

    let id = raw_id.map(|raw| {
        if raw.get(..7).is_some_and(|p| p.eq_ignore_ascii_case("base64:")) {
            format!("base64:{}", &raw[7..])
        } else {
            raw.to_ascii_lowercase()
        }
    });

    Ok(ParsedLatticeUri { sigil, scope, id })
}
