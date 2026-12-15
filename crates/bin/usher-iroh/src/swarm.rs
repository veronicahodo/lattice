use lattice::util::log;
use std::collections::HashMap;
use std::sync::Arc;

use anyhow::Result;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use lattice::comms::chatter::{ChatterRequest, ChatterRequestType, ChatterResponseType};
use iroh::{Endpoint, PublicKey};
use key::enclave::Enclave;
use lattice::{
    Lattice, Rhex,
    rhex::{
        data::RhexData,
        intent::RhexIntent,
        rt_structs::swarm::{SwarmJoinResponse, SwarmNodeStatus, SwarmPeerEntry},
        signature::{RhexSignature, RhexSignatureType},
    },
    usher::{Usher, UsherMap, location::UsherLocation, map},
};
use tokio::sync::RwLock;

use crate::{config::UsherIrohConfig, storage::StorageRuntime};

#[derive(Debug, Clone, Default)]
pub struct SwarmRegistry {
    pub peers: Arc<RwLock<HashMap<PublicKey, SwarmPeerEntry>>>,
}

impl SwarmRegistry {
    pub fn new() -> Self {
        Self {
            peers: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    pub async fn upsert_peer(&self, pk: PublicKey, status: SwarmNodeStatus, auto_approve: bool) -> SwarmPeerEntry {
        let now = time::get_current_time();
        let mut guard = self.peers.write().await;
        let entry = guard.entry(pk).or_insert_with(|| SwarmPeerEntry {
            status: status.clone(),
            approved: auto_approve,
            first_seen: now,
            last_seen: now,
        });
        entry.status = status;
        entry.last_seen = now;
        if auto_approve {
            entry.approved = true;
        }
        entry.clone()
    }

    pub async fn kick_peer(&self, pk: &PublicKey) -> bool {
        self.peers.write().await.remove(pk).is_some()
    }

    pub async fn approve_peer(&self, pk: &PublicKey) -> Option<SwarmPeerEntry> {
        let mut guard = self.peers.write().await;
        if let Some(entry) = guard.get_mut(pk) {
            entry.approved = true;
            entry.last_seen = time::get_current_time();
            return Some(entry.clone());
        }
        None
    }

    pub async fn list_all(
        &self,
        self_status: SwarmNodeStatus,
    ) -> Vec<SwarmPeerEntry> {
        let now = time::get_current_time();
        let mut out = vec![SwarmPeerEntry {
            status: self_status,
            approved: true,
            first_seen: now,
            last_seen: now,
        }];
        let guard = self.peers.read().await;
        out.extend(guard.values().cloned());
        out
    }
}

/// Handles `request:swarm_join`, `request:swarm_nodes`, and `request:swarm_approve`
/// sent via `ChatterRequestType::Submit`.
pub async fn handle_swarm_request(
    remote_pk: PublicKey,
    rhex: &Rhex,
    config: &UsherIrohConfig,
    lattice: &Lattice,
    usher_map: &mut UsherMap,
    swarm: &SwarmRegistry,
    storage: &StorageRuntime,
    self_pk: &PublicKey,
    enclave: &Enclave,
) -> Result<Vec<Rhex>> {
    let mut reply = Rhex::reply_to(rhex, &"".to_string(), &None, &RhexData::None)?;

    match rhex.intent.rt.as_str() {
        "request:swarm.join" => {
            let rd = RhexData::from_slice(&rhex.data)
                .map_err(|e| anyhow::anyhow!("Invalid swarm_join RhexData: {e}"))?;
            let status: SwarmNodeStatus = match rd {
                RhexData::Binary(bytes) => cbor2::from_slice(&bytes)?,
                RhexData::Json(bytes) => serde_json::from_slice(&bytes)?,
                _ => anyhow::bail!("Expected Binary or Json payload in request:swarm_join"),
            };

            let peer_pk = remote_pk;
            let entry = swarm.upsert_peer(peer_pk, status, config.auto_approve).await;
            if entry.approved {
                if !usher_map.contains_key(&peer_pk) {
                    usher_map.insert(peer_pk, Usher::create(None, peer_pk, UsherLocation::Unknown, time::get_current_time()));
                    map::disk_to(&config.usher_map, usher_map.clone());
                }
                log::ok(
                    "swarm",
                    format!(
                        "node {} joined & approved (medium={:?})",
                        log::short_key(&peer_pk),
                        entry.status.medium
                    ),
                );
            } else {
                log::info(
                    "swarm",
                    format!(
                        "node {} requested join (pending approval)",
                        log::short_key(&peer_pk)
                    ),
                );
            }

            let resp = SwarmJoinResponse {
                approved: entry.approved,
                usher_sigil: log::short_key(self_pk),
                bootstrap_scope: config.bootstrap_scope.clone(),
                message: if entry.approved {
                    "Approved and added to the swarm fold.".to_string()
                } else {
                    "Pending approval by seed usher (approve in LGateway Swarm Lens).".to_string()
                },
            };
            let data = RhexData::Binary(cbor2::to_canonical_vec(&resp)?);
            reply.intent.rt = "response:swarm.join".to_string();
            reply.data = data.to_vec()?;
            reply.intent.data_hash = Some(data.get_data_hash());
            Ok(vec![reply])
        }
        "request:swarm.nodes" => {
            let now_gt = time::get_current_time();
            let self_sigil = enclave
                .sigil_for_iroh(self_pk)
                .unwrap_or_else(|_| lattice::rhex::signature::sigil_bytes_for_pk(self_pk.as_bytes()));
            let is_member = rhex.intent.author == self_sigil
                || &remote_pk == self_pk
                || lattice
                    .scopes
                    .get(&config.swarm_scope)
                    .or_else(|| lattice.scopes.get(""))
                    .is_some_and(|sw| {
                        let in_groups = sw
                            .member_of_at(&rhex.intent.author, &now_gt)
                            .map(|g| !g.is_empty())
                            .unwrap_or(false);
                        let is_usher = sw
                            .ushers_at(now_gt)
                            .map(|m| m.values().any(|um| um.contains_key(&remote_pk)))
                            .unwrap_or(false);
                        in_groups || is_usher
                    });
            if !is_member {
                anyhow::bail!(
                    "Unauthorized request:swarm.nodes from {}",
                    lattice::rhex::signature::format_sigil(&rhex.intent.author)
                );
            }
            let scopes: Vec<String> = lattice.scopes.keys().cloned().collect();
            let self_status = storage
                .status(self_pk, "seed-usher", config.bootstrap_scope.clone(), scopes)
                .await;
            let nodes = swarm.list_all(self_status).await;
            let data = RhexData::Binary(cbor2::to_canonical_vec(&nodes)?);
            reply.intent.rt = "response:swarm.nodes".to_string();
            reply.data = data.to_vec()?;
            reply.intent.data_hash = Some(data.get_data_hash());
            Ok(vec![reply])
        }
        "request:swarm.approve" => {
            let self_sigil = enclave
                .sigil_for_iroh(self_pk)
                .unwrap_or_else(|_| lattice::rhex::signature::sigil_bytes_for_pk(self_pk.as_bytes()));
            if rhex.intent.author != self_sigil && &remote_pk != self_pk && !usher_map.contains_key(&remote_pk) {
                anyhow::bail!("Unauthorized request:swarm_approve author {}", lattice::rhex::signature::format_sigil(&rhex.intent.author));
            }
            let rd = RhexData::from_slice(&rhex.data)
                .map_err(|e| anyhow::anyhow!("Invalid swarm_approve RhexData: {e}"))?;
            let target_b64: String = match rd {
                RhexData::Binary(bytes) => cbor2::from_slice(&bytes)?,
                RhexData::Json(bytes) => serde_json::from_slice(&bytes)?,
                _ => anyhow::bail!("Expected node_id in request:swarm_approve"),
            };
            let raw: [u8; 32] = URL_SAFE_NO_PAD
                .decode(target_b64.trim())?
                .try_into()
                .map_err(|_| anyhow::anyhow!("node_id must decode to 32 bytes"))?;
            let target_pk = PublicKey::from_bytes(&raw)?;

            let approved = swarm.approve_peer(&target_pk).await.is_some();
            if approved {
                usher_map.entry(target_pk).or_insert_with(|| Usher::create(None, target_pk, UsherLocation::Unknown, time::get_current_time()));
                map::disk_to(&config.usher_map, usher_map.clone());
                log::ok("swarm", format!("approved node {} into the fold", log::short_key(&target_pk)));
            }
            let data = RhexData::Binary(cbor2::to_canonical_vec(&approved)?);
            reply.intent.rt = "response:swarm.approve".to_string();
            reply.data = data.to_vec()?;
            reply.intent.data_hash = Some(data.get_data_hash());
            Ok(vec![reply])
        }
        "request:swarm.kick" => {
            let self_sigil = enclave
                .sigil_for_iroh(self_pk)
                .unwrap_or_else(|_| lattice::rhex::signature::sigil_bytes_for_pk(self_pk.as_bytes()));
            if rhex.intent.author != self_sigil && &remote_pk != self_pk && !usher_map.contains_key(&remote_pk) {
                anyhow::bail!(
                    "Unauthorized request:swarm.kick author {}",
                    lattice::rhex::signature::format_sigil(&rhex.intent.author)
                );
            }
            let rd = RhexData::from_slice(&rhex.data)
                .map_err(|e| anyhow::anyhow!("Invalid swarm.kick RhexData: {e}"))?;
            let target_b64: String = match rd {
                RhexData::Binary(bytes) => {
                    if let Ok(s_str) = cbor2::from_slice::<String>(&bytes) {
                        s_str
                    } else {
                        let v: serde_json::Value = cbor2::from_slice(&bytes)?;
                        v.get("node_id")
                            .and_then(|x| x.as_str())
                            .unwrap_or_default()
                            .to_string()
                    }
                }
                RhexData::Json(bytes) => {
                    if let Ok(s_str) = serde_json::from_slice::<String>(&bytes) {
                        s_str
                    } else {
                        let v: serde_json::Value = serde_json::from_slice(&bytes)?;
                        v.get("node_id")
                            .and_then(|x| x.as_str())
                            .unwrap_or_default()
                            .to_string()
                    }
                }
                _ => anyhow::bail!("Expected node_id in request:swarm.kick"),
            };
            let raw: [u8; 32] = URL_SAFE_NO_PAD
                .decode(target_b64.trim())?
                .try_into()
                .map_err(|_| anyhow::anyhow!("node_id must decode to 32 bytes"))?;
            let target_pk = PublicKey::from_bytes(&raw)?;
            if &target_pk == self_pk {
                anyhow::bail!("Refusing to kick self");
            }
            let kicked_swarm = swarm.kick_peer(&target_pk).await;
            let kicked_map = usher_map.remove(&target_pk).is_some();
            if kicked_map {
                map::disk_to(&config.usher_map, usher_map.clone());
            }
            let kicked = kicked_swarm || kicked_map;
            log::warn(
                "swarm",
                format!(
                    "kicked node {} from fold (rejoin requires a new invite token)",
                    log::short_key(&target_pk)
                ),
            );
            let data = RhexData::Binary(cbor2::to_canonical_vec(&kicked)?);
            reply.intent.rt = "response:swarm.kick".to_string();
            reply.data = data.to_vec()?;
            reply.intent.data_hash = Some(data.get_data_hash());
            Ok(vec![reply])
        }
        _ => Ok(vec![]),
    }
}

/// Sends a signed `request:swarm_join` to `target_usher` and returns the `SwarmJoinResponse`.
pub async fn send_join_request(
    endpoint: &Endpoint,
    enclave: &Enclave,
    self_pk: &PublicKey,
    target_usher: PublicKey,
    status: &SwarmNodeStatus,
) -> Result<SwarmJoinResponse> {
    let data = RhexData::Binary(cbor2::to_canonical_vec(status)?);
    let mut intent = RhexIntent::new();
    intent.scope = "".to_string();
    let self_sigil = enclave
        .sigil_for_iroh(self_pk)
        .unwrap_or_else(|_| lattice::rhex::signature::sigil_bytes_for_pk(self_pk.as_bytes()));
    intent.author = self_sigil;
    intent.usher = target_usher;
    intent.rt = "request:swarm.join".to_string();
    intent.data_hash = Some(data.get_data_hash());

    let mut req_rhex = Rhex::build_with(&intent, &None, &vec![], &Some(data.to_vec()?));
    let hash = req_rhex.get_hash(RhexSignatureType::Author);
    let (is_pq, pk_bytes, sig) = enclave.sign_agile(self_pk, &hash)?;
    req_rhex.sigs.push(RhexSignature::from_agile_inline(
        is_pq,
        pk_bytes,
        sig,
        RhexSignatureType::Author,
    ));

    let req = ChatterRequest {
        version: 0,
        address: target_usher,
        request: ChatterRequestType::Submit(req_rhex),
    };
    let responses = lattice::comms::submit::submit_with_endpoint(endpoint, vec![req]).await?;
    let Some(first) = responses.first() else {
        anyhow::bail!("Empty response to request:swarm_join");
    };
    if let ChatterResponseType::Rejected(st) = &first.response {
        anyhow::bail!("Join rejected: {:?}", st);
    }
    let Some(reply) = first.payload.first() else {
        anyhow::bail!("Missing reply payload on request:swarm_join");
    };
    match RhexData::from_slice(&reply.data) {
        Ok(RhexData::Binary(bytes)) => Ok(cbor2::from_slice(&bytes)?),
        _ => anyhow::bail!("Invalid response:swarm_join payload"),
    }
}

pub fn is_swarm_join_claim_intent(intent: &RhexIntent) -> bool {
    intent.rt == "swarm:claim"
        || (intent.rt == "record:data"
            && intent.schema.as_deref() == Some("lattice://schema.swarm.join_claim/@0"))
}

pub fn verify_inline_author_sig(rhex: &Rhex) -> bool {
    let Ok(sigs) = rhex.get_sigs(&RhexSignatureType::Author) else {
        return false;
    };
    let hash = rhex.get_hash(RhexSignatureType::Author);
    sigs.iter().any(|sig| {
        sig.pk.sigil_id_bytes() == Some(rhex.intent.author)
            && sig.validate(&hash).unwrap_or(false)
    })
}

pub fn verify_join_claim_on_swarm(
    rhex: &Rhex,
    scopes_dir: &str,
) -> Result<(
    lattice::rhex::rt_structs::swarm::SwarmJoinClaim,
    lattice::rhex::rt_structs::swarm::SwarmInvitePayload,
)> {
    use lattice::rhex::rt_structs::{
        data::RtRecordData,
        swarm::{
            SwarmInvitePayload, SwarmJoinClaim, compute_invite_id, compute_join_proof,
        },
    };
    let rd = RhexData::from_slice(&rhex.data)
        .map_err(|e| anyhow::anyhow!("Invalid join_claim RhexData: {e}"))?;
    let rec = RtRecordData::from_rhex_data(&rd)?;
    let RtRecordData::Plain { payload, .. } = rec else {
        anyhow::bail!("Expected plain RtRecordData in swarm:join_claim");
    };
    let claim: SwarmJoinClaim = serde_json::from_value(payload)?;
    if claim.kind != "swarm:join_claim" {
        anyhow::bail!("Unexpected join_claim kind");
    }
    let secret_bytes: [u8; 32] = URL_SAFE_NO_PAD
        .decode(claim.invite_secret_b64.trim())?
        .try_into()
        .map_err(|_| anyhow::anyhow!("Invalid invite_secret length"))?;
    let expected_id = hex::encode(compute_invite_id(&secret_bytes));
    if expected_id != claim.invite_id_hex {
        anyhow::bail!("Invite secret does not match invite_id_hex");
    }
    let expected_proof = hex::encode(compute_join_proof(&secret_bytes, &claim.node_id));
    if expected_proof != claim.proof_hex {
        anyhow::bail!("Invalid join proof");
    }

    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let folder = if rhex.intent.scope.is_empty() { "-root-" } else { rhex.intent.scope.as_str() };
    let swarm_dir = format!("{scopes_dir}{folder}/");
    let chain = Rhex::chain_from_disk(&swarm_dir)?;

    let mut matched_invite: Option<SwarmInvitePayload> = None;
    for item in &chain {
        if item.intent.rt != "record:data" && item.intent.rt != "swarm:claim" {
            continue;
        }
        let Ok(rd) = RhexData::from_slice(&item.data) else {
            continue;
        };
        let Ok(r) = RtRecordData::from_rhex_data(&rd) else {
            continue;
        };
        match &r {
            RtRecordData::Encrypted { .. } if matched_invite.is_none() => {
                if let Ok(val) = r.decrypt_json(&secret_bytes, Some(rhex.intent.scope.as_str()))
                    && let Ok(inv) = serde_json::from_value::<SwarmInvitePayload>(val)
                    && inv.invite_id_hex == claim.invite_id_hex
                {
                    matched_invite = Some(inv);
                }
            }
            RtRecordData::Plain { payload: p, .. } => {
                if let Ok(prev_claim) = serde_json::from_value::<SwarmJoinClaim>(p.clone())
                    && prev_claim.invite_id_hex == claim.invite_id_hex
                {
                    anyhow::bail!("Invite {} has already been claimed", claim.invite_id_hex);
                }
            }
            _ => {}
        }
    }

    let invite = matched_invite
        .ok_or_else(|| anyhow::anyhow!("No matching encrypted invite found in swarm scope"))?;
    if now_ms > invite.expires_at_ms {
        anyhow::bail!("Invite {} has expired", claim.invite_id_hex);
    }
    Ok((claim, invite))
}
