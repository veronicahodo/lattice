use std::{collections::BTreeMap, fs, io::Read};

use anyhow::{Result, bail};
use key::enclave::Enclave;
use rhex::signature::{RhexSignature, RhexSignatureType, format_sigil};
use serde::{Deserialize, Serialize};

use crate::descriptor::TransformDescriptor;

const TRANSFORM_PKG_SIGN_DOMAIN: &[u8] = b"LATTICE_TRANSFORM_PKG_V1";
const TRANS_ZSTD_MAGIC: &[u8; 8] = b"TRANSZ01";
const MAX_PACKAGE_DECOMPRESSED_BYTES: usize = 64 * 1024 * 1024;

/// Decision recorded in a personal-scope `transform:approve` (or encrypted `record:data`) entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TransformApprovalDecision {
    Allow,
    Deny,
}

fn default_allow() -> TransformApprovalDecision {
    TransformApprovalDecision::Allow
}

/// Personal-scope trust rule written to `lattice://sigil.<sigil>.<name>` as `transform:approve`
/// (or inside an encrypted `record:data` payload).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TransformApproval {
    /// Specific package/record address, e.g. `"lattice://transform.media.thumb/abc123..."`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    /// Developer SigilID, e.g. `"xxxx-xxxx-xxxx-xxxx"`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// Allow or Deny (defaults to `allow` when omitted)
    #[serde(default = "default_allow")]
    pub decision: TransformApprovalDecision,
}

/// Trust evaluation outcome for a `TransformPackage`'s Falcon-512 publisher signature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransformTrust {
    TrustedVerified([u8; 10]),
    Unverified(String),
    Tampered(String),
}

/// Target binary reference inside a `TransformPackage` (typically `"wasm32"`).
/// Example `uri`: `"lattice://transforms.media.thumb/@1.0.0"`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TransformTarget {
    pub uri: String,
    pub hash: [u8; 32],
}

