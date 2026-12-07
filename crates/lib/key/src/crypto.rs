use anyhow::{Result, bail};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use iroh::PublicKey;
use serde::{Deserialize, Serialize};

use crate::enclave::Enclave;

pub const ENCRYPTED_ALGO_V1: &str = "blake3-xof-mac-v1";
const DOMAIN_SCOPE_KEY: &str = "lattice/record-data/scope-key/v1";
const DOMAIN_ENC_SUBKEY: &str = "lattice/record-data/enc-subkey/v1";
const DOMAIN_MAC_SUBKEY: &str = "lattice/record-data/mac-subkey/v1";

/// Authenticated encrypted envelope for `record:data` payloads.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct EncryptedEnvelope {
    pub version: u8,
    pub algo: String,
    pub key_id: String,
    pub scope: String,
    pub rt: String,
    pub nonce: [u8; 24],
    #[serde(with = "serde_bytes_compat")]
    pub ciphertext: Vec<u8>,
    pub tag: [u8; 32],
}

mod serde_bytes_compat {
    use serde::{Deserializer, Serializer};

    pub fn serialize<S: Serializer>(v: &Vec<u8>, s: S) -> Result<S::Ok, S::Error> {
        serde::Serialize::serialize(v, s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
        serde::Deserialize::deserialize(d)
    }
}

/// Derives a 32-byte scope-bound encryption key from a 32-byte secret/master key and scope name.
pub fn derive_scope_key(master_key: &[u8; 32], scope: &str) -> [u8; 32] {
    let mut input = Vec::with_capacity(32 + 1 + scope.len());
    input.extend_from_slice(master_key);
    input.push(0x00);
    input.extend_from_slice(scope.as_bytes());
    blake3::derive_key(DOMAIN_SCOPE_KEY, &input)
}

const DOMAIN_PQ_MASTER: &str = "lattice/record-data/pq-master/v1";

/// Derives a scope-bound encryption key from a 10-byte `SigilID` stored in `Enclave`,
/// preferring the post-quantum Falcon-512 `pq_sk` when present.
pub fn derive_key_from_enclave_sigil(
    enclave: &Enclave,
    sigil: &[u8; 10],
    scope: &str,
) -> Result<[u8; 32]> {
    let key = enclave.disk_get_sigil(sigil)?;
    if let Some(pq_sk) = &key.pq_sk {
        let master = blake3::derive_key(DOMAIN_PQ_MASTER, pq_sk);
        return Ok(derive_scope_key(&master, scope));
    }
    let secret = key
        .sk
        .ok_or_else(|| anyhow::anyhow!("No secret key material for SigilID in enclave"))?;
    let secret_bytes = secret.to_bytes();
    Ok(derive_scope_key(&secret_bytes, scope))
}

/// Derives a scope-bound encryption key from a `PublicKey` stored in `Enclave`,
/// preferring the post-quantum Falcon-512 `pq_sk` when present.
pub fn derive_key_from_enclave(
    enclave: &Enclave,
    pk: &PublicKey,
    scope: &str,
) -> Result<[u8; 32]> {
    if let Ok(sigil) = enclave.sigil_for_iroh(pk)
        && let Ok(k) = derive_key_from_enclave_sigil(enclave, &sigil, scope)
    {
        return Ok(k);
    }
    if let Ok(key) = enclave.disk_get(pk)
        && let Some(pq_sk) = &key.pq_sk
    {
        let master = blake3::derive_key(DOMAIN_PQ_MASTER, pq_sk);
        return Ok(derive_scope_key(&master, scope));
    }
    let secret = enclave.export(pk)?;
    let secret_bytes = secret.to_bytes();
    Ok(derive_scope_key(&secret_bytes, scope))
}

/// Legacy Ed25519-based scope key derivation for backward-compatible decryption.
fn derive_legacy_key_from_enclave(
    enclave: &Enclave,
    pk: &PublicKey,
    scope: &str,
) -> Result<[u8; 32]> {
    let secret = enclave.export(pk)?;
    let secret_bytes = secret.to_bytes();
    Ok(derive_scope_key(&secret_bytes, scope))
}

/// Returns the canonical `key_id` string (base64url public key) for an `iroh::PublicKey`.
pub fn key_id_for_pubkey(pk: &PublicKey) -> String {
    URL_SAFE_NO_PAD.encode(pk.as_bytes())
}

fn derive_subkeys(scope_key: &[u8; 32], nonce: &[u8; 24]) -> ([u8; 32], [u8; 32]) {
    let mut material = [0u8; 56];
    material[..32].copy_from_slice(scope_key);
    material[32..].copy_from_slice(nonce);
    let enc_key = blake3::derive_key(DOMAIN_ENC_SUBKEY, &material);
    let mac_key = blake3::derive_key(DOMAIN_MAC_SUBKEY, &material);
    (enc_key, mac_key)
}

fn compute_tag(
    mac_key: &[u8; 32],
    version: u8,
    algo: &str,
    key_id: &str,
    scope: &str,
    rt: &str,
    nonce: &[u8; 24],
    ciphertext: &[u8],
) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new_keyed(mac_key);
    hasher.update(&[version]);
    hasher.update(&(algo.len() as u32).to_le_bytes());
    hasher.update(algo.as_bytes());
    hasher.update(&(key_id.len() as u32).to_le_bytes());
    hasher.update(key_id.as_bytes());
    hasher.update(&(scope.len() as u32).to_le_bytes());
    hasher.update(scope.as_bytes());
    hasher.update(&(rt.len() as u32).to_le_bytes());
    hasher.update(rt.as_bytes());
    hasher.update(nonce);
    hasher.update(&(ciphertext.len() as u64).to_le_bytes());
    hasher.update(ciphertext);
    hasher.finalize().into()
}

