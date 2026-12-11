use std::{fs, path::Path};

use anyhow::{Result, bail};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use iroh::PublicKey;
use lattice::{Lattice, Rhex, scope::Scope, usher};
use transform::registry::TransformRegistry;

use crate::config::UsherIrohConfig;

fn load_bootstrap_genesis_key(bootstrap_dir: &str) -> Result<PublicKey> {
    let key_path = format!("{bootstrap_dir}genesis.key");
    if Path::new(&key_path).exists() {
        let raw = fs::read(&key_path)?;
        if raw.len() == 32 {
            let bytes: [u8; 32] = raw.try_into().unwrap();
            return Ok(PublicKey::from_bytes(&bytes)?);
        }
        let s = String::from_utf8_lossy(&raw).trim().to_string();
        if s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit()) {
            let decoded = hex::decode(&s)?;
            let bytes: [u8; 32] = decoded
                .try_into()
                .map_err(|_| anyhow::anyhow!("Invalid hex genesis.key length"))?;
            return Ok(PublicKey::from_bytes(&bytes)?);
        }
        let decoded = URL_SAFE_NO_PAD.decode(&s)?;
        let bytes: [u8; 32] = decoded
            .try_into()
            .map_err(|_| anyhow::anyhow!("Invalid base64url genesis.key length"))?;
        return Ok(PublicKey::from_bytes(&bytes)?);
    }
    Ok(PublicKey::from_bytes(&Lattice::GENESIS_KEY)?)
}

/// # Lattice Rebuild
/// A core set of ushers and the current root scope are always
/// provided with the distribution, so this resets everything to
/// that bootstrapped state after cryptographically verifying and
/// replaying the root chain.
pub fn rebuild(config: &UsherIrohConfig) -> Result<Lattice> {
    let scope_path = &config.scopes;
    let usher_map_in = format!("{}usher_map.cbor", &config.bootstrap);
    let usher_map_out = format!("{}usher_map.cbor", &config.root);
    let root_scope_bootstrap = format!("{}root_scope.rchain", &config.bootstrap);

    let genesis_key = load_bootstrap_genesis_key(&config.bootstrap)?;
    let root_scope_bytes = fs::read(&root_scope_bootstrap)?;
    let root_rhex: Vec<Rhex> = cbor2::from_slice(&root_scope_bytes)?;

    if root_rhex.is_empty() {
        bail!("Bootstrap root_scope.rchain is empty");
    }
    if root_rhex[0].intent.rt != "lattice:genesis" {
        bail!(
            "Bootstrap root_scope.rchain must start with lattice:genesis (found '{}')",
            root_rhex[0].intent.rt
        );
    }
    for (idx, r) in root_rhex.iter().enumerate() {
        if r.context.is_none() {
            bail!("Bootstrap root_scope.rchain record #{idx} is missing context");
        }
    }

    // Verify signatures, quorum/observer rules, and replay policies/ushers/keys/subscopes
    let empty_trans = TransformRegistry::new();
    let mut root_scope = Scope::walk_rhex(
        &"".to_string(),
        genesis_key,
        &root_rhex,
        &empty_trans,
        config.verbose,
    )?;
    root_scope.head = root_rhex.last().map(|r| r.calc_curr());

    // Torch {path}/scopes and {path}/usher_map.cbor only after bootstrap chain verifies
    if Path::new(&scope_path).exists() {
        fs::remove_dir_all(&scope_path)?;
    }
    if Path::new(&usher_map_out).exists() {
        fs::remove_file(&usher_map_out)?;
    }
    fs::create_dir_all(&scope_path)?;

    let ushers = lattice::usher::map::disk_from(&usher_map_in);
    lattice::usher::map::disk_to(&usher_map_out, ushers);

    Rhex::chain_to_disk(&format!("{}-root-/", &config.scopes), &root_rhex)?;
    fs::write(format!("{}-root-.rchain", &config.scopes), &root_scope_bytes)?;

    let mut lattice = lattice::Lattice::new();
    lattice.add_scope(&root_scope);
    Ok(lattice)
}
