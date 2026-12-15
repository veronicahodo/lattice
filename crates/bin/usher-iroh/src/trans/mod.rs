use lattice::util::log;
use std::collections::HashSet;

use anyhow::{Result, bail};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use lattice::blobstore::BlobStore;
use key::enclave::Enclave;
use lattice::{
    Lattice, Rhex,
    rhex::{check::CheckStatus, data::RhexData, intent::RhexIntent, rt_structs::data::RtRecordData},
};
use serde::{Deserialize, Serialize};
use tokio::sync::RwLock;
use transform::{
    context::TransformInput,
    descriptor::{DescriptorAction, TransformDescriptor},
    output::TransformOutput,
    package::{
        TransformApproval, TransformApprovalDecision, TransformPackage, TransformTrust,
    },
    registry::TransformRegistry,
};

use crate::{config::UsherIrohConfig};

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
    if !config.enable_transforms {
        return Ok((CheckStatus::Success, vec![]));
    }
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
        let (result, out_opt) = match trans_reg.execute(&hash, &cbor) {
            Ok(res) => res,
            Err(e) => {
                log::warn(
                    "transform",
                    format!(
                        "Wasm transform '{}' trapped or exceeded resource limits: {e}",
                        entry.descriptor.name
                    ),
                );
                return Ok((
                    CheckStatus::InteractionAborted {
                        transform: entry.descriptor.name.clone(),
                        exitcode: 1,
                    },
                    vec![],
                ));
            }
        };

        if result != 0 {
            if let Some(err_bytes) = out_opt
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

        if let Some(out_bytes) = out_opt {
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
    pub uri: Option<String>,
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

fn parse_approval_record(
    rec: &Rhex,
    scope_name: &str,
    enclave: &Enclave,
) -> Option<TransformApproval> {
    let rd = RhexData::from_slice(&rec.data).ok()?;
    if rec.intent.rt == "transform:approve" {
        match rd {
            RhexData::Json(b) => serde_json::from_slice::<TransformApproval>(&b).ok(),
            RhexData::Binary(b) => cbor2::from_slice::<TransformApproval>(&b)
                .ok()
                .or_else(|| serde_json::from_slice::<TransformApproval>(&b).ok()),
            _ => None,
        }
    } else if rec.intent.rt == "record:data" {
        let rt_data = RtRecordData::from_rhex_data(&rd).ok()?;
        let (_pk, val) = rt_data.decrypt_with_enclave(enclave, Some(scope_name)).ok()?;
        serde_json::from_value::<TransformApproval>(val)
            .ok()
            .filter(|a| a.address.is_some() || a.key.is_some())
    } else {
        None
    }
}

fn address_matches(rule_addr: &str, pkg: &TransformPackage, requested_address: Option<&str>) -> bool {
    let rule = rule_addr.trim();
    if rule.is_empty() {
        return false;
    }
    if let Some(req) = requested_address
        && req.trim().eq_ignore_ascii_case(rule)
    {
        return true;
    }
    if !pkg.descriptor.src.is_empty() && pkg.descriptor.src.trim().eq_ignore_ascii_case(rule) {
        return true;
    }
    let hex_hash = hex::encode(pkg.descriptor.hash);
    if rule.eq_ignore_ascii_case(&hex_hash) {
        return true;
    }
    if let Some((_, tail)) = rule.rsplit_once('/')
        && tail.eq_ignore_ascii_case(&hex_hash)
    {
        return true;
    }
    false
}

/// Evaluates `transform:approve` (and encrypted `record:data`) rules stored in the node's
/// personal scopes (`sigil.<self_sigil>.*`). Returns `Some((decision, requires_valid_sig))`.
fn resolve_personal_approval(
    pkg: &TransformPackage,
    config: &UsherIrohConfig,
    enclave: &Enclave,
    self_sigil: &[u8; 10],
    requested_address: Option<&str>,
) -> Option<(TransformApprovalDecision, bool)> {
    let prefix = format!(
        "sigil.{}.",
        key::Key::format_sigil_10(self_sigil).to_lowercase()
    );
    let Ok(entries) = std::fs::read_dir(&config.scopes) else {
        return None;
    };

    let mut scope_dirs: Vec<(String, std::path::PathBuf)> = entries
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_dir())
        .filter_map(|e| {
            let name = e.file_name().to_str()?.to_string();
            if name.starts_with(&prefix) {
                Some((name, e.path()))
            } else {
                None
            }
        })
        .collect();
    scope_dirs.sort_by(|a, b| a.0.cmp(&b.0));

    let mut latest_match: Option<(TransformApprovalDecision, bool)> = None;
    for (scope_name, dir) in scope_dirs {
        let dir_str = format!("{}/", dir.display());
        let Ok(chain) = Rhex::chain_from_disk(&dir_str) else {
            continue;
        };
        for rec in chain {
            if &rec.intent.author != self_sigil {
                continue;
            }
            let Some(approval) = parse_approval_record(&rec, &scope_name, enclave) else {
                continue;
            };
            if let Some(addr) = approval.address.as_deref()
                && address_matches(addr, pkg, requested_address)
            {
                latest_match = Some((approval.decision, false));
                continue;
            }
            if let Some(k) = approval.key.as_deref()
                && let Some(rule_sigil) = key::Key::parse_sigil_10(k)
                && pkg.publisher_sigil == Some(rule_sigil)
            {
                latest_match = Some((approval.decision, true));
            }
        }
    }
    latest_match
}

pub fn verify_package_trust(
    pkg: &TransformPackage,
    config: &UsherIrohConfig,
    personal: Option<(&Enclave, &[u8; 10])>,
    requested_address: Option<&str>,
) -> Result<()> {
    let trust = pkg.verify_publisher_signature(&config.trusted_transform_publishers);
    if let TransformTrust::Tampered(reason) = &trust {
        bail!("Refusing tampered transform '{}': {reason}", pkg.descriptor.name);
    }

    if let Some((enclave, self_sigil)) = personal
        && let Some((decision, requires_sig)) =
            resolve_personal_approval(pkg, config, enclave, self_sigil, requested_address)
    {
        match decision {
            TransformApprovalDecision::Deny => {
                bail!(
                    "Refusing transform '{}' denied by personal transform:approve rule",
                    pkg.descriptor.name
                );
            }
            TransformApprovalDecision::Allow => {
                if !requires_sig || (pkg.publisher_sigil.is_some() && pkg.signature.is_some()) {
                    log::ok(
                        "transform",
                        format!(
                            "approved '{}' via personal scope transform:approve",
                            pkg.descriptor.name
                        ),
                    );
                    return Ok(());
                }
            }
        }
    }

    match trust {
        TransformTrust::TrustedVerified(sigil) => {
            log::ok(
                "transform",
                format!(
                    "verified publisher 💠{} for '{}'",
                    key::Key::format_sigil_10(&sigil).to_lowercase(),
                    pkg.descriptor.name
                ),
            );
            Ok(())
        }
        TransformTrust::Tampered(reason) => {
            bail!("Refusing tampered transform '{}': {reason}", pkg.descriptor.name);
        }
        TransformTrust::Unverified(reason) => {
            log::warn(
                "transform",
                format!(
                    "unverified transform '{}': {reason}",
                    pkg.descriptor.name
                ),
            );
            if config.allow_unverified_transforms {
                Ok(())
            } else {
                bail!(
                    "Approval required for transform '{}' ({reason}); write a `transform:approve` record to your personal scope or pass --allow-unverified-transforms",
                    pkg.descriptor.name
                );
            }
        }
    }
}

async fn resolve_rhex_target_bytes(
    uri: &str,
    config: &UsherIrohConfig,
    lattice: &Lattice,
    blob_store: &std::sync::Arc<RwLock<BlobStore>>,
) -> Result<Vec<u8>> {
    let raw_trimmed = uri.trim();
    if raw_trimmed.get(..7).is_some_and(|p| p.eq_ignore_ascii_case("rhex://")) {
        bail!("Invalid URI '{uri}': 'rhex://' is no longer valid; use 'lattice://' or omit the scheme");
    }
    let trimmed = raw_trimmed
        .strip_prefix("lattice://")
        .unwrap_or(raw_trimmed);
    let (scope_raw, item_raw) = trimmed
        .split_once('/')
        .ok_or_else(|| anyhow::anyhow!("Invalid target URI '{uri}'; expected [lattice://]scope/@alias"))?;
    let target_scope = scope_raw.trim();
    let item = item_raw.trim();

    let scope_obj = lattice
        .scopes
        .get(target_scope)
        .ok_or_else(|| anyhow::anyhow!("Target scope '{target_scope}' not found"))?;

    let target_curr = if let Some(alias) = item.strip_prefix('@') {
        let key = alias.to_ascii_lowercase();
        match scope_obj.aliases.get(&key).or_else(|| scope_obj.aliases.get(alias)) {
            Some(addr) => *addr,
            None if key == "latest" => scope_obj
                .head
                .ok_or_else(|| anyhow::anyhow!("Alias '@latest' not found and scope '{target_scope}' has no head"))?,
            None => bail!("Alias '@{alias}' not found in scope '{target_scope}'"),
        }
    } else if let Some(alias_hit) = scope_obj.aliases.get(item) {
        *alias_hit
    } else {
        decode_hash_32(item)?
    };

    if !Rhex::is_valid_scope_name(target_scope) {
        bail!("Invalid target scope '{target_scope}'");
    }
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
    enclave: &Enclave,
    self_sigil: &[u8; 10],
) -> Result<Vec<Rhex>> {
    if !config.enable_transforms {
        bail!("Transforms are disabled on this node (enable_transforms = false)");
    }
    if &rhex.intent.author != self_sigil {
        bail!(
            "Unauthorized transform operator request from {}",
            lattice::rhex::signature::format_sigil(&rhex.intent.author)
        );
    }

    let mut reply = Rhex::reply_to(rhex, &"".to_string(), &None, &RhexData::None)?;
    match rhex.intent.rt.as_str() {
        "request:transform.install" => {
            let rd = RhexData::from_slice(&rhex.data)
                .map_err(|e| anyhow::anyhow!("Invalid transform.install data: {e}"))?;
            let req: TransformInstallReq = match rd {
                RhexData::Binary(b) => cbor2::from_slice(&b)?,
                RhexData::Json(b) => serde_json::from_slice(&b)?,
                _ => bail!("Expected Binary or Json payload for request:transform.install"),
            };

            let (parsed_uri_scope, parsed_uri_id) = if let Some(uri_str) =
                req.uri.as_deref().map(str::trim).filter(|s| !s.is_empty())
            {
                let parsed = lattice::rhex::rt_structs::swarm::parse_lattice_uri(uri_str)?;
                (Some(parsed.scope), parsed.id)
            } else {
                (None, None)
            };

            let eff_alias = parsed_uri_id
                .as_deref()
                .or_else(|| req.alias.as_deref().map(str::trim).filter(|s| !s.is_empty()));
            let eff_scope = parsed_uri_scope.as_deref().or_else(|| req.scope.as_deref());

            let pkg = if let Some(alias) = eff_alias {
                let target_scope = eff_scope.unwrap_or(&rhex.intent.scope);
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
            } else if let Some(name) = req.name.as_deref().map(str::trim).filter(|s| !s.is_empty())
            {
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

            verify_package_trust(
                &pkg,
                config,
                Some((enclave, self_sigil)),
                req.uri.as_deref(),
            )?;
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
                let bin_bytes =
                    resolve_rhex_target_bytes(&target.uri, config, lattice, blob_store).await?;
                trans_reg.add_transform_with_binary(pkg.descriptor, &bin_bytes, target.hash, mount)?
            };
            log::ok(
                "transform",
                format!(
                    "installed {} on mount '{}'",
                    hex::encode(&installed_hash[..6]),
                    mount
                ),
            );
            let data = RhexData::Binary(cbor2::to_canonical_vec(&hex::encode(installed_hash))?);
            reply.intent.rt = "response:transform.install".to_string();
            reply.data = data.to_vec()?;
            reply.intent.data_hash = Some(data.get_data_hash());
            Ok(vec![reply])
        }
        "request:transform.unload" => {
            let rd = RhexData::from_slice(&rhex.data)
                .map_err(|e| anyhow::anyhow!("Invalid transform.unload data: {e}"))?;
            let req: TransformUnloadReq = match rd {
                RhexData::Binary(b) => cbor2::from_slice(&b)?,
                RhexData::Json(b) => serde_json::from_slice(&b)?,
                _ => bail!("Expected Binary or Json payload for request:transform.unload"),
            };
            let hash = decode_hash_32(&req.hash)?;
            let removed = trans_reg.remove_transform(hash);
            let data = RhexData::Binary(cbor2::to_canonical_vec(&removed)?);
            reply.intent.rt = "response:transform.unload".to_string();
            reply.data = data.to_vec()?;
            reply.intent.data_hash = Some(data.get_data_hash());
            Ok(vec![reply])
        }
        "request:transform.list" => {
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
            reply.intent.rt = "response:transform.list".to_string();
            reply.data = data.to_vec()?;
            reply.intent.data_hash = Some(data.get_data_hash());
            Ok(vec![reply])
        }
        _ => Ok(vec![]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use key::enclave::Enclave;
    use transform::descriptor::DescriptorAction;

    #[test]
    fn non_actor_node_disables_transforms() {
        let cfg = UsherIrohConfig::new();
        assert!(!cfg.enable_transforms);
        let reg = TransformRegistry::new();
        let r = Rhex::new();
        let (st, out) = fire_transforms(&r, &reg, DescriptorAction::Validate, &cfg).unwrap();
        assert_eq!(st, CheckStatus::Success);
        assert!(out.is_empty());
    }

    #[test]
    fn verify_package_trust_enforces_trusted_unverified_and_tampered() {
        let dir = std::env::temp_dir().join(format!("lattice_trans_trust_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path_str = dir.to_string_lossy().to_string();

        let mut enc = Enclave::new(Some(&path_str));
        let k = enc.generate(Some("comm".to_string()), None, None).unwrap();
        let pub_sigil = k.sigil_bytes();

        let bin = b"\x00asm\x01\x00\x00\x00".to_vec();
        let desc = TransformDescriptor {
            name: "thumb".to_string(),
            src: "lattice://transforms.media.thumb/@1.0.0".to_string(),
            version: "1.0.0".to_string(),
            action: DescriptorAction::Validate,
            trigger: ("*".to_string(), "*".to_string()),
            input: vec![],
            output: vec![],
            hash: *blake3::hash(&bin).as_bytes(),
        };
        let mut pkg = TransformPackage::new(desc, bin);

        let mut cfg = UsherIrohConfig::new();
        cfg.trusted_transform_publishers = vec![pub_sigil];

        // Unsigned -> rejected unless allow_unverified_transforms
        assert!(verify_package_trust(&pkg, &cfg, None, None).is_err());
        cfg.allow_unverified_transforms = true;
        assert!(verify_package_trust(&pkg, &cfg, None, None).is_ok());
        cfg.allow_unverified_transforms = false;

        // Signed by trusted publisher -> accepted
        pkg.sign_with_enclave(&enc, &pub_sigil).unwrap();
        assert!(verify_package_trust(&pkg, &cfg, None, None).is_ok());

        // Tampered -> always rejected even with allow_unverified_transforms
        let mut tampered = pkg.clone();
        tampered.descriptor.name = "evil".to_string();
        cfg.allow_unverified_transforms = true;
        assert!(verify_package_trust(&tampered, &cfg, None, None).is_err());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
