use std::collections::HashSet;

use anyhow::{Result, bail};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use blobstore::BlobStore;
use lattice::{
    Lattice, Rhex,
    rhex::{check::CheckStatus, data::RhexData, intent::RhexIntent},
};
use serde::{Deserialize, Serialize};
use tokio::sync::RwLock;
use transform::{
    context::{TransformContext, TransformHostBuffers, TransformInput},
    descriptor::{DescriptorAction, TransformDescriptor},
    output::TransformOutput,
    package::TransformPackage,
    registry::TransformRegistry,
};

use crate::{config::UsherIrohConfig, log};

fn rt_matches(pattern: &str, rt: &str) -> bool {
    if pattern == "*" || pattern == rt {
        return true;
    }
    if let Some(prefix) = pattern.strip_suffix(":*") {
        return rt.split(':').next() == Some(prefix);
    }
    false
}

fn scope_dir_for(scopes_root: &str, scope: &str) -> String {
    let dir = if scope.is_empty() { "-root-" } else { scope };
    format!("{scopes_root}{dir}/")
}

fn collect_scope_inputs(
    descriptor: &TransformDescriptor,
    trigger_scope: &str,
    config: &UsherIrohConfig,
) -> Vec<(String, Vec<Rhex>)> {
    let mut out = Vec::new();
    for (scope_pat, rts) in &descriptor.input {
        let resolved_scope = if scope_pat == "*" {
            trigger_scope.to_string()
        } else {
            scope_pat.replace("<mount>", trigger_scope)
        };
        let dir = scope_dir_for(&config.scopes, &resolved_scope);
        let Ok(chain) = Rhex::chain_from_disk(&dir) else {
            continue;
        };
        let filtered: Vec<Rhex> = chain
            .into_iter()
            .filter(|r| rts.iter().any(|pat| rt_matches(pat, &r.intent.rt)))
            .collect();
        out.push((resolved_scope, filtered));
    }
    out
}

pub fn fire_transforms(
    rhex: &Rhex,
    trans_reg: &TransformRegistry,
    action: DescriptorAction,
    config: &UsherIrohConfig,
) -> Result<(CheckStatus, Vec<(RhexIntent, Vec<u8>)>)> {
    let Some(action_set) = trans_reg.triggers.get(&action) else {
        return Ok((CheckStatus::Success, vec![]));
    };

    let mut matched_hashes: Vec<[u8; 32]> = Vec::new();
    let mut seen: HashSet<[u8; 32]> = HashSet::new();

    for scope_key in ["*", rhex.intent.scope.as_str()] {
        if let Some(rt_map) = action_set.get(scope_key) {
            for (rt_pat, hashes) in rt_map {
                if rt_matches(rt_pat, &rhex.intent.rt) {
                    for h in hashes {
                        if seen.insert(*h) {
                            matched_hashes.push(*h);
                        }
                    }
                }
            }
        }
    }

    if matched_hashes.is_empty() {
        return Ok((CheckStatus::Success, vec![]));
    }

    let mut output_intents = Vec::new();
    for hash in matched_hashes {
        let Some(entry) = trans_reg.registry.get(&hash) else {
            continue;
        };
        let scope_data = collect_scope_inputs(&entry.descriptor, &rhex.intent.scope, config);
        let input = TransformInput {
            rhex: rhex.clone(),
            scope_data,
        };
        let cbor = input.to_vec()?;
        let mut host = TransformHostBuffers::default();
        let mut ctx = TransformContext::with_host(&cbor, &mut host);
        let result = (entry.entry.entry)(&mut ctx);

        if result != 0 {
            if let Some(err_bytes) = host.output
                && let Ok(errs) = TransformOutput::from_slice(&err_bytes)
                && !errs.fatal_error()
            {
                continue;
            }
            return Ok((
                CheckStatus::InteractionAborted {
                    transform: entry.descriptor.name.clone(),
                    exitcode: result as usize,
                },
                vec![],
            ));
        }

        if let Some(out_bytes) = host.output {
            let oi = TransformOutput::from_slice(&out_bytes)?;
            if let Some(intents) = oi.outbound_intents {
                for intent in intents {
                    output_intents.push((intent, Vec::new()));
                }
            }
            if let Some(records) = oi.outbound_records {
                for rec in records {
                    output_intents.push((rec.intent, rec.data));
                }
            }
        }
    }

    Ok((CheckStatus::Success, output_intents))
}

