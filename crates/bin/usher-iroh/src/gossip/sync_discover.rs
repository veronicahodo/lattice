use lattice::util::log;
use base64::Engine;
use std::sync::Arc;

use lattice::comms::chatter::{ChatterRequest, ChatterRequestType};
use iroh::{Endpoint, PublicKey};
use lattice::{
    Rhex,
    rhex::{
        data::RhexData,
        intent::RhexIntent,
        signature::{RhexSignature, RhexSignatureType},
    },
};

use crate::{
    config::UsherIrohConfig,
    gossip::{sync::sync_from_announcement, types::HeadAnnouncement},
    server::appstate::AppState,
};


use crate::gossip::sync::send_chatter_quiet;

pub fn scope_tier_for(scope: &lattice::scope::Scope, self_pk: &PublicKey, now: u64) -> lattice::blobstore::ScopeTier {
    if scope.is_mirror_only(self_pk, now) {
        lattice::blobstore::ScopeTier::Mirror
    } else if scope
        .ushers_at(now)
        .ok()
        .and_then(|m| m.get(&lattice::rhex::rt_structs::usher::UsherRole::Actor).map(|um| um.contains_key(self_pk)))
        .unwrap_or(false)
    {
        lattice::blobstore::ScopeTier::Actor
    } else {
        lattice::blobstore::ScopeTier::Cache
    }
}

/// Verifies all `BlobRef` hashes in an `Actor` scope and fetches any missing
/// or corrupt blobs from peer ushers/mirrors via `query:blob`.
pub async fn repair_actor_blobs(
    appstate: &AppState,
    _endpoint: &Endpoint,
    scope_name: &str,
    scope_dir: &str,
    self_pk: &PublicKey,
) -> anyhow::Result<usize> {
    let now = time::get_current_time();
    let tier = {
        let lattice = appstate.lattice.read().await;
        let Some(scope) = lattice.scopes.get(scope_name) else {
            return Ok(0);
        };
        scope_tier_for(scope, self_pk, now)
    };
    if tier != lattice::blobstore::ScopeTier::Actor {
        return Ok(0);
    }
    let chain = Rhex::chain_from_disk(&scope_dir.to_string()).unwrap_or_default();
    let mut expected_hashes = Vec::new();
    let mut meta_map = std::collections::HashMap::new();
    for r in &chain {
        match lattice::rhex::data::RhexData::from_slice(&r.data) {
            Ok(lattice::rhex::data::RhexData::BlobRef { hash, size, mime }) => {
                expected_hashes.push(hash);
                meta_map.insert(hash, (size, if mime.is_empty() { None } else { Some(mime) }));
            }
            Ok(lattice::rhex::data::RhexData::Binary(bin)) if r.intent.rt == "record:video" => {
                if let Ok(v) = cbor2::from_slice::<lattice::rhex::rt_structs::video::RtRecordVideo>(&bin) {
                    if let Some(hash) = v.blob_hash() {
                        expected_hashes.push(hash);
                        meta_map.insert(hash, (v.size, if v.mime.is_empty() { None } else { Some(v.mime) }));
                    }
                }
            }
            Ok(lattice::rhex::data::RhexData::Binary(bin)) if r.intent.rt == "record:image" => {
                use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
                if let Ok(img) = cbor2::from_slice::<lattice::rhex::rt_structs::image::RtRecordImage>(&bin) {
                    if let Ok(bytes) = URL_SAFE_NO_PAD.decode(img.data.trim()) {
                        if let Ok(hash) = <[u8; 32]>::try_from(bytes.as_slice()) {
                            expected_hashes.push(hash);
                            meta_map.insert(hash, (0, if img.mime.is_empty() { None } else { Some(img.mime) }));
                        }
                    }
                }
            }
            _ => {}
        }
    }
    if expected_hashes.is_empty() {
        return Ok(0);
    }
    let missing = appstate.blob_store.write().await.verify_actor_scope(&expected_hashes);
    let count = missing.len();
    for hash in missing {
        let (size, mime) = meta_map.get(&hash).cloned().unwrap_or((0, None));
        appstate.blob_sync.enqueue(crate::gossip::blob_sync::BlobSyncJob {
            scope: scope_name.to_string(),
            hash,
            size,
            mime,
        }).await;
    }
    Ok(count)
}

