use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Ok, Result, bail};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use iroh::{PublicKey, SecretKey};

use crate::{Key, KeyInstanced};

const ENC_KEY_MAGIC: &[u8; 6] = b"LKENC1";
const ENC_KEY_NONCE_LEN: usize = 24;
const ENC_KEY_MAC_LEN: usize = 32;
const DOMAIN_KEY_ENC: &str = "lattice/enclave/key-enc/v1";
const DOMAIN_KEY_MAC: &str = "lattice/enclave/key-mac/v1";

fn seal_key_bytes(wrapping_key: &[u8; 32], sigil: &[u8; 10], plaintext: &[u8]) -> Vec<u8> {
    let nonce: [u8; ENC_KEY_NONCE_LEN] = rand::random();
    let mut material = [0u8; 32 + ENC_KEY_NONCE_LEN];
    material[..32].copy_from_slice(wrapping_key);
    material[32..].copy_from_slice(&nonce);
    let enc_key = blake3::derive_key(DOMAIN_KEY_ENC, &material);
    let mac_key = blake3::derive_key(DOMAIN_KEY_MAC, &material);

    let mut xof = blake3::Hasher::new_keyed(&enc_key);
    xof.update(&nonce);
    let mut reader = xof.finalize_xof();
    let mut stream = vec![0u8; plaintext.len()];
    reader.fill(&mut stream);
    let ciphertext: Vec<u8> = plaintext.iter().zip(&stream).map(|(p, k)| p ^ k).collect();

    let mut mac_hasher = blake3::Hasher::new_keyed(&mac_key);
    mac_hasher.update(ENC_KEY_MAGIC);
    mac_hasher.update(sigil);
    mac_hasher.update(&nonce);
    mac_hasher.update(&ciphertext);
    let mac = mac_hasher.finalize();

    let mut out = Vec::with_capacity(ENC_KEY_MAGIC.len() + ENC_KEY_NONCE_LEN + ENC_KEY_MAC_LEN + ciphertext.len());
    out.extend_from_slice(ENC_KEY_MAGIC);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(mac.as_bytes());
    out.extend_from_slice(&ciphertext);
    out
}

fn unseal_key_bytes(wrapping_key: &[u8; 32], sigil_hint: Option<&[u8; 10]>, raw: &[u8]) -> Result<Vec<u8>> {
    let header_len = ENC_KEY_MAGIC.len() + ENC_KEY_NONCE_LEN + ENC_KEY_MAC_LEN;
    if raw.len() < header_len || &raw[..ENC_KEY_MAGIC.len()] != ENC_KEY_MAGIC {
        return Ok(raw.to_vec());
    }
    let nonce = &raw[ENC_KEY_MAGIC.len()..ENC_KEY_MAGIC.len() + ENC_KEY_NONCE_LEN];
    let mac_bytes = &raw[ENC_KEY_MAGIC.len() + ENC_KEY_NONCE_LEN..header_len];
    let ciphertext = &raw[header_len..];

    let mut material = [0u8; 32 + ENC_KEY_NONCE_LEN];
    material[..32].copy_from_slice(wrapping_key);
    material[32..].copy_from_slice(nonce);
    let enc_key = blake3::derive_key(DOMAIN_KEY_ENC, &material);
    let mac_key = blake3::derive_key(DOMAIN_KEY_MAC, &material);

    if let Some(sigil) = sigil_hint {
        let mut mac_hasher = blake3::Hasher::new_keyed(&mac_key);
        mac_hasher.update(ENC_KEY_MAGIC);
        mac_hasher.update(sigil);
        mac_hasher.update(nonce);
        mac_hasher.update(ciphertext);
        let expected = mac_hasher.finalize();
        if expected.as_bytes() != mac_bytes {
            bail!("Encrypted .key MAC verification failed");
        }
    }

    let mut xof = blake3::Hasher::new_keyed(&enc_key);
    xof.update(nonce);
    let mut reader = xof.finalize_xof();
    let mut stream = vec![0u8; ciphertext.len()];
    reader.fill(&mut stream);
    let plaintext: Vec<u8> = ciphertext.iter().zip(&stream).map(|(c, k)| c ^ k).collect();

    if sigil_hint.is_none() {
        let parsed = Key::from_slice(&plaintext)?;
        let sigil = parsed.sigil_bytes();
        let mut mac_hasher = blake3::Hasher::new_keyed(&mac_key);
        mac_hasher.update(ENC_KEY_MAGIC);
        mac_hasher.update(&sigil);
        mac_hasher.update(nonce);
        mac_hasher.update(ciphertext);
        let expected = mac_hasher.finalize();
        if expected.as_bytes() != mac_bytes {
            bail!("Encrypted .key MAC verification failed");
        }
    }

    Ok(plaintext)
}

