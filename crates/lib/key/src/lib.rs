use std::{fs, path::PathBuf};

use anyhow::{Result, bail};
use base64::{Engine, engine};
use iroh::{PublicKey, SecretKey};
use pqcrypto_falcon::falcon512;
use pqcrypto_traits::sign::{DetachedSignature as _, PublicKey as _, SecretKey as _};
use serde::{Deserialize, Serialize};

pub mod crypto;
pub mod enclave;

/// Primary Falcon-512 key structure.
/// `sk` and `pk` are derived Iroh QUIC transport keys (`EndpointId`), skipped during
/// serialization so they are never persisted to `.key` files on disk.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Key {
    #[serde(skip)]
    pub sk: Option<SecretKey>,
    #[serde(skip)]
    pub pk: Option<PublicKey>,
    #[serde(default)]
    pub pq_sk: Option<Vec<u8>>,
    #[serde(default)]
    pub pq_pk: Option<Vec<u8>>,
    pub name: Option<String>,
    pub instanced: KeyInstanced,
    pub expires: Option<u64>,
}

/// Enum of possible enclave entryways
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum KeyInstanced {
    Unknown,
    Generated(u64),
    Imported(u64),
}

impl Key {
    /// Deterministically derives an Iroh QUIC transport `SecretKey` from a Falcon-512 secret key.
    /// Used strictly for Iroh QUIC transport (`EndpointId`), never for Rhex signing or SigilID.
    pub fn derive_iroh_secret_key(pq_sk: &[u8]) -> SecretKey {
        let mut hasher = blake3::Hasher::new();
        hasher.update(b"LATTICE_IROH_TRANSPORT_V1");
        hasher.update(pq_sk);
        let seed: [u8; 32] = hasher.finalize().into();
        SecretKey::from_bytes(&seed)
    }

    fn populate_derived_transport(&mut self) {
        if let Some(pq_sk) = &self.pq_sk {
            let iroh_sk = Self::derive_iroh_secret_key(pq_sk);
            let iroh_pk = iroh_sk.public();
            self.sk = Some(iroh_sk);
            self.pk = Some(iroh_pk);
        }
    }

    /// Validates raw Falcon-512 public and secret key byte slices.
    pub fn validate_falcon_pair(pq_pk: &[u8], pq_sk: &[u8]) -> Result<()> {
        falcon512::PublicKey::from_bytes(pq_pk).map_err(|_| {
            anyhow::anyhow!(
                "Invalid Falcon-512 public key bytes (expected {} bytes, got {})",
                falcon512::public_key_bytes(),
                pq_pk.len()
            )
        })?;
        falcon512::SecretKey::from_bytes(pq_sk).map_err(|_| {
            anyhow::anyhow!(
                "Invalid Falcon-512 secret key bytes (expected {} bytes, got {})",
                falcon512::secret_key_bytes(),
                pq_sk.len()
            )
        })?;
        Ok(())
    }

    pub fn generate_falcon_raw() -> (Vec<u8>, Vec<u8>) {
        let (pq_pk, pq_sk) = falcon512::keypair();
        (pq_pk.as_bytes().to_vec(), pq_sk.as_bytes().to_vec())
    }

    pub fn from_falcon_raw(
        pq_pk: Vec<u8>,
        pq_sk: Vec<u8>,
        name: Option<String>,
        time: Option<u64>,
        expires: Option<u64>,
    ) -> Self {
        let iroh_sk = Self::derive_iroh_secret_key(&pq_sk);
        let iroh_pk = iroh_sk.public();
        let instanced = match time {
            Some(t) => KeyInstanced::Generated(t),
            None => KeyInstanced::Unknown,
        };
        Self {
            sk: Some(iroh_sk),
            pk: Some(iroh_pk),
            pq_sk: Some(pq_sk),
            pq_pk: Some(pq_pk),
            name,
            instanced,
            expires,
        }
    }

    pub fn crockford_sigil_10_raw(pq_pk: &[u8]) -> String {
        let hash = blake3::hash(pq_pk);
        base32::encode(base32::Alphabet::Crockford, &hash.as_bytes()[0..10])
    }

    pub fn generate(name: Option<String>, time: Option<u64>, expires: Option<u64>) -> Self {
        let (pq_pk, pq_sk) = Self::generate_falcon_raw();
        Self::from_falcon_raw(pq_pk, pq_sk, name, time, expires)
    }