/// Returns the canonical target key for Wasm transforms.
pub fn current_platform_key() -> String {
    "wasm32".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransformPackage {
    pub magic: [u8; 8],
    pub descriptor: TransformDescriptor,
    #[serde(default)]
    pub targets: BTreeMap<String, TransformTarget>,
    #[serde(default)]
    pub binary: Vec<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub publisher_sigil: Option<[u8; 10]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signature: Option<RhexSignature>,
}

impl TransformPackage {
    pub fn new(descriptor: TransformDescriptor, binary: Vec<u8>) -> Self {
        Self {
            magic: *b"TRANS\x00\x00\x00",
            descriptor,
            targets: BTreeMap::new(),
            binary,
            publisher_sigil: None,
            signature: None,
        }
    }

    pub fn from_targets(
        descriptor: TransformDescriptor,
        targets: BTreeMap<String, TransformTarget>,
    ) -> Self {
        Self {
            magic: *b"TRANS\x00\x00\x00",
            descriptor,
            targets,
            binary: Vec::new(),
            publisher_sigil: None,
            signature: None,
        }
    }

    /// Canonical BLAKE3 digest over `(magic, descriptor, targets)` for publisher signing.
    pub fn signing_digest(&self) -> Result<[u8; 32]> {
        let canonical = cbor2::to_canonical_vec(&(&self.magic, &self.descriptor, &self.targets))?;
        let mut hasher = blake3::Hasher::new();
        hasher.update(TRANSFORM_PKG_SIGN_DOMAIN);
        hasher.update(&canonical);
        Ok(hasher.finalize().into())
    }

    /// Signs this `TransformPackage` using `publisher_sigil` in `enclave` (inline Falcon-512 key).
    pub fn sign_with_enclave(
        &mut self,
        enclave: &Enclave,
        publisher_sigil: &[u8; 10],
    ) -> Result<()> {
        if !self.binary.is_empty() {
            let actual_hash = blake3::hash(&self.binary);
            if actual_hash.as_bytes() != &self.descriptor.hash {
                bail!("Cannot sign TransformPackage: inline binary hash does not match descriptor.hash");
            }
        }
        let digest = self.signing_digest()?;
        let (is_pq, pk_bytes, sig_bytes) = enclave.sign_agile_sigil(publisher_sigil, &digest)?;
        self.publisher_sigil = Some(*publisher_sigil);
        self.signature = Some(RhexSignature::from_agile_inline(
            is_pq,
            pk_bytes,
            sig_bytes,
            RhexSignatureType::Other,
        ));
        Ok(())
    }

    /// Verifies the package's inline binary hash (if present) and Falcon-512 publisher signature
    /// against `trusted_publishers`.
    pub fn verify_publisher_signature(&self, trusted_publishers: &[[u8; 10]]) -> TransformTrust {
        if !self.binary.is_empty() {
            let actual = blake3::hash(&self.binary);
            if actual.as_bytes() != &self.descriptor.hash {
                return TransformTrust::Tampered(
                    "Inline binary BLAKE3 hash does not match descriptor.hash".to_string(),
                );
            }
        }

        let (Some(pub_sigil), Some(sig)) = (self.publisher_sigil, &self.signature) else {
            return TransformTrust::Unverified(
                "TransformPackage has no publisher signature".to_string(),
            );
        };

        if sig.pk.sigil_id_bytes() != Some(pub_sigil) {
            return TransformTrust::Tampered(
                "Signature public key does not match publisher_sigil".to_string(),
            );
        }

        let Ok(digest) = self.signing_digest() else {
            return TransformTrust::Tampered(
                "Failed to compute TransformPackage signing digest".to_string(),
            );
        };

        let valid = sig
            .validate_with_pq_bytes(&digest, &sig.pk.key_bytes)
            .unwrap_or(false);
        if !valid {
            return TransformTrust::Tampered(
                "TransformPackage publisher signature failed verification".to_string(),
            );
        }

        if trusted_publishers.contains(&pub_sigil) {
            TransformTrust::TrustedVerified(pub_sigil)
        } else {
            TransformTrust::Unverified(format!(
                "Publisher {} is not in trusted_transform_publishers",
                format_sigil(&pub_sigil)
            ))
        }
    }

    /// Selects the Wasm target (`"wasm32"` / `"wasm32-unknown-unknown"`) or falls back
    /// to host platform keys if present.
    pub fn resolve_target_for_host(&self) -> Option<&TransformTarget> {
        let host = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
        self.targets
            .get("wasm32")
            .or_else(|| self.targets.get("wasm32-unknown-unknown"))
            .or_else(|| self.targets.get(&host))
            .or_else(|| self.targets.get(std::env::consts::OS))
    }

    /// Serializes this `TransformPackage` to canonical CBOR compressed with `zstd` (`TRANSZ01` frame).
    pub fn to_vec(&self) -> Result<Vec<u8>> {
        let raw = cbor2::to_canonical_vec(self)?;
        let compressed = zstd::bulk::compress(&raw, 3)?;
        let mut out = Vec::with_capacity(TRANS_ZSTD_MAGIC.len() + compressed.len());
        out.extend_from_slice(TRANS_ZSTD_MAGIC);
        out.extend_from_slice(&compressed);
        Ok(out)
    }

    /// Deserializes a `TransformPackage` from either a `TRANSZ01` zstd-compressed frame
    /// (with bounded decompression) or raw canonical CBOR.
    pub fn from_slice(slice: &[u8]) -> Result<Self> {
        if let Some(payload) = slice.strip_prefix(TRANS_ZSTD_MAGIC) {
            let decoder = zstd::stream::read::Decoder::new(payload)?;
            let mut limited = decoder.take((MAX_PACKAGE_DECOMPRESSED_BYTES + 1) as u64);
            let mut decompressed = Vec::new();
            limited.read_to_end(&mut decompressed)?;
            if decompressed.len() > MAX_PACKAGE_DECOMPRESSED_BYTES {
                bail!(
                    "Decompressed TransformPackage exceeds {} byte limit",
                    MAX_PACKAGE_DECOMPRESSED_BYTES
                );
            }
            return Ok(cbor2::from_slice(&decompressed)?);
        }
        Ok(cbor2::from_slice(slice)?)
    }

    pub fn disk_get(path: String) -> Result<Self> {
        let file_bin = fs::read(path)?;
        Self::from_slice(&file_bin)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::descriptor::DescriptorAction;

    fn sample_descriptor(bin: &[u8]) -> TransformDescriptor {
        TransformDescriptor {
            name: "sample".to_string(),
            src: "lattice://transforms.core.sample/@1.0.0".to_string(),
            version: "1.0.0".to_string(),
            action: DescriptorAction::Validate,
            trigger: ("*".to_string(), "*".to_string()),
            input: vec![],
            output: vec![],
            hash: *blake3::hash(bin).as_bytes(),
        }
    }

    #[test]
    fn signed_package_verifies_untrusted_warns_and_tampered_rejects() {
        let dir = std::env::temp_dir().join(format!("lattice_trans_pkg_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path_str = dir.to_string_lossy().to_string();

        let mut enc = Enclave::new(Some(&path_str));
        let k = enc.generate(Some("pub".to_string()), None, None).unwrap();
        let pub_sigil = k.sigil_bytes();

        let bin = b"\x00asm\x01\x00\x00\x00".to_vec();
        let mut pkg = TransformPackage::new(sample_descriptor(&bin), bin.clone());

        // Unsigned -> Unverified
        assert!(matches!(
            pkg.verify_publisher_signature(&[pub_sigil]),
            TransformTrust::Unverified(_)
        ));

        // Signed by trusted publisher -> TrustedVerified
        pkg.sign_with_enclave(&enc, &pub_sigil).unwrap();
        assert_eq!(
            pkg.verify_publisher_signature(&[pub_sigil]),
            TransformTrust::TrustedVerified(pub_sigil)
        );

        // Zstd roundtrip preserves signature & payload
        let compressed = pkg.to_vec().unwrap();
        assert!(compressed.starts_with(b"TRANSZ01"));
        let decoded = TransformPackage::from_slice(&compressed).unwrap();
        assert_eq!(
            decoded.verify_publisher_signature(&[pub_sigil]),
            TransformTrust::TrustedVerified(pub_sigil)
        );

        // Valid signature but not in trusted list -> Unverified
        assert!(matches!(
            pkg.verify_publisher_signature(&[[9u8; 10]]),
            TransformTrust::Unverified(_)
        ));

        // Tampered descriptor -> Tampered
        let mut tampered = pkg.clone();
        tampered.descriptor.version = "9.9.9".to_string();
        assert!(matches!(
            tampered.verify_publisher_signature(&[pub_sigil]),
            TransformTrust::Tampered(_)
        ));

        let _ = fs::remove_dir_all(&dir);
    }
}