fn xor_keystream(enc_key: &[u8; 32], nonce: &[u8; 24], input: &[u8]) -> Vec<u8> {
    let mut hasher = blake3::Hasher::new_keyed(enc_key);
    hasher.update(nonce);
    let mut reader = hasher.finalize_xof();
    let mut out = vec![0u8; input.len()];
    reader.fill(&mut out);
    for (o, i) in out.iter_mut().zip(input.iter()) {
        *o ^= *i;
    }
    out
}

fn constant_time_eq(a: &[u8; 32], b: &[u8; 32]) -> bool {
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Encrypts `plaintext` into an authenticated `EncryptedEnvelope` bound to `(scope, rt)`.
pub fn encrypt_record_data(
    scope_key: &[u8; 32],
    key_id: impl Into<String>,
    scope: impl Into<String>,
    rt: impl Into<String>,
    plaintext: &[u8],
) -> Result<EncryptedEnvelope> {
    let key_id = key_id.into();
    let scope = scope.into();
    let rt = rt.into();
    let nonce: [u8; 24] = rand::random();
    let (enc_key, mac_key) = derive_subkeys(scope_key, &nonce);
    let ciphertext = xor_keystream(&enc_key, &nonce, plaintext);
    let tag = compute_tag(
        &mac_key,
        1,
        ENCRYPTED_ALGO_V1,
        &key_id,
        &scope,
        &rt,
        &nonce,
        &ciphertext,
    );

    Ok(EncryptedEnvelope {
        version: 1,
        algo: ENCRYPTED_ALGO_V1.to_string(),
        key_id,
        scope,
        rt,
        nonce,
        ciphertext,
        tag,
    })
}

/// Decrypts an `EncryptedEnvelope`, verifying MAC and optional `expected_scope`.
pub fn decrypt_record_data(
    scope_key: &[u8; 32],
    expected_scope: Option<&str>,
    envelope: &EncryptedEnvelope,
) -> Result<Vec<u8>> {
    if envelope.version != 1 || envelope.algo != ENCRYPTED_ALGO_V1 {
        bail!(
            "Unsupported encrypted envelope v{} ({})",
            envelope.version,
            envelope.algo
        );
    }
    if let Some(exp) = expected_scope {
        if envelope.scope != exp {
            bail!(
                "Envelope scope mismatch: expected '{}', got '{}'",
                exp,
                envelope.scope
            );
        }
    }

    let (enc_key, mac_key) = derive_subkeys(scope_key, &envelope.nonce);
    let expected_tag = compute_tag(
        &mac_key,
        envelope.version,
        &envelope.algo,
        &envelope.key_id,
        &envelope.scope,
        &envelope.rt,
        &envelope.nonce,
        &envelope.ciphertext,
    );

    if !constant_time_eq(&expected_tag, &envelope.tag) {
        bail!("Decryption failed: authentication tag mismatch");
    }

    Ok(xor_keystream(&enc_key, &envelope.nonce, &envelope.ciphertext))
}

/// Attempts to decrypt `envelope` using any matching key in `enclave`.
/// Checks `envelope.key_id` first if it decodes to a known key, then falls back
/// to trying all keys in the enclave.
pub fn try_decrypt_with_enclave(
    enclave: &Enclave,
    expected_scope: Option<&str>,
    envelope: &EncryptedEnvelope,
) -> Result<(PublicKey, Vec<u8>)> {
    if let Ok(raw) = URL_SAFE_NO_PAD.decode(envelope.key_id.trim()) {
        if raw.len() == 32 {
            let mut bytes = [0u8; 32];
            bytes.copy_from_slice(&raw);
            if enclave.keys.contains(&bytes) {
                let pk = PublicKey::from_bytes(&bytes)?;
                let skey = derive_key_from_enclave(enclave, &pk, &envelope.scope)?;
                if let Ok(pt) = decrypt_record_data(&skey, expected_scope, envelope) {
                    return Ok((pk, pt));
                }
            }
        }
    }

    for sigil in &enclave.sigil_ids {
        if let Ok(skey) = derive_key_from_enclave_sigil(enclave, sigil, &envelope.scope) {
            if let Ok(pt) = decrypt_record_data(&skey, expected_scope, envelope) {
                if let Some(pk) = enclave.sigils.get(sigil).copied() {
                    return Ok((pk, pt));
                }
            }
        }
        if let Some(pk) = enclave.sigils.get(sigil) {
            if let Ok(legacy) = derive_legacy_key_from_enclave(enclave, pk, &envelope.scope) {
                if let Ok(pt) = decrypt_record_data(&legacy, expected_scope, envelope) {
                    return Ok((*pk, pt));
                }
            }
        }
    }

    bail!("No key in enclave could decrypt record:data envelope")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_encrypt_decrypt() {
        let master = [42u8; 32];
        let skey = derive_scope_key(&master, "swarm.bootstrap");
        let env = encrypt_record_data(
            &skey,
            "test-key",
            "swarm.bootstrap",
            "record:data",
            br#"{"share_percent":25}"#,
        )
        .unwrap();

        let pt = decrypt_record_data(&skey, Some("swarm.bootstrap"), &env).unwrap();
        assert_eq!(pt, br#"{"share_percent":25}"#);

        // Wrong scope must fail
        assert!(decrypt_record_data(&skey, Some("other.scope"), &env).is_err());

        // Tampered ciphertext must fail
        let mut tampered = env.clone();
        tampered.ciphertext[0] ^= 0xff;
        assert!(decrypt_record_data(&skey, Some("swarm.bootstrap"), &tampered).is_err());
    }
}
