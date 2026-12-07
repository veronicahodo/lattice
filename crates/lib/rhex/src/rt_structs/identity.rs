use anyhow::Result;
use serde::{Deserialize, Serialize};

/// # RtIdentitySelf (`identity:self`)
///
/// Anchors a key's `SigilID` and profile metadata under `lattice://self.<sigil_id>/`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RtIdentitySelf {
    #[serde(default)]
    pub sigil_id: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub bio: String,
}

impl RtIdentitySelf {
    pub fn to_vec(&self) -> Result<Vec<u8>> {
        Ok(cbor2::to_canonical_vec(self)?)
    }

    pub fn from_slice(slice: &[u8]) -> Result<Self> {
        Ok(cbor2::from_slice(slice)?)
    }
}

/// # RtIdentityProjection (`identity:projection`)
///
/// Selective-disclosure claim projecting an attested fact from a `self.<sigil_id>`
/// scope into a target scope without exposing the full personal chain.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RtIdentityProjection {
    #[serde(default)]
    pub target_scope: String,
    #[serde(default)]
    pub claim: String,
    #[serde(default)]
    pub proof_hash: Option<[u8; 32]>,
}

impl RtIdentityProjection {
    pub fn to_vec(&self) -> Result<Vec<u8>> {
        Ok(cbor2::to_canonical_vec(self)?)
    }

    pub fn from_slice(slice: &[u8]) -> Result<Self> {
        Ok(cbor2::from_slice(slice)?)
    }
}
