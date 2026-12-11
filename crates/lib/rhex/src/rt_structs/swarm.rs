use anyhow::Result;
use serde::{Deserialize, Serialize};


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
    pub claimed_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NodeScopeRole {
    pub scope: String,
    pub role: String,
}

/// Authenticated off-chain runtime status returned by `query:node_status` -> `response:node_status`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct NodeStatusReport {
    pub sigil: String,
    pub node_id: String,
    pub medium: StorageMedium,
    pub diskless: bool,
    pub allocation: ShareAllocation,
    pub shared_quota_bytes: u64,
    pub used_bytes: u64,
    #[serde(default)]
    pub scopes: Vec<NodeScopeRole>,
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

/// Parses `[lattice://][<sigil>:]<scope>[/<id>][::var]`, normalizing scheme, sigil, scope,
/// `@alias`, and hex IDs to lowercase while preserving `base64:` payload case.
/// Rejects legacy `rhex://` URIs.
pub fn parse_lattice_uri(uri: &str) -> Result<ParsedLatticeUri> {
    let trimmed = uri.trim();
    if trimmed.is_empty() {
        anyhow::bail!("Empty Lattice URI");
    }
    if trimmed.get(..7).is_some_and(|p| p.eq_ignore_ascii_case("rhex://")) {
        anyhow::bail!("Invalid Lattice URI '{uri}': 'rhex://' is no longer valid; use 'lattice://' or omit the scheme");
    }
    let rest = if trimmed.get(..10).is_some_and(|p| p.eq_ignore_ascii_case("lattice://")) {
        &trimmed[10..]
    } else if trimmed.contains("://") {
        anyhow::bail!("Invalid Lattice URI '{uri}'; expected [lattice://][<sigil>:]<scope>[/<id>]");
    } else {
        trimmed
    };

    // Strip optional `::var.name` suffix before parsing scope/id
    let without_var = match rest.split_once("::") {
        Some((before, _var)) => before,
        None => rest,
    };

    let (head, raw_id) = match without_var.split_once('/') {
        Some((h, id_part)) => {
            let clean_id = id_part.trim();
            (h, if clean_id.is_empty() { None } else { Some(clean_id) })
        }
        None => (without_var, None),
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