/// Pluggable key storage & signing backend for `Enclave`.
/// Desktop/server nodes use `DiskKeyBackend` (optionally AEAD-sealed);
/// mobile hosts (iOS `LAContext`/Keychain, Android `BiometricPrompt`/Keystore)
/// can implement this trait to seal `pq_sk` or delegate signing to hardware.
pub trait KeyBackend: Send + Sync {
    fn list_keys(&self) -> Result<Vec<Key>>;
    fn load_key(&self, sigil: &[u8; 10], fallback_pk: Option<&PublicKey>) -> Result<Key>;
    fn store_key(&self, key: &Key) -> Result<()>;

    fn sign_agile_sigil(
        &self,
        sigil: &[u8; 10],
        fallback_pk: Option<&PublicKey>,
        msg: &[u8],
    ) -> Result<(bool, Vec<u8>, Vec<u8>)> {
        let key = self.load_key(sigil, fallback_pk)?;
        key.sign_agile(msg)
    }
}

/// Filesystem `.key` backend supporting both plaintext CBOR (legacy/CLI) and
/// `LKENC1` AEAD-sealed `.key` files at rest.
pub struct DiskKeyBackend {
    pub path: String,
    wrapping_key: Option<[u8; 32]>,
}

impl DiskKeyBackend {
    pub fn new(path: String, wrapping_key: Option<[u8; 32]>) -> Self {
        Self { path, wrapping_key }
    }

    fn sigil_path(&self, sigil: &[u8; 10]) -> PathBuf {
        PathBuf::from(&self.path).join(Key::sigil_filename(sigil))
    }

    fn legacy_pk_path(&self, pk: &PublicKey) -> PathBuf {
        PathBuf::from(&self.path).join(format!("{}.key", hex::encode(pk.as_bytes())))
    }

    fn decode_file_bytes(&self, raw: &[u8], sigil_hint: Option<&[u8; 10]>) -> Result<Key> {
        if raw.starts_with(ENC_KEY_MAGIC) {
            let Some(wk) = &self.wrapping_key else {
                bail!("Encountered encrypted .key file without an Enclave wrapping key");
            };
            let pt = unseal_key_bytes(wk, sigil_hint, raw)?;
            return Key::from_slice(&pt);
        }
        Key::from_slice(&raw.to_vec())
    }
}

impl KeyBackend for DiskKeyBackend {
    fn list_keys(&self) -> Result<Vec<Key>> {
        if !fs::exists(&self.path)? {
            fs::create_dir_all(&self.path)?;
        }
        let mut out = Vec::new();
        for entry in fs::read_dir(&self.path)? {
            let entry = entry?;
            let path = entry.path();
            if !path.is_file() || path.extension().and_then(|e| e.to_str()) != Some("key") {
                continue;
            }
            let raw = fs::read(&path)?;
            let key = self.decode_file_bytes(&raw, None)?;
            out.push(key);
        }
        Ok(out)
    }

    fn load_key(&self, sigil: &[u8; 10], fallback_pk: Option<&PublicKey>) -> Result<Key> {
        let sigil_path = self.sigil_path(sigil);
        if sigil_path.is_file() {
            let raw = fs::read(&sigil_path)?;
            return self.decode_file_bytes(&raw, Some(sigil));
        }
        if let Some(pk) = fallback_pk {
            let legacy = self.legacy_pk_path(pk);
            if legacy.is_file() {
                let raw = fs::read(&legacy)?;
                return self.decode_file_bytes(&raw, Some(sigil));
            }
        }
        bail!(
            "Key file for SigilID {} not found in {}",
            Key::format_sigil_10(sigil).to_lowercase(),
            self.path
        )
    }

    fn store_key(&self, key: &Key) -> Result<()> {
        if !fs::exists(&self.path)? {
            fs::create_dir_all(&self.path)?;
        }
        let sigil = key.sigil_bytes();
        let plain = cbor2::to_canonical_vec(key)?;
        let out = match &self.wrapping_key {
            Some(wk) => seal_key_bytes(wk, &sigil, &plain),
            None => plain,
        };
        fs::write(self.sigil_path(&sigil), &out)?;
        Ok(())
    }
}