/// Queries enrolled swarm peers via `query:node_status`, inspects the scopes they act on or
/// mirror, and syncs any missing/updated scopes where this node is assigned or enrolled,
/// updating local `Scope` roles and queuing missing blobs for background sync.
pub async fn discover_and_sync_peer_scopes(
    appstate: &AppState,
    endpoint: &Endpoint,
    config: &Arc<UsherIrohConfig>,
    self_pk: &PublicKey,
) {
    let self_sigil = {
        let enc = appstate.enclave.read().await;
        enc.sigil_for_iroh(self_pk)
            .unwrap_or_else(|_| lattice::rhex::signature::sigil_bytes_for_pk(self_pk.as_bytes()))
    };

    let mut peers: Vec<PublicKey> = Vec::new();
    let now_gt = time::get_current_time();
    let mut query_scope = String::new();
    {
        let lat = appstate.lattice.read().await;
        if lat.scopes.contains_key(&config.swarm_scope) {
            query_scope = config.swarm_scope.clone();
        }
        for sc_key in [config.swarm_scope.as_str(), ""] {
            if let Some(sc) = lat.scopes.get(sc_key) {
                for pk in sc.sigil_to_endpoint.values() {
                    if pk != self_pk && !peers.contains(pk) {
                        peers.push(*pk);
                    }
                }
                if let Ok(ushers) = sc.ushers_at(now_gt) {
                    for role_map in ushers.values() {
                        for pk in role_map.keys() {
                            if pk != self_pk && !peers.contains(pk) {
                                peers.push(*pk);
                            }
                        }
                    }
                }
            }
        }
        if let Some(bu_str) = config.bootstrap_usher.as_deref()
            && let Ok(raw) = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(bu_str.trim())
            && let Ok(arr) = <[u8; 32]>::try_from(raw)
            && let Ok(bu_pk) = PublicKey::from_bytes(&arr)
            && bu_pk != *self_pk
            && !peers.contains(&bu_pk)
        {
            peers.push(bu_pk);
        }
        let um = appstate.usher_map.read().await;
        for pk in um.keys() {
            if pk != self_pk && !peers.contains(pk) {
                peers.push(*pk);
            }
        }
    }
    let self_status = appstate
        .storage
        .status(self_pk, "node", config.bootstrap_scope.clone(), vec![])
        .await;
    for st in appstate.swarm.list_all(self_status).await {
        if let Ok(raw) = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(st.status.node_id.trim())
            && let Ok(arr) = <[u8; 32]>::try_from(raw)
            && let Ok(sp_pk) = PublicKey::from_bytes(&arr)
            && sp_pk != *self_pk
            && !peers.contains(&sp_pk)
        {
            peers.push(sp_pk);
        }
    }

    for peer in peers {
        let mut q_int = RhexIntent::new();
        q_int.scope = query_scope.clone();
        q_int.author = self_sigil;
        q_int.usher = peer;
        q_int.rt = "swarm:node.status".to_string();
        let mut q_rhex = Rhex::build_with(&q_int, &None, &vec![], &None);
        {
            let enc = appstate.enclave.read().await;
            let h = q_rhex.get_hash(RhexSignatureType::Author);
            let Ok((is_pq, pk_bytes, sig)) = enc.sign_agile_sigil(&self_sigil, &h) else {
                continue;
            };
            q_rhex.sigs.push(RhexSignature::from_agile_inline(
                is_pq,
                pk_bytes,
                sig,
                RhexSignatureType::Author,
            ));
        }

        let mut scope_list: Vec<String> = Vec::new();
        if let Ok(resps) = send_chatter_quiet(
            endpoint,
            ChatterRequest {
                version: 0,
                address: peer,
                request: ChatterRequestType::Submit(q_rhex),
            },
        )
        .await
            && let Some(reply) = resps.first().and_then(|r| r.payload.first())
            && let Ok(lattice::rhex::data::RhexData::Json(jbytes)) =
                lattice::rhex::data::RhexData::from_slice(&reply.data)
            && let Ok(report) =
                serde_json::from_slice::<lattice::rhex::rt_structs::swarm::NodeStatusReport>(&jbytes)
        {
            scope_list = report.scopes.into_iter().map(|s| s.scope).collect();
        }
        for req_sc in [String::new(), config.swarm_scope.clone()] {
            if !scope_list.contains(&req_sc) {
                scope_list.push(req_sc);
            }
        }
        if let Some(bs) = config.bootstrap_scope.as_ref()
            && !scope_list.contains(bs)
        {
            scope_list.push(bs.clone());
        }
        let heads_data = RhexData::Binary(cbor2::to_canonical_vec(&scope_list).unwrap_or_default());
        let mut h_int = RhexIntent::new();
        h_int.scope = query_scope.clone();
        h_int.author = self_sigil;
        h_int.usher = peer;
        h_int.rt = "query:heads".to_string();
        h_int.data_hash = Some(heads_data.get_data_hash());
        let mut h_rhex = Rhex::build_with(&h_int, &None, &vec![], &Some(heads_data.to_vec().unwrap_or_default()));
        {
            let enc = appstate.enclave.read().await;
            let h = h_rhex.get_hash(RhexSignatureType::Author);
            let Ok((is_pq, pk_bytes, sig)) = enc.sign_agile_sigil(&self_sigil, &h) else {
                continue;
            };
            h_rhex.sigs.push(RhexSignature::from_agile_inline(
                is_pq,
                pk_bytes,
                sig,
                RhexSignatureType::Author,
            ));
        }
        let Ok(h_resps) = send_chatter_quiet(
            endpoint,
            ChatterRequest {
                version: 0,
                address: peer,
                request: ChatterRequestType::Submit(h_rhex),
            },
        )
        .await
        else {
            continue;
        };
        let Some(heads_map) = h_resps
            .first()
            .and_then(|r| r.payload.first())
            .and_then(|p| lattice::rhex::data::RhexData::from_slice(&p.data).ok())
            .and_then(|rd| match rd {
                lattice::rhex::data::RhexData::Binary(b) => {
                    cbor2::from_slice::<std::collections::BTreeMap<String, Option<[u8; 32]>>>(&b).ok()
                }
                _ => None,
            })
        else {
            continue;
        };

        for (sc_name, head_opt) in heads_map {
            let Some(head_hash) = head_opt else {
                continue;
            };
            let ann = HeadAnnouncement {
                scope: sc_name.clone(),
                curr_hash: head_hash,
                prev_hash: None,
                usher: peer,
                at: 0,
                sig: Vec::new(),
            };
            match sync_from_announcement(&ann, peer, endpoint, appstate, config, &appstate.gossip).await {
                Ok(()) => {
                    if sc_name.is_empty() {
                        let gh = appstate
                            .lattice
                            .read()
                            .await
                            .scopes
                            .get("")
                            .and_then(|s| s.genesis_hash);
                        if gh.is_some() {
                            appstate.gossip.set_genesis_hash(gh).await;
                        }
                    }
                }
                Err(e) => {
                    log::warn(
                        "sync",
                        format!("peer scope '{}' sync failed: {e}", if sc_name.is_empty() { "-root-" } else { &sc_name }),
                    );
                }
            }
        }
    }
}
