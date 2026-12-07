use anyhow::Result;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use ed25519_dalek::Verifier;
use iroh::PublicKey;
use pqcrypto_falcon::falcon512;
use pqcrypto_traits::sign::{DetachedSignature as _, PublicKey as _};
use serde::{Deserialize, Serialize};

use crate::Rhex;

pub type SigilId = [u8; 10];

/// Formats a 10-byte `SigilId` as `💠XXXX-XXXX-XXXX-XXXX`.
pub fn format_sigil(sigil: &SigilId) -> String {
    format!("💠{}", key::Key::format_sigil_10(sigil))
}

/// Parses a `SigilId` from `💠XXXX-XXXX-XXXX-XXXX`, `XXXX-XXXX-XXXX-XXXX`,
/// 10-byte base64url, or 32-byte base64url public key (hashed via BLAKE3).
pub fn parse_sigil_id(raw: &str) -> Result<SigilId> {
    let s = raw.trim().trim_start_matches('💠').trim();
    let compact: String = s.chars().filter(|c| *c != '-').collect();
    if compact.len() == 16 {
        if let Some(decoded) = base32::decode(base32::Alphabet::Crockford, &compact.to_uppercase()) {
            if decoded.len() == 10 {
                let mut out = [0u8; 10];
                out.copy_from_slice(&decoded);
                return Ok(out);
            }
        }
    }
    let bytes = URL_SAFE_NO_PAD.decode(s)?;
    if bytes.len() == 10 {
        let mut out = [0u8; 10];
        out.copy_from_slice(&bytes);
        return Ok(out);
    }
    if bytes.len() == 32 {
        return Ok(sigil_bytes_for_pk(&bytes));
    }
    anyhow::bail!("Expected SigilID (💠XXXX-XXXX-XXXX-XXXX or 10-byte base64url)")
}

/// Computes the 10-byte (80-bit) binary SigilID for any public key (`BLAKE3(pk)[0..10]`).
pub fn sigil_bytes_for_pk(pk: &[u8]) -> [u8; 10] {
    let h = blake3::hash(pk);
    let mut out = [0u8; 10];
    out.copy_from_slice(&h.as_bytes()[0..10]);
    out
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RhexSigAlgo {
    Ed25519,
    Falcon512,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Hash, Eq, PartialOrd, Ord)]
pub struct AgileKey {
    pub algo: RhexSigAlgo,
    #[serde(with = "serde_bytes")]
    pub key_bytes: Vec<u8>,
}

impl AgileKey {
    /// Stores the compact 10-byte (80-bit) SigilID of an Ed25519 `pk` in `key_bytes`.
    pub fn from_ed25519_sigil(pk: &PublicKey) -> Self {
        Self {
            algo: RhexSigAlgo::Ed25519,
            key_bytes: sigil_bytes_for_pk(pk.as_bytes()).to_vec(),
        }
    }

    /// Stores the compact 10-byte (80-bit) SigilID of a Falcon-512 public key in `key_bytes`.
    pub fn from_falcon512_sigil(pq_pk: &[u8]) -> Self {
        Self {
            algo: RhexSigAlgo::Falcon512,
            key_bytes: sigil_bytes_for_pk(pq_pk).to_vec(),
        }
    }

    /// Stores the full Falcon-512 public key bytes inline (for genesis/ephemeral requests).
    pub fn from_falcon512_full(pq_pk: &[u8]) -> Self {
        Self {
            algo: RhexSigAlgo::Falcon512,
            key_bytes: pq_pk.to_vec(),
        }
    }

    /// Returns the 10-byte SigilID whether `key_bytes` stores a 10-byte SigilID
    /// or a full public key.
    pub fn sigil_id_bytes(&self) -> Option<[u8; 10]> {
        if self.key_bytes.len() == 10 {
            let mut out = [0u8; 10];
            out.copy_from_slice(&self.key_bytes);
            Some(out)
        } else if !self.key_bytes.is_empty() {
            Some(sigil_bytes_for_pk(&self.key_bytes))
        } else {
            None
        }
    }

    /// Returns `true` if `self` refers to `full_pk_bytes` (by 10-byte SigilID or exact full key).
    pub fn matches_bytes(&self, full_pk_bytes: &[u8]) -> bool {
        if self.key_bytes.len() == 10 {
            self.key_bytes.as_slice() == sigil_bytes_for_pk(full_pk_bytes).as_slice()
        } else if self.key_bytes.len() == full_pk_bytes.len() {
            self.key_bytes.as_slice() == full_pk_bytes
        } else {
            false
        }
    }

    /// Returns `true` if `self` refers to `pk` (either by 10-byte SigilID or 32-byte raw key).
    pub fn matches_pk(&self, pk: &PublicKey) -> bool {
        self.matches_bytes(pk.as_bytes())
    }

    pub fn try_to_publickey(&self) -> Result<PublicKey> {
        let array: [u8; 32] = self
            .key_bytes
            .as_slice()
            .try_into()
            .map_err(|_| anyhow::anyhow!("AgileKey key_bytes must be 32 bytes"))?;
        Ok(PublicKey::from_bytes(&array)?)
    }

    pub fn key_bytes_to_publickey(&self) -> PublicKey {
        self.try_to_publickey()
            .unwrap_or_else(|_| PublicKey::from_bytes(&[0u8; 32]).unwrap())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Hash, PartialOrd, Ord, Eq)]
pub struct RhexSignature {
    pub pk: AgileKey,
    #[serde(with = "serde_bytes")]
    pub sig: Vec<u8>,
    pub t: RhexSignatureType,
}