pub struct Enclave {
    path: String,
    backend: Arc<dyn KeyBackend>,
    /// Primary ordered list of loaded 10-byte `SigilID`s.
    pub sigil_ids: Vec<[u8; 10]>,
    /// Derived Iroh transport `EndpointId`s (`PublicKey`) indexed by `SigilID`.
    pub sigils: HashMap<[u8; 10], PublicKey>,
    /// Reverse index from Iroh transport `EndpointId` (`[u8; 32]`) to `SigilID`.
    pub endpoints: HashMap<[u8; 32], [u8; 10]>,
    /// Derived Iroh transport `EndpointId`s kept for networking callers.
    pub keys: Vec<[u8; 32]>,
}

impl Enclave {
    /// Creates a new enclave using the path either set or assumed to be `./keys/`.
    pub fn new(path: Option<&String>) -> Self {
        let default_path = "./keys/".to_string();
        let path = path.cloned().unwrap_or(default_path);
        let backend: Arc<dyn KeyBackend> = Arc::new(DiskKeyBackend::new(path.clone(), None));
        Self::with_backend(path, backend)
    }

    /// Creates a disk-backed enclave whose `.key` files are AEAD-sealed at rest using `wrapping_key`
    /// (e.g. unwrapped from OS Keychain / Android Keystore).
    pub fn new_sealed(path: Option<&String>, wrapping_key: [u8; 32]) -> Self {
        let default_path = "./keys/".to_string();
        let path = path.cloned().unwrap_or(default_path);
        let backend: Arc<dyn KeyBackend> =
            Arc::new(DiskKeyBackend::new(path.clone(), Some(wrapping_key)));
        Self::with_backend(path, backend)
    }

    /// Creates an enclave backed by a custom `KeyBackend` (e.g. iOS `LAContext` or Android Keystore FFI).
    pub fn with_backend(path: String, backend: Arc<dyn KeyBackend>) -> Self {
        Self {
            path,
            backend,
            sigil_ids: Vec::new(),
            sigils: HashMap::new(),
            endpoints: HashMap::new(),
            keys: Vec::new(),
        }
    }

    /// Canonical lowercase `SigilID` filename (`<crockford_lower>.key`).
    pub fn sigil_filename(sigil: &[u8; 10]) -> String {
        Key::sigil_filename(sigil)
    }

    fn legacy_pk_path(&self, pk: &PublicKey) -> PathBuf {
        PathBuf::from(&self.path).join(format!("{}.key", hex::encode(pk.as_bytes())))
    }

    fn record_in_memory(&mut self, sigil: [u8; 10], pk: Option<PublicKey>) {
        if !self.sigil_ids.contains(&sigil) {
            self.sigil_ids.push(sigil);
        }
        if let Some(real_pk) = pk {
            let pk_bytes = *real_pk.as_bytes();
            self.sigils.insert(sigil, real_pk);
            self.endpoints.insert(pk_bytes, sigil);
            if !self.keys.contains(&pk_bytes) {
                self.keys.push(pk_bytes);
            }
        }
    }

    pub fn has_sigil(&self, sigil: &[u8; 10]) -> bool {
        self.sigil_ids.contains(sigil)
    }

    pub fn has_iroh_pk(&self, pk: &PublicKey) -> bool {
        self.endpoints.contains_key(pk.as_bytes())
    }

    /// Loads a `Key` by 10-byte `SigilID` from the active `KeyBackend`.
    pub fn disk_get_sigil(&self, sigil: &[u8; 10]) -> Result<Key> {
        let fallback_pk = self.sigils.get(sigil);
        self.backend.load_key(sigil, fallback_pk)
    }

    /// Pulls a single key by Iroh `EndpointId` (`PublicKey`).
    pub fn disk_get(&self, pk: &PublicKey) -> Result<Key> {
        if let Some(sigil) = self.endpoints.get(pk.as_bytes()) {
            if let std::result::Result::Ok(key) = self.disk_get_sigil(sigil) {
                return Ok(key);
            }
        }
        let legacy = self.legacy_pk_path(pk);
        let data = fs::read(&legacy)?;
        Key::from_slice(&data)
    }

    /// Persists a `Key` via the active `KeyBackend`.
    pub fn disk_put_key(&self, key: &Key) -> Result<()> {
        self.backend.store_key(key)
    }

    /// Re-writes an existing key (looked up by `SigilID`) via the active `KeyBackend`.
    pub fn disk_put_sigil(&self, sigil: &[u8; 10]) -> Result<()> {
        let key = self.disk_get_sigil(sigil)?;
        self.disk_put_key(&key)
    }

