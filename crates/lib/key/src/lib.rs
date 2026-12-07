use std::{fs, path::PathBuf};

use anyhow::Result;
use base64::{Engine, engine};
use ed25519_dalek::{Signature, Signer, Verifier};
use pqcrypto_falcon::falcon512;
use pqcrypto_traits::sign::{DetachedSignature as _, PublicKey as _, SecretKey as _};
use iroh::{PublicKey, SecretKey};
use serde::{Deserialize, Serialize};

pub mod crypto;
pub mod enclave;

/*
Old key struct

#[derive(Debug, Clone, Encode, Decode)]
pub struct Key {
    #[n(0)]
    pub sk: Option<[u8; 32]>,
    #[n(1)]
    pub pk: Option<[u8; 32]>,
    #[n(2)]
    pub name: Option<String>,
}*/

/// This is the main key stucture, v2.0
/// sk = secret key
/// pk = public key (rarely used and not trusted)
/// name = String identifier
/// instanced = enum of possible ways a key gets into the enclave
/// expires = Obviously, when the key expires
///
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Key {
    pub sk: Option<SecretKey>,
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
    /// # `new(sk, name, instanced, expires`
    ///
    /// Creates a new key from `sk` provided
    ///
    pub fn new(
        sk: &SecretKey,
        name: &Option<String>,
        instanced: &KeyInstanced,
        expires: &Option<u64>,
    ) -> Self {
        let dalek_sk = ed25519_dalek::SigningKey::from_bytes(&sk.to_bytes());
        let pk = dalek_sk.verifying_key().to_bytes();
        Self {
            sk: Some(sk.clone()),
            pk: Some(PublicKey::from_bytes(&pk).unwrap()),
            pq_sk: None,
            pq_pk: None,
            name: name.clone(),
            instanced: instanced.clone(),
            expires: expires.clone(),
        }
    }

    /// # `new_pk(pk, name, instanced, expires)`
    ///
    /// Creates just a public key entry. These are generally not stored,
    /// but used for verifying signatures.
    ///
    pub fn new_pk(
        pk: PublicKey,
        name: Option<String>,
        instanced: KeyInstanced,
        expires: Option<u64>,
    ) -> Self {
        Self {
            sk: None,
            pk: Some(pk),
            pq_sk: None,
            pq_pk: None,
            name,
            instanced,
            expires,
        }
    }

    /// # `generate(name, time, expires)`
    ///
    /// Generates a new key pair. This is how 99% of secret keys
    /// arrive after initial setup.
    /// Deterministically derives an Ed25519 Iroh transport `SecretKey` from a Falcon-512 secret key.
    /// Ed25519 is used strictly for Iroh QUIC transport (`EndpointId`), never for Rhex signing or SigilID.
    pub fn derive_iroh_secret_key(pq_sk: &[u8]) -> SecretKey {
        let mut hasher = blake3::Hasher::new();
        hasher.update(b"LATTICE_IROH_TRANSPORT_V1");
        hasher.update(pq_sk);
        let seed: [u8; 32] = hasher.finalize().into();
        SecretKey::from_bytes(&seed)
    }

    /// Validates raw Falcon-512 public and secret key byte slices.
    pub fn validate_falcon_pair(pq_pk: &[u8], pq_sk: &[u8]) -> Result<()> {
        falcon512::PublicKey::from_bytes(pq_pk)
            .map_err(|_| anyhow::anyhow!("Invalid Falcon-512 public key bytes (expected {} bytes, got {})", falcon512::public_key_bytes(), pq_pk.len()))?;
        falcon512::SecretKey::from_bytes(pq_sk)
            .map_err(|_| anyhow::anyhow!("Invalid Falcon-512 secret key bytes (expected {} bytes, got {})", falcon512::secret_key_bytes(), pq_sk.len()))?;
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

    /// # `sign(msg)`
    ///
    /// I mean... it signs over msg using the current `sk`...?
    ///
    /// Ensures this `Key` has a Falcon-512 keypair attached (preserving its Ed25519 identity).
    /// Returns `true` if a new Falcon-512 keypair was generated.
    pub fn ensure_falcon512(&mut self) -> bool {
        if self.pq_pk.is_some() && self.pq_sk.is_some() {
            return false;
        }
        let (pq_pk, pq_sk) = falcon512::keypair();
        let iroh_sk = Self::derive_iroh_secret_key(pq_sk.as_bytes());
        let iroh_pk = iroh_sk.public();
        self.sk = Some(iroh_sk);
        self.pk = Some(iroh_pk);
        self.pq_pk = Some(pq_pk.as_bytes().to_vec());
        self.pq_sk = Some(pq_sk.as_bytes().to_vec());
        true
    }

    pub fn sign(&self, msg: &[u8]) -> [u8; 64] {
        let dalek_sk = ed25519_dalek::SigningKey::from_bytes(&self.sk.clone().unwrap().to_bytes());
        dalek_sk.sign(msg).to_bytes()
    }

    /// Signs `msg` using Falcon-512 when a post-quantum keypair is present,
    /// otherwise falls back to Ed25519.
    /// Returns `(is_falcon512, full_pk_bytes, signature_bytes)`.
    pub fn sign_agile(&self, msg: &[u8]) -> Result<(bool, Vec<u8>, Vec<u8>)> {
        if let (Some(pq_sk_bytes), Some(pq_pk_bytes)) = (&self.pq_sk, &self.pq_pk) {
            let sk = falcon512::SecretKey::from_bytes(pq_sk_bytes)
                .map_err(|_| anyhow::anyhow!("Invalid Falcon-512 secret key in Key"))?;
            let sig = falcon512::detached_sign(msg, &sk);
            return Ok((true, pq_pk_bytes.clone(), sig.as_bytes().to_vec()));
        }
        let pk = self
            .pk
            .ok_or_else(|| anyhow::anyhow!("Missing Ed25519 public key in Key"))?;
        let sig = self.sign(msg);
        Ok((false, pk.as_bytes().to_vec(), sig.to_vec()))
    }

    /// # `verify(msg, sig)`
    ///
    /// Verifies a msg against the signature using this `pk`
    ///
    pub fn verify(&self, msg: &[u8], sig: &[u8]) -> bool {
        let dalek_pk = ed25519_dalek::VerifyingKey::from_bytes(&self.pk.unwrap()).unwrap();
        let valid = dalek_pk.verify(msg, &Signature::from_bytes(sig.try_into().unwrap()));
        match valid {
            Ok(_) => true,
            Err(e) => {
                println!("Invalid signature: {:?}", e);
                false
            }
        }
    }

    /// # `to_vec()`
    ///
    /// Returns a CBOR encoded Vec<u8> of the key data
    ///
    pub fn to_vec(&self) -> Result<Vec<u8>> {
        Ok(cbor2::to_canonical_vec(self)?)
    }

    /// # `from_vec(data)`
    ///
    /// Creates a key structure from the Vec<u8>
    ///
    pub fn from_slice(data: &Vec<u8>) -> Result<Self> {
        Ok(cbor2::from_slice(data)?)
    }

    /// # `disk_get(path)`
    ///
    /// Gets a key structure from a file on disk
    ///
    pub fn disk_get(path: &String) -> Self {
        let data = fs::read(path).unwrap();
        let key = cbor2::from_slice(&data).unwrap();
        key
    }

    /// # `disk_put(path)`
    ///
    /// Places a key file in `path`. `path` is a complete file
    /// path.
    ///
    pub fn disk_put(&self, path: PathBuf) -> Result<()> {
        let data = self.to_vec()?;
        fs::write(path, data)?;
        Ok(())
    }

    /// # `sigil_id()`
    ///
    /// This generates the SigilID from the key.
    /// Used in scope determination and easy identification
    ///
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
        let mut hasher = blake3::Hasher::new();
        hasher.update(key);
        let hash: [u8; 32] = hasher.finalize().into();
        let crockford = base32::encode(base32::Alphabet::Crockford, &hash);
        format!(
            "{}-{}-{}-{}",
            &crockford[0..4],
            &crockford[4..8],
            &crockford[8..12],
            &crockford[12..16]
        )
    }

    /// # `pretty_format(show_sk)`
    ///
    /// Returns a formatted string showing the contents of the
    /// key structure. `show_sk` = true to show the secret key
    /// in the output [Generally not recommended]
    ///
    pub fn pretty_format(&self, show_sk: bool) -> String {
        let mut output = String::new();

        if show_sk {
            if let Some(pq_sk) = &self.pq_sk {
                let b64 = engine::general_purpose::URL_SAFE_NO_PAD.encode(pq_sk);
                output = format!("{}Falcon-512 SK: BASE64({})\n", output, b64);
            }
            if let Some(sk) = &self.sk {
                let b64 = engine::general_purpose::URL_SAFE_NO_PAD.encode(sk.to_bytes());
                output = format!("{}Iroh SecretKey (Comms): BASE64({})\n", output, b64);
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
            output = format!("{}Iroh EndpointId: BASE64({})\n", output, b64);
        }
        output
    }
}
