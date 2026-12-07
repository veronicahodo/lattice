use std::sync::Arc;

use anyhow::{Result, bail};
use blobstore::BlobStore;
use comms::blob::{BlobCapClaims, BlobCapToken, DEFAULT_BLOB_TOKEN_TTL_MS};
use key::enclave::Enclave;
use lattice::{
    Lattice,
    Rhex,
    rhex::{
        data::RhexData,
        rt_structs::request::RtRequestBlob,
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
) -> Result<Vec<Rhex>> {
    let scope = lattice
        .scopes
        .get(&rhex.intent.scope)
        .ok_or_else(|| anyhow::anyhow!("We don't have this scope"))?;

    let scope_name_dir = match scope.name.as_str() {
        "" => "-root-".to_string(),
        _ => scope.name.clone(),
    };

    let mut response_rhex = Rhex::reply_to(rhex, &"".to_string(), &None, &RhexData::None)?;

    let response = match rhex.intent.rt.as_str() {
        "query:rhex" => {
            rhex::request_rhex(
                rhex,
                &format!("{}{}/", config.scopes, scope_name_dir),
                scope,
            )?
        }
        "query:blob_token" => {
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
            response_rhex.intent.rt = "response:blob_token".to_string();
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