    /// Legacy wrapper for `disk_put_sigil` via Iroh `PublicKey`.
    pub fn disk_put(&self, pk: [u8; 32]) -> Result<()> {
        let iroh_pk = PublicKey::from_bytes(&pk)?;
        let key = self.disk_get(&iroh_pk)?;
        self.disk_put_key(&key)
    }

    /// Builds the enclave index from the active `KeyBackend`.
    pub fn populate(&mut self) -> Result<()> {
        self.sigil_ids.clear();
        self.sigils.clear();
        self.endpoints.clear();
        self.keys.clear();

        for key in self.backend.list_keys()? {
            let sigil = key.sigil_bytes();
            self.record_in_memory(sigil, key.pk);
        }
        Ok(())
    }

    /// Signs `msg` with the Iroh Ed25519 transport key associated with `pk`.
    pub fn sign(&self, pk: &PublicKey, msg: &[u8]) -> Result<[u8; 64]> {
        if !self.has_iroh_pk(pk) && !self.keys.iter().any(|c| *c == *pk.as_bytes()) {
            return Err(anyhow::anyhow!("Key not found"));
        }
        let key = self.disk_get(pk)?;
        Ok(key.sign(msg))
    }

    /// Signs `msg` using Falcon-512 when available, or Ed25519 otherwise,
    /// looked up by 10-byte `SigilID` via `KeyBackend`.
    pub fn sign_agile_sigil(&self, sigil: &[u8; 10], msg: &[u8]) -> Result<(bool, Vec<u8>, Vec<u8>)> {
        if !self.has_sigil(sigil) {
            return Err(anyhow::anyhow!("SigilID not found in Enclave"));
        }
        self.backend.sign_agile_sigil(sigil, self.sigils.get(sigil), msg)
    }

    /// Signs `msg` with the key associated with an Iroh `EndpointId` (`PublicKey`).
    pub fn sign_agile(&self, pk: &PublicKey, msg: &[u8]) -> Result<(bool, Vec<u8>, Vec<u8>)> {
        if let Some(sigil) = self.endpoints.get(pk.as_bytes()) {
            return self.sign_agile_sigil(sigil, msg);
        }
        if !self.keys.iter().any(|c| *c == *pk.as_bytes()) {
            return Err(anyhow::anyhow!("Key not found"));
        }
        let key = self.disk_get(pk)?;
        key.sign_agile(msg)
    }

    /// Resolves a 10-byte `SigilID` for an Iroh `EndpointId` (`PublicKey`) in this enclave.
    pub fn sigil_for_iroh(&self, pk: &PublicKey) -> Result<[u8; 10]> {
        if let Some(sigil) = self.endpoints.get(pk.as_bytes()) {
            return Ok(*sigil);
        }
        let key = self.disk_get(pk)?;
        Ok(key.sigil_bytes())
    }

    /// Returns the Falcon-512 public key bytes for `sigil` if present in the enclave.
    pub fn pq_pk_for_sigil(&self, sigil: &[u8; 10]) -> Result<Option<Vec<u8>>> {
        if !self.has_sigil(sigil) {
            return Err(anyhow::anyhow!("SigilID not found in Enclave"));
        }
        let key = self.disk_get_sigil(sigil)?;
        Ok(key.pq_pk)
    }

    /// Returns the Falcon-512 public key bytes for an Iroh `EndpointId` (`PublicKey`) if present.
    pub fn pq_pk_for(&self, pk: &PublicKey) -> Result<Option<Vec<u8>>> {
        if let Some(sigil) = self.endpoints.get(pk.as_bytes()) {
            return self.pq_pk_for_sigil(sigil);
        }
        if !self.keys.iter().any(|c| *c == *pk.as_bytes()) {
            return Err(anyhow::anyhow!("Key not found"));
        }
        let key = self.disk_get(pk)?;
        Ok(key.pq_pk)
    }

    /// Generates a new Falcon-512 keypair (with derived Iroh transport key) and stores it
    /// via the active `KeyBackend`.
    pub fn generate(
        &mut self,
        name: Option<String>,
        time: Option<u64>,
        expires: Option<u64>,
    ) -> Result<Key> {
        let mut key = Key::generate(name, time, expires);
        let sigil = key.sigil_bytes();
        let real_pk = key.pk;
        self.disk_put_key(&key)?;
        key.sk = None;
        key.pq_sk = None;
        self.record_in_memory(sigil, real_pk);
        Ok(key)
    }