    /// Signs `msg` with the derived Iroh QUIC transport key (strictly for transport PoP).
    pub fn sign_transport(&self, msg: &[u8]) -> Result<[u8; 64]> {
        let sk = self
            .sk
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("Missing derived Iroh transport key"))?;
        Ok(sk.sign(msg).to_bytes())
    }

    /// Signs `msg` using Falcon-512. Returns `(true, pq_pk_bytes, signature_bytes)`.
    pub fn sign_agile(&self, msg: &[u8]) -> Result<(bool, Vec<u8>, Vec<u8>)> {
        let (Some(pq_sk_bytes), Some(pq_pk_bytes)) = (&self.pq_sk, &self.pq_pk) else {
            bail!("Missing Falcon-512 keypair in Key");
        };
        let sk = falcon512::SecretKey::from_bytes(pq_sk_bytes)
            .map_err(|_| anyhow::anyhow!("Invalid Falcon-512 secret key in Key"))?;
        let sig = falcon512::detached_sign(msg, &sk);
        Ok((true, pq_pk_bytes.clone(), sig.as_bytes().to_vec()))
    }

    /// Verifies `msg` against `sig` using this key's Falcon-512 public key.
    pub fn verify(&self, msg: &[u8], sig: &[u8]) -> bool {
        let Some(pq_pk_bytes) = &self.pq_pk else {
            return false;
        };
        let Ok(pk) = falcon512::PublicKey::from_bytes(pq_pk_bytes) else {
            return false;
        };
        let Ok(det_sig) = falcon512::DetachedSignature::from_bytes(sig) else {
            return false;
        };
        falcon512::verify_detached_signature(&det_sig, msg, &pk).is_ok()
    }

    /// Returns a canonical CBOR-encoded `Vec<u8>` of the key data (excluding derived transport keys).
    pub fn to_vec(&self) -> Result<Vec<u8>> {
        Ok(cbor2::to_canonical_vec(self)?)
    }

    /// Deserializes a `Key` from CBOR bytes and derives its Iroh transport keys in memory.
    pub fn from_slice(data: &Vec<u8>) -> Result<Self> {
        let mut key: Self = cbor2::from_slice(data)?;
        key.populate_derived_transport();
        Ok(key)
    }

    /// Reads a key structure from a file on disk.
    pub fn disk_get(path: &String) -> Self {
        let data = fs::read(path).unwrap();
        Self::from_slice(&data).unwrap()
    }

    /// Places a key file at `path`.
    pub fn disk_put(&self, path: PathBuf) -> Result<()> {
        let data = self.to_vec()?;
        fs::write(path, data)?;
        Ok(())
    }

    /// Computes the 10-byte (80-bit) `SigilID` from `pq_pk`.
    pub fn sigil_bytes(&self) -> [u8; 10] {
        let src = self
            .pq_pk
            .as_deref()
            .unwrap_or_else(|| self.pk.as_ref().map(|p| p.as_bytes().as_slice()).unwrap_or(&[]));
        let h = blake3::hash(src);
        let mut out = [0u8; 10];
        out.copy_from_slice(&h.as_bytes()[0..10]);
        out
    }

    /// Canonical lowercase Crockford Base32 `.key` filename for a 10-byte `SigilID`
    /// (e.g. `abcd-efgh-jkmn-pqrs.key`).
    pub fn sigil_filename(bytes10: &[u8; 10]) -> String {
        format!("{}.key", Self::format_sigil_10(bytes10).to_lowercase())
    }

    /// Parses a `SigilID` string (with or without `💠` prefix, hyphens, or mixed case)
    /// into its 10-byte representation.
    pub fn parse_sigil_10(s: &str) -> Option<[u8; 10]> {
        let s = s.trim();
        let s = s.strip_suffix(".key").unwrap_or(s);
        let cleaned: String = s
            .trim_start_matches('💠')
            .chars()
            .filter(|c| *c != '-' && !c.is_whitespace())
            .collect();
        if cleaned.len() != 16 {
            return None;
        }
        let decoded = base32::decode(base32::Alphabet::Crockford, &cleaned.to_ascii_uppercase())?;
        decoded.try_into().ok()
    }

    pub fn format_sigil_10(bytes10: &[u8; 10]) -> String {
        let crockford = base32::encode(base32::Alphabet::Crockford, bytes10);
        format!(
            "{}-{}-{}-{}",
            &crockford[0..4],
            &crockford[4..8],
            &crockford[8..12],
            &crockford[12..16]
        )
    }

    pub fn sigil_id_from_bytes(bytes: &[u8]) -> String {
        let hash = blake3::hash(bytes);
        let crockford = base32::encode(base32::Alphabet::Crockford, &hash.as_bytes()[0..10]);
        format!(
            "{}-{}-{}-{}",
            &crockford[0..4],
            &crockford[4..8],
            &crockford[8..12],
            &crockford[12..16]
        )
    }

    pub fn to_sigid_id(&self) -> String {
        if let Some(pq_pk) = &self.pq_pk {
            return Self::sigil_id_from_bytes(pq_pk);
        }
        Self::sigil_id_from_bytes(self.pk.unwrap().as_bytes())
    }

    pub fn sigil_id(key: &[u8; 32]) -> String {
        Self::sigil_id_from_bytes(key)
    }

    /// Returns a formatted string showing the contents of the key structure.
    pub fn pretty_format(&self, show_sk: bool) -> String {
        let mut output = String::new();

        if show_sk {
            if let Some(pq_sk) = &self.pq_sk {
                let b64 = engine::general_purpose::URL_SAFE_NO_PAD.encode(pq_sk);
                output = format!("{}Falcon-512 SK: BASE64({})\n", output, b64);
            }
            if let Some(sk) = &self.sk {
                let b64 = engine::general_purpose::URL_SAFE_NO_PAD.encode(sk.to_bytes());
                output = format!("{}Iroh SecretKey (Derived Comms): BASE64({})\n", output, b64);
            }
        }
        if let Some(pq_pk) = &self.pq_pk {
            let b64 = engine::general_purpose::URL_SAFE_NO_PAD.encode(pq_pk);
            output = format!(
                "{}Falcon-512 PK: BASE64({})\nSigilID: 💠{}\n",
                output,
                b64,
                self.to_sigid_id()
            );
        } else if self.pk.is_some() {
            output = format!("{}SigilID: 💠{}\n", output, self.to_sigid_id());
        }
        if let Some(pk) = &self.pk {
            let b64 = engine::general_purpose::URL_SAFE_NO_PAD.encode(pk.as_bytes());
            output = format!("{}Iroh EndpointId (Derived): BASE64({})\n", output, b64);
        }
        output
    }
}