impl RhexSignature {
    /// Builds a `RhexSignature` from `Enclave::sign_agile` output using a compact 10-byte SigilID.
    pub fn from_agile_sigil(
        is_falcon512: bool,
        full_pk_bytes: &[u8],
        sig: Vec<u8>,
        t: RhexSignatureType,
    ) -> Self {
        let pk = if is_falcon512 {
            AgileKey::from_falcon512_sigil(full_pk_bytes)
        } else {
            AgileKey {
                algo: RhexSigAlgo::Ed25519,
                key_bytes: sigil_bytes_for_pk(full_pk_bytes).to_vec(),
            }
        };
        Self { pk, sig, t }
    }

    /// Builds a `RhexSignature` from `Enclave::sign_agile` output with the full public key inline
    /// (used for genesis and ephemeral requests before a Scope has registered the key).
    pub fn from_agile_inline(
        is_falcon512: bool,
        full_pk_bytes: Vec<u8>,
        sig: Vec<u8>,
        t: RhexSignatureType,
    ) -> Self {
        let algo = if is_falcon512 {
            RhexSigAlgo::Falcon512
        } else {
            RhexSigAlgo::Ed25519
        };
        Self {
            pk: AgileKey {
                algo,
                key_bytes: full_pk_bytes,
            },
            sig,
            t,
        }
    }

    pub fn print(&self) -> String {
        let algo_prefix = match self.pk.algo {
            RhexSigAlgo::Ed25519 => "ed25519",
            RhexSigAlgo::Falcon512 => "falcon512",
        };
        let pk = if self.pk.key_bytes.len() == 10 {
            format!("{}:sigil:{}", algo_prefix, hex::encode(&self.pk.key_bytes))
        } else {
            format!("{}:{}", algo_prefix, URL_SAFE_NO_PAD.encode(&self.pk.key_bytes))
        };
        let sig = URL_SAFE_NO_PAD.encode(&self.sig);
        let t = match self.t {
            RhexSignatureType::Author => "Author".to_string(),
            RhexSignatureType::Usher => "Usher".to_string(),
            RhexSignatureType::Quorum(t) => format!("Quorum @ {t}"),
            RhexSignatureType::Observer(t) => format!("Observer @ {t}"),
            RhexSignatureType::Other => "Other".to_string(),
        };
        format!("{}: [{}]\n\t\t\t{}", t, pk, sig)
    }

    pub fn to_vec(&self) -> Result<Vec<u8>> {
        Ok(cbor2::to_canonical_vec(self)?)
    }

    /// Validates `self` using externally resolved raw public key bytes
    /// (works for both Ed25519 and Falcon-512, and both 10-byte SigilIDs and inline full keys).
    pub fn validate_with_pq_bytes(&self, hash: &[u8; 32], full_pk_bytes: &[u8]) -> Result<bool> {
        if !self.pk.matches_bytes(full_pk_bytes) {
            return Ok(false);
        }
        match self.pk.algo {
            RhexSigAlgo::Ed25519 => {
                let Ok(pk_arr): Result<[u8; 32], _> = full_pk_bytes.try_into() else {
                    return Ok(false);
                };
                let Ok(key) = ed25519_dalek::VerifyingKey::from_bytes(&pk_arr) else {
                    return Ok(false);
                };
                let Ok(sig_bytes): Result<[u8; 64], _> = self.sig.clone().try_into() else {
                    return Ok(false);
                };
                Ok(key
                    .verify(hash, &ed25519_dalek::Signature::from_bytes(&sig_bytes))
                    .is_ok())
            }
            RhexSigAlgo::Falcon512 => {
                let Ok(pk) = falcon512::PublicKey::from_bytes(full_pk_bytes) else {
                    return Ok(false);
                };
                let Ok(sig) = falcon512::DetachedSignature::from_bytes(&self.sig) else {
                    return Ok(false);
                };
                Ok(falcon512::verify_detached_signature(&sig, hash, &pk).is_ok())
            }
        }
    }

    /// Validates `self` using an externally resolved Ed25519 `PublicKey`.
    pub fn validate_with_key(&self, hash: &[u8; 32], full_pk: &PublicKey) -> Result<bool> {
        if self.pk.algo != RhexSigAlgo::Ed25519 {
            return Ok(false);
        }
        self.validate_with_pq_bytes(hash, full_pk.as_bytes())
    }

    /// Validates `self` when `self.pk.key_bytes` holds a full inline public key.
    pub fn validate(&self, hash: &[u8; 32]) -> Result<bool> {
        match self.pk.algo {
            RhexSigAlgo::Ed25519 => {
                let Ok(pk) = self.pk.try_to_publickey() else {
                    return Ok(false);
                };
                self.validate_with_key(hash, &pk)
            }
            RhexSigAlgo::Falcon512 => {
                if self.pk.key_bytes.len() != falcon512::public_key_bytes() {
                    return Ok(false);
                }
                self.validate_with_pq_bytes(hash, &self.pk.key_bytes)
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Hash, PartialOrd, Ord)]
pub enum RhexSignatureType {
    Author,
    Usher,
    Quorum(u64),
    Observer(u64),
    Other,
}

impl RhexSignatureType {
    pub fn sort_rank(&self) -> u8 {
        match self {
            RhexSignatureType::Author => 0,
            RhexSignatureType::Usher => 1,
            RhexSignatureType::Quorum(_) => 2,
            RhexSignatureType::Observer(_) => 3,
            _ => 4,
        }
    }
}

impl Rhex {
    pub fn get_sigs(&self, sig_type: &RhexSignatureType) -> Result<Vec<RhexSignature>> {
        let mut rhex = self.clone();
        rhex.sort_sigs();
        let mut output = Vec::new();
        for sig in &rhex.sigs {
            if &sig.t == sig_type {
                output.push(sig.clone())
            }
        }
        Ok(output)
    }
}