#[derive(Debug, Deserialize)]
pub struct TransformInstallReq {
    #[serde(default)]
    pub alias: Option<String>,
    #[serde(default)]
    pub scope: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub mount: String,
    #[serde(default)]
    pub expected_hash: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct TransformUnloadReq {
    pub hash: String,
}

#[derive(Debug, Serialize)]
pub struct TransformInfo {
    pub name: String,
    pub version: String,
    pub hash_hex: String,
    pub trigger: (String, String),
}

fn decode_hash_32(s: &str) -> Result<[u8; 32]> {
    let t = s.trim();
    if t.len() == 64 && t.chars().all(|c| c.is_ascii_hexdigit()) {
        let b = hex::decode(t)?;
        return b
            .try_into()
            .map_err(|_| anyhow::anyhow!("Expected 32-byte hex hash"));
    }
    let b = URL_SAFE_NO_PAD.decode(t)?;
    b.try_into()
        .map_err(|_| anyhow::anyhow!("Expected 32-byte base64url hash"))
}


async fn resolve_rhex_target_bytes(
    uri: &str,
    config: &UsherIrohConfig,
    lattice: &Lattice,
    blob_store: &std::sync::Arc<RwLock<BlobStore>>,
) -> Result<Vec<u8>> {
    let trimmed = uri.trim().strip_prefix("lattice://").or_else(|| uri.trim().strip_prefix("rhex://")).unwrap_or(uri.trim());
    let (scope_raw, item_raw) = trimmed
        .split_once('/')
        .ok_or_else(|| anyhow::anyhow!("Invalid lattice:// target URI '{uri}'; expected lattice://scope/@alias"))?;
    let target_scope = scope_raw.trim();
    let item = item_raw.trim();

    let scope_obj = lattice
        .scopes
        .get(target_scope)
        .ok_or_else(|| anyhow::anyhow!("Target scope '{target_scope}' not found"))?;

    let target_curr = if let Some(alias) = item.strip_prefix('@') {
        *scope_obj
            .aliases
            .get(alias)
            .ok_or_else(|| anyhow::anyhow!("Alias '@{alias}' not found in scope '{target_scope}'"))?
    } else if let Some(alias_hit) = scope_obj.aliases.get(item) {
        *alias_hit
    } else {
        decode_hash_32(item)?
    };

    let dir = scope_dir_for(&config.scopes, target_scope);
    let chain = Rhex::chain_from_disk(&dir)?;
    let rec = chain
        .into_iter()
        .find(|r| r.curr == Some(target_curr))
        .ok_or_else(|| anyhow::anyhow!("Target Rhex not found in '{target_scope}'"))?;

    match RhexData::from_slice(&rec.data)
        .map_err(|e| anyhow::anyhow!("Invalid target RhexData: {e}"))?
    {
        RhexData::Binary(bytes) => Ok(bytes),
        RhexData::BlobRef { hash, .. } => {
            let now_ms = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);
            blob_store
                .write()
                .await
                .get_blob_range_in_scope(target_scope, &hash, 0, None, now_ms)?
                .ok_or_else(|| anyhow::anyhow!("Target blob not found in '{target_scope}'"))
        }
        _ => bail!("Target record does not contain Binary or BlobRef"),
    }
}

