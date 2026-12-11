use std::sync::Arc;

use anyhow::{Result, bail};
use lattice::blobstore::BlobStore;
use lattice::comms::blob::{BlobCapClaims, BlobCapToken, DEFAULT_BLOB_TOKEN_TTL_MS};
use key::enclave::Enclave;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use lattice::{
    Lattice,
    Rhex,
    rhex::{
        data::RhexData,
        rt_structs::{
            request::RtRequestBlob,
            swarm::{NodeScopeRole, NodeStatusReport},
            usher::UsherRole,
        },
    },
};
use tokio::sync::RwLock;

use crate::config::UsherIrohConfig;

pub mod head;
pub mod policy;
pub mod rhex;

pub async fn process_request(
    remote_pk: iroh::PublicKey,
    lattice: &Lattice,
    rhex: &Rhex,
    config: &UsherIrohConfig,
    enclave: &Enclave,
    blob_store: &Arc<RwLock<BlobStore>>,
    storage: &crate::storage::StorageRuntime,
) -> Result<Vec<Rhex>> {
    if !Rhex::is_valid_scope_name(&rhex.intent.scope) {
        bail!("Invalid scope name '{}'", rhex.intent.scope);
    }
    let mut response_rhex = Rhex::reply_to(rhex, &"".to_string(), &None, &RhexData::None)?;

    if rhex.intent.rt == "query:heads" {
        let now_gt = time::get_current_time();
        let self_pk = iroh::PublicKey::from_bytes(&config.usher_key)?;
        let self_sigil = enclave
            .sigil_for_iroh(&self_pk)
            .unwrap_or_else(|_| lattice::rhex::signature::sigil_bytes_for_pk(self_pk.as_bytes()));
        let is_swarm_member = if rhex.intent.author == self_sigil
            || remote_pk == self_pk
            || enclave.has_sigil(&rhex.intent.author)
        {
            true
        } else if let Some(sw) = lattice.scopes.get(&config.swarm_scope).or_else(|| lattice.scopes.get("")) {
            let in_groups = sw
                .member_of_at(&rhex.intent.author, &now_gt)
                .map(|g| !g.is_empty())
                .unwrap_or(false);
            let is_active_usher = sw
                .ushers_at(now_gt)
                .map(|m| m.values().any(|um| um.contains_key(&remote_pk)))
                .unwrap_or(false);
            in_groups || is_active_usher
        } else {
            false
        };
        if !is_swarm_member {
            bail!("Unauthorized query:heads — requester is not a swarm member");
        }
        let heads = head::request_heads(rhex, lattice)?;
        let data = RhexData::Binary(cbor2::to_canonical_vec(&heads)?);
        response_rhex.intent.rt = "response:heads".to_string();
        response_rhex.intent.schema = Some("lattice://schema.response.heads/@0".to_string());
        response_rhex.data = data.to_vec()?;
        response_rhex.intent.data_hash = Some(data.get_data_hash());
        return Ok(vec![response_rhex]);
    }

    if rhex.intent.rt == "swarm:node.status" {
        let now_gt = time::get_current_time();
        let self_pk = iroh::PublicKey::from_bytes(&config.usher_key)?;
        let self_sigil = enclave
            .sigil_for_iroh(&self_pk)
            .unwrap_or_else(|_| lattice::rhex::signature::sigil_bytes_for_pk(self_pk.as_bytes()));

        let is_swarm_member = if rhex.intent.author == self_sigil
            || remote_pk == self_pk
            || enclave.has_sigil(&rhex.intent.author)
        {
            true
        } else if let Some(sw) = lattice.scopes.get(&config.swarm_scope).or_else(|| lattice.scopes.get("")) {
            let in_groups = sw
                .member_of_at(&rhex.intent.author, &now_gt)
                .map(|g| !g.is_empty())
                .unwrap_or(false);
            let is_active_usher = sw
                .ushers_at(now_gt)
                .map(|m| m.values().any(|um| um.contains_key(&remote_pk)))
                .unwrap_or(false);
            in_groups || is_active_usher
        } else {
            false
        };
        if !is_swarm_member {
            bail!("Unauthorized query:node_status — requester is not a swarm member");
        }

        let m = storage.metrics.read().await.clone();
        let mut scopes_out = Vec::new();
        for (sc_name, sc) in &lattice.scopes {
            let role_opt = if sc.is_mirror_only(&self_pk, now_gt) {
                Some("mirror".to_string())
            } else if let Ok(ushers) = sc.ushers_at(now_gt) {
                if ushers.get(&UsherRole::Actor).is_some_and(|u| u.contains_key(&self_pk)) {
                    Some("actor".to_string())
                } else if ushers.get(&UsherRole::Quorum).is_some_and(|u| u.contains_key(&self_pk)) {
                    Some("quorum".to_string())
                } else if ushers.get(&UsherRole::Mirror).is_some_and(|u| u.contains_key(&self_pk)) {
                    Some("mirror".to_string())
                } else {
                    None
                }
            } else {
                None
            };
            if let Some(role) = role_opt {
                scopes_out.push(NodeScopeRole {
                    scope: sc_name.clone(),
                    role,
                });
            }
        }
        scopes_out.sort_by(|a, b| a.scope.cmp(&b.scope));

        let report = NodeStatusReport {
            sigil: format!("💠{}", key::Key::format_sigil_10(&self_sigil)),
            node_id: URL_SAFE_NO_PAD.encode(self_pk.as_bytes()),
            medium: m.medium,
            diskless: m.diskless,
            allocation: m.allocation,
            shared_quota_bytes: m.shared_quota_bytes,
            used_bytes: m.used_bytes,
            scopes: scopes_out,
        };
        let data = RhexData::Json(serde_json::to_vec(&report)?);
        response_rhex.intent.rt = "response:node.status".to_string();
        response_rhex.intent.schema = Some("lattice://schema.response.node_status/@0".to_string());
        response_rhex.data = data.to_vec()?;
        response_rhex.intent.data_hash = Some(data.get_data_hash());
        return Ok(vec![response_rhex]);
    }

    let scope = lattice
        .scopes
        .get(&rhex.intent.scope)
        .ok_or_else(|| anyhow::anyhow!("We don't have this scope"))?;

    let scope_name_dir = match scope.name.as_str() {
        "" => "-root-".to_string(),
        _ => scope.name.clone(),
    };

    let response = match rhex.intent.rt.as_str() {
        "query:rhex" => {
            rhex::request_rhex(
                rhex,
                &format!("{}{}/", config.scopes, scope_name_dir),
                scope,
            )?
        }
        "query:blob.token" => {
            let rd = RhexData::from_slice(&rhex.data)
                .map_err(|e| anyhow::anyhow!("Invalid query:blob_token data: {e}"))?;
            let req = match rd {
                RhexData::Binary(b) => RtRequestBlob::from_slice(&b)?,
                RhexData::Json(j) => serde_json::from_slice::<RtRequestBlob>(&j)?,
                _ => bail!("Expected Binary or Json payload for query:blob_token"),
            };
            let meta = blob_store
                .read()
                .await
                .blob_meta_in_scope(&rhex.intent.scope, &req.hash)?
                .ok_or_else(|| anyhow::anyhow!("Blob not found in scope"))?;
            let now_ms = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);
            let claims = BlobCapClaims {
                scope: rhex.intent.scope.clone(),
                hash: meta.hash_hex.as_bytes().get(..0).map(|_| req.hash).unwrap_or(req.hash),
                grantee: *remote_pk.as_bytes(),
                issued_by: config.usher_key,
                iat: now_ms,
                exp: now_ms.saturating_add(DEFAULT_BLOB_TOKEN_TTL_MS),
            };
            let token = BlobCapToken::sign_with_enclave(claims, enclave)?;
            let data = RhexData::Binary(cbor2::to_canonical_vec(&token)?);
            response_rhex.intent.rt = "response:blob.token".to_string();
            response_rhex.intent.schema = Some("lattice://schema.response.blob_token/@0".to_string());
            response_rhex.data = data.to_vec()?;
            response_rhex.intent.data_hash = Some(data.get_data_hash());
            vec![response_rhex]
        }
        "query:blob" => {
            let rd = RhexData::from_slice(&rhex.data)
                .map_err(|e| anyhow::anyhow!("Invalid query:blob data: {e}"))?;
            let req = match rd {
                RhexData::Binary(b) => RtRequestBlob::from_slice(&b)?,
                RhexData::Json(j) => serde_json::from_slice::<RtRequestBlob>(&j)?,
                _ => bail!("Expected Binary or Json payload for query:blob"),
            };
            let now_ms = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);
            let bytes = blob_store
                .write()
                .await
                .get_blob_range_in_scope(&rhex.intent.scope, &req.hash, req.offset, req.len, now_ms)?
                .ok_or_else(|| anyhow::anyhow!("Blob not found"))?;
            let data = RhexData::Binary(bytes);
            response_rhex.intent.rt = "response:blob".to_string();
            response_rhex.intent.schema = Some("lattice://schema.response.blob/@0".to_string());
            response_rhex.data = data.to_vec()?;
            response_rhex.intent.data_hash = Some(data.get_data_hash());
            vec![response_rhex]
        }
        "query:policy" => {
            let policy = policy::request_policy(rhex, scope)?;
            let data = RhexData::Binary(policy.to_vec()?);
            response_rhex.intent.rt = "response:policy".to_string();
            response_rhex.intent.schema = Some("lattice://schema.response.policy/@0".to_string());
            response_rhex.data = data.to_vec()?;
            response_rhex.intent.data_hash = Some(data.get_data_hash());
            vec![response_rhex]
        }
        "query:head" => {
            let head = head::request_head(rhex, scope)?;
            let data = RhexData::Binary(cbor2::to_canonical_vec(&head)?);
            response_rhex.intent.rt = "response:head".to_string();
            response_rhex.intent.schema = Some("lattice://schema.response.head/@0".to_string());
            response_rhex.data = data.to_vec()?;
            response_rhex.intent.data_hash = Some(data.get_data_hash());
            vec![response_rhex]
        }
        "query:lineage" => {
            let mut report = lattice.verify_lineage_cached(&rhex.intent.scope);
            if report.verified {
                report.proof_records =
                    lattice.collect_lineage_proof_records(&rhex.intent.scope, &config.scopes);
            }
            let data = RhexData::Json(serde_json::to_vec(&report)?);
            response_rhex.intent.rt = "response:lineage".to_string();
            response_rhex.intent.schema = Some("lattice://schema.response.lineage/@0".to_string());
            response_rhex.data = data.to_vec()?;
            response_rhex.intent.data_hash = Some(data.get_data_hash());
            vec![response_rhex]
        }
        _ => vec![],
    };

    Ok(response)
}