    /// Displays the key data stored in the enclave by `SigilID`.
    pub fn show_key_sigil(&self, sigil: &[u8; 10], show_sk: bool) -> Result<String> {
        let key = self.disk_get_sigil(sigil)?;
        Ok(key.pretty_format(show_sk))
    }

    /// Displays the key data stored in the enclave by Iroh `PublicKey`.
    pub fn show_key(&self, pk: &PublicKey, show_sk: bool) -> Result<String> {
        let key = self.disk_get(pk)?;
        Ok(key.pretty_format(show_sk))
    }

    /// Imports a legacy Ed25519 `SecretKey` into the enclave under its lowercase `SigilID` filename.
    pub fn import(
        &mut self,
        sk: &SecretKey,
        name: &Option<String>,
        time: &Option<u64>,
        expires: &Option<u64>,
    ) -> Result<Key> {
        let instanced = match time {
            Some(t) => KeyInstanced::Imported(*t),
            None => KeyInstanced::Unknown,
        };
        let key = Key::new(sk, name, &instanced, expires);
        let sigil = key.sigil_bytes();
        self.disk_put_key(&key)?;
        self.record_in_memory(sigil, key.pk);
        Ok(key)
    }

    /// Imports a Falcon-512 keypair (deriving the Iroh transport key) under its lowercase `SigilID` filename.
    pub fn import_falcon(
        &mut self,
        pq_pk: Vec<u8>,
        pq_sk: Vec<u8>,
        name: Option<String>,
        time: Option<u64>,
        expires: Option<u64>,
    ) -> Result<Key> {
        Key::validate_falcon_pair(&pq_pk, &pq_sk)?;
        let mut key = Key::from_falcon_raw(pq_pk, pq_sk, name, time, expires);
        if let Some(t) = time {
            key.instanced = KeyInstanced::Imported(t);
        }
        let sigil = key.sigil_bytes();
        self.disk_put_key(&key)?;
        self.record_in_memory(sigil, key.pk);
        Ok(key)
    }

    /// Confirms all local `IAm` Iroh `EndpointId`s are present in the enclave.
    pub fn check_map(&self, i_am: Vec<PublicKey>) -> Result<()> {
        for key in i_am {
            if !self.has_iroh_pk(&key) && !self.keys.contains(key.as_bytes()) {
                let key_base64 = URL_SAFE_NO_PAD.encode(key);
                bail!(format!("Key {} not in local enclave", key_base64));
            }
        }
        Ok(())
    }

    /// Exports the derived Iroh transport `SecretKey` for a given `SigilID`.
    pub fn export_by_sigil(&self, sigil: &[u8; 10]) -> Result<SecretKey> {
        let keydata = self.disk_get_sigil(sigil)?;
        keydata
            .sk
            .ok_or_else(|| anyhow::anyhow!("No Iroh transport SecretKey attached to SigilID"))
    }

    /// Exports the Iroh transport `SecretKey` for a given `EndpointId` (`PublicKey`).
    pub fn export(&self, key: &PublicKey) -> Result<SecretKey> {
        let keydata = self.disk_get(key)?;
        keydata
            .sk
            .ok_or_else(|| anyhow::anyhow!("No Iroh transport SecretKey attached to key"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sealed_enclave_encrypts_at_rest_and_reloads() {
        let dir = std::env::temp_dir().join(format!("lattice_sealed_enc_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path_str = dir.to_string_lossy().to_string();
        let wrapping_key = [42u8; 32];

        let mut enc = Enclave::new_sealed(Some(&path_str), wrapping_key);
        let generated = enc.generate(Some("mobile".to_string()), None, None).unwrap();
        let sigil = generated.sigil_bytes();

        // File on disk must start with LKENC1 magic, not plaintext CBOR
        let on_disk = fs::read(dir.join(Enclave::sigil_filename(&sigil))).unwrap();
        assert!(on_disk.starts_with(ENC_KEY_MAGIC));

        // Reload with same wrapping key succeeds and signs with Falcon-512
        let mut reloaded = Enclave::new_sealed(Some(&path_str), wrapping_key);
        reloaded.populate().unwrap();
        assert!(reloaded.has_sigil(&sigil));
        let (is_pq, _, sig) = reloaded.sign_agile_sigil(&sigil, b"hello mobile").unwrap();
        assert!(is_pq);
        assert!(!sig.is_empty());

        // Reload without wrapping key fails cleanly
        let mut unsealed = Enclave::new(Some(&path_str));
        assert!(unsealed.populate().is_err());

        let _ = fs::remove_dir_all(&dir);
    }
}