pub async fn handle_transform_request(
    rhex: &Rhex,
    config: &UsherIrohConfig,
    lattice: &Lattice,
    trans_reg: &mut TransformRegistry,
    blob_store: &std::sync::Arc<RwLock<BlobStore>>,
    self_sigil: &[u8; 10],
) -> Result<Vec<Rhex>> {
    if &rhex.intent.author != self_sigil {
        bail!(
            "Unauthorized transform operator request from {}",
            lattice::rhex::signature::format_sigil(&rhex.intent.author)
        );
    }

    let mut reply = Rhex::reply_to(rhex, &"".to_string(), &None, &RhexData::None)?;
    match rhex.intent.rt.as_str() {
        "request:transform_install" => {
            let rd = RhexData::from_slice(&rhex.data)
                .map_err(|e| anyhow::anyhow!("Invalid transform_install data: {e}"))?;
            let req: TransformInstallReq = match rd {
                RhexData::Binary(b) => cbor2::from_slice(&b)?,
                RhexData::Json(b) => serde_json::from_slice(&b)?,
                _ => bail!("Expected Binary or Json payload for request:transform_install"),
            };

            let pkg = if let Some(alias) = req.alias.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                let target_scope = req.scope.as_deref().unwrap_or(&rhex.intent.scope);
                let scope_obj = lattice
                    .scopes
                    .get(target_scope)
                    .ok_or_else(|| anyhow::anyhow!("Scope '{target_scope}' not found"))?;
                let target_curr = scope_obj
                    .aliases
                    .get(alias)
                    .ok_or_else(|| anyhow::anyhow!("Alias '{alias}' not found in scope '{target_scope}'"))?;
                let dir = scope_dir_for(&config.scopes, target_scope);
                let chain = Rhex::chain_from_disk(&dir)?;
                let rec = chain
                    .into_iter()
                    .find(|r| r.curr == Some(*target_curr))
                    .ok_or_else(|| anyhow::anyhow!("Aliased Rhex not found on disk"))?;
                match RhexData::from_slice(&rec.data)
                    .map_err(|e| anyhow::anyhow!("Invalid aliased RhexData: {e}"))?
                {
                    RhexData::Binary(bytes) => TransformPackage::from_slice(&bytes)?,
                    RhexData::BlobRef { hash, .. } => {
                        let now_ms = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map(|d| d.as_millis() as u64)
                            .unwrap_or(0);
                        let bytes = blob_store
                            .write()
                            .await
                            .get_blob_range_in_scope(target_scope, &hash, 0, None, now_ms)?
                            .ok_or_else(|| anyhow::anyhow!("Transform blob not found in scope"))?;
                        TransformPackage::from_slice(&bytes)?
                    }
                    _ => bail!("Aliased record does not contain Binary or BlobRef TransformPackage"),
                }
            } else if let Some(name) = req.name.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                let full_path = format!("{}{}.trans", config.trans_store, name);
                TransformPackage::disk_get(full_path)?
            } else {
                bail!("Provide either `alias` or `name` to install a transform");
            };

            let mount = if req.mount.trim().is_empty() {
                rhex.intent.scope.as_str()
            } else {
                req.mount.trim()
            };

            let installed_hash = if !pkg.binary.is_empty() {
                if let Some(exp_str) = req.expected_hash.as_deref().filter(|s| !s.trim().is_empty()) {
                    let expected = decode_hash_32(exp_str)?;
                    if pkg.descriptor.hash != expected {
                        bail!("Transform expected_hash mismatch");
                    }
                }
                trans_reg.add_transform_from_package(pkg, mount)?
            } else {
                let target = pkg
                    .resolve_target_for_host()
                    .ok_or_else(|| {
                        anyhow::anyhow!(
                            "No TransformPackage target for host platform '{}'",
                            transform::package::current_platform_key()
                        )
                    })?
                    .clone();
                if let Some(exp_str) = req.expected_hash.as_deref().filter(|s| !s.trim().is_empty()) {
                    let expected = decode_hash_32(exp_str)?;
                    if target.hash != expected {
                        bail!("Transform target expected_hash mismatch");
                    }
                }
                let bin_bytes = resolve_rhex_target_bytes(
                    &target.uri,
                    config,
                    lattice,
                    blob_store,
                )
                .await?;
                trans_reg.add_transform_with_binary(pkg.descriptor, &bin_bytes, target.hash, mount)?
            };
            log::ok(
                "transform",
                format!("installed {} on mount '{}'", hex::encode(&installed_hash[..6]), mount),
            );
            let data = RhexData::Binary(cbor2::to_canonical_vec(&hex::encode(installed_hash))?);
            reply.intent.rt = "response:transform_install".to_string();
            reply.data = data.to_vec()?;
            reply.intent.data_hash = Some(data.get_data_hash());
            Ok(vec![reply])
        }
        "request:transform_unload" => {
            let rd = RhexData::from_slice(&rhex.data)
                .map_err(|e| anyhow::anyhow!("Invalid transform_unload data: {e}"))?;
            let req: TransformUnloadReq = match rd {
                RhexData::Binary(b) => cbor2::from_slice(&b)?,
                RhexData::Json(b) => serde_json::from_slice(&b)?,
                _ => bail!("Expected Binary or Json payload for request:transform_unload"),
            };
            let hash = decode_hash_32(&req.hash)?;
            let removed = trans_reg.remove_transform(hash);
            let data = RhexData::Binary(cbor2::to_canonical_vec(&removed)?);
            reply.intent.rt = "response:transform_unload".to_string();
            reply.data = data.to_vec()?;
            reply.intent.data_hash = Some(data.get_data_hash());
            Ok(vec![reply])
        }
        "request:transform_list" => {
            let list: Vec<TransformInfo> = trans_reg
                .list_descriptors()
                .into_iter()
                .map(|d| TransformInfo {
                    name: d.name,
                    version: d.version,
                    hash_hex: hex::encode(d.hash),
                    trigger: d.trigger,
                })
                .collect();
            let data = RhexData::Binary(cbor2::to_canonical_vec(&list)?);
            reply.intent.rt = "response:transform_list".to_string();
            reply.data = data.to_vec()?;
            reply.intent.data_hash = Some(data.get_data_hash());
            Ok(vec![reply])
        }
        _ => Ok(vec![]),
    }
}
