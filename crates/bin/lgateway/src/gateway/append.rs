use std::sync::Arc;

use anyhow::{Result, bail};
use axum::{Json, extract::State};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use lattice::comms::{
    chatter::{ChatterRequest, ChatterRequestType, ChatterResponseType},
    submit::PeerClient,
};
use iroh::PublicKey;
use key::{Key, enclave::Enclave};
use rhex::{
    Rhex,
    data::RhexData,
    intent::RhexIntent,
    rt_structs::{
        data::RtRecordData,
        key::{RtKeyGrant, RtKeyRevoke},
        policy::RtPolicySet,
        usher::{RtUsherAssign, RtUsherDismiss, UsherRole},
    },
    signature::{RhexSignature, RhexSignatureType},
};
use tokio::sync::RwLock;

use super::{
    GatewayError, GatewayState,
    convert::{decode_32, web_intent_to_rhex},
    types::*,
};

/// `POST /append` -> Signs with local `Enclave` (or delegates via `token`), then runs UsherSign -> QuorumSign -> Submit.
pub async fn post_append(
    State(state): State<GatewayState>,
    Json(payload): Json<PostAppend>,
) -> Result<Json<PostAppendResponse>, GatewayError> {
    let mut resolved_input = payload.input.clone();
    {
        let guard = state.enclave.read().await;
        if let Some(sigil) = Key::parse_sigil_10(&resolved_input.usher)
            && let Some(ep) = guard.sigils.get(&sigil)
        {
            resolved_input.usher = URL_SAFE_NO_PAD.encode(ep.as_bytes());
        }
        if resolved_input.author.trim().is_empty() {
            if let Some(first_sigil) = guard.sigil_ids.first() {
                resolved_input.author = format!("💠{}", Key::format_sigil_10(first_sigil));
            }
        } else if let Ok(pk_bytes) = decode_32(resolved_input.author.trim())
            && let Some(sigil) = guard.endpoints.get(&pk_bytes)
        {
            resolved_input.author = format!("💠{}", Key::format_sigil_10(sigil));
        }
    }
    let mut intent = web_intent_to_rhex(&resolved_input)
        .map_err(|e| GatewayError::BadRequest(format!("Invalid intent: {e}")))?;
    let address = PublicKey::from_bytes(intent.usher.as_bytes())
        .map_err(|e| GatewayError::BadRequest(format!("Invalid usher key: {e}")))?;

    let is_ephemeral = intent.rt.starts_with("query:")
        || intent.rt.starts_with("request:")
        || intent.rt == "swarm:node.status";

    // Auto-collect current scope head if `prev` was omitted (skipped for ephemeral queries/requests)
    if !is_ephemeral && intent.prev.is_none() {
        intent.prev = fetch_scope_head_bytes(&state, &intent.scope, address).await?;
    }

    // Encode `data_json` via WebCodecRegistry (with `record:data` encryption support) and compute `data_hash`
    let encoded_data_vec: Option<Vec<u8>> = if let Some(json_val) = &payload.data_json {
        let rhex_data = if intent.rt == "record:data"
            && json_val.get("encrypt").and_then(|v| v.as_bool()).unwrap_or(false)
        {
            let inner = json_val.get("payload").cloned().unwrap_or_else(|| json_val.clone());
            let enclave = state.enclave.read().await;
            let author_pk = enclave
                .sigils
                .get(&intent.author)
                .ok_or_else(|| GatewayError::BadRequest("Author SigilID not found in Enclave for encryption".into()))?;
            let rec = RtRecordData::encrypt_with_enclave(&inner, &enclave, author_pk, &intent.scope)
                .map_err(|e| GatewayError::Internal(format!("record:data encrypt failed: {e}")))?;
            rec.to_rhex_data()
                .map_err(|e| GatewayError::Internal(format!("record:data serialize failed: {e}")))?
        } else if intent.rt == "record:data"
            && let Ok(rec) = serde_json::from_value::<RtRecordData>(json_val.clone())
        {
            rec.to_rhex_data()
                .map_err(|e| GatewayError::Internal(format!("record:data serialize failed: {e}")))?
        } else {
            match state.codecs.encode_from_web(&intent.rt, json_val) {
            Some(Ok(rd)) => rd,
            Some(Err(e)) => {
                return Err(GatewayError::BadRequest(format!(
                    "Codec encode failed: {e}"
                )));
            }
            None => {
                let target_val = if json_val.as_object().is_some_and(|m| m.len() == 1 && m.contains_key("payload")) {
                    json_val.get("payload").unwrap_or(json_val)
                } else {
                    json_val
                };
                RhexData::Json(
                    serde_json::to_vec(target_val)
                        .map_err(|e| GatewayError::BadRequest(format!("Invalid JSON payload: {e}")))?,
                )
            }
            }
        };
        intent.data_hash = Some(rhex_data.get_data_hash());
        Some(
            rhex_data
                .to_vec()
                .map_err(|e| GatewayError::Internal(format!("RhexData serialize failed: {e}")))?,
        )
    } else {
        None
    };

    let mut rhex = Rhex::build_with(&intent, &None, &vec![], &encoded_data_vec);

    if is_ephemeral {
        sign_rhex_query(&state.enclave, &mut rhex).await?;
        let submit_req = ChatterRequest {
            version: state.protocol_version,
            address,
            request: ChatterRequestType::Submit(rhex),
        };
        let t0 = std::time::Instant::now();
        let resp = match state.client.send(vec![submit_req]).await {
            Ok(r) => {
                state.usher_pool.record_success(&address, t0.elapsed()).await;
                r
            }
            Err(e) => {
                state.usher_pool.record_failure(&address).await;
                return Err(GatewayError::Internal(e.to_string()));
            }
        };
        let Some(first) = resp.first() else {
            return Ok(Json(PostAppendResponse {
                action: AppendStage::FinalSubmissionSuccessful as u8,
                status: 2,
                final_hash: None,
                payload: None,
            }));
        };
        return match &first.response {
            ChatterResponseType::Accepted(_) => {
                if let Some(target_val) = payload
                    .data_json
                    .as_ref()
                    .and_then(|v| v.get("target"))
                    .and_then(|v| v.as_str())
                {
                    let key_norm = target_val.trim().to_ascii_lowercase();
                    match intent.rt.as_str() {
                        "request:access.block" => {
                            state.whitelisted_keys.write().await.remove(&key_norm);
                            state.blocked_keys.write().await.insert(key_norm);
                        }
                        "request:access.unblock" => {
                            state.blocked_keys.write().await.remove(&key_norm);
                        }
                        "request:access.whitelist" => {
                            state.blocked_keys.write().await.remove(&key_norm);
                            state.whitelisted_keys.write().await.insert(key_norm);
                        }
                        "request:access.unwhitelist" => {
                            state.whitelisted_keys.write().await.remove(&key_norm);
                        }
                        _ => {}
                    }
                }
                let web_payload = first
                    .payload
                    .iter()
                    .map(|r| super::convert::rhex_to_web(r, &state.codecs))
                    .collect();
                Ok(Json(PostAppendResponse {
                    action: AppendStage::FinalSubmissionSuccessful as u8,
                    status: 0,
                    final_hash: None,
                    payload: Some(web_payload),
                }))
            }
            ChatterResponseType::Rejected(_) => Ok(Json(PostAppendResponse {
                action: AppendStage::FinalSubmissionSuccessful as u8,
                status: 1,
                final_hash: None,
                payload: None,
            })),
            _ => Ok(Json(PostAppendResponse {
                action: AppendStage::FinalSubmissionSuccessful as u8,
                status: 2,
                final_hash: None,
                payload: None,
            })),
        };
    }

    // Stage 1: AuthorSign (using local Enclave if key is present; otherwise remote AuthorSign with `token`)
    let has_local_key = {
        let enclave = state.enclave.read().await;
        enclave.sigils.contains_key(&intent.author)
    };

    if has_local_key {
        sign_rhex_author(&state.enclave, &mut rhex).await?;
    } else {
        let token_bytes = match payload.token {
            Some(t) if !t.trim().is_empty() => URL_SAFE_NO_PAD
                .decode(t.trim())
                .map_err(|e| GatewayError::BadRequest(format!("Invalid token base64: {e}")))?,
            _ => vec![],
        };
        run_remote_author_sign(&state.client, state.protocol_version, address, &mut rhex, token_bytes)
            .await
            .map_err(|e| GatewayError::Internal(e.to_string()))?;
    }

    if payload.request_type == 1 {
        return Ok(Json(PostAppendResponse {
            action: AppendStage::AuthorSigned as u8,
            status: 0,
            final_hash: None,
            payload: None,
        }));
    }

    // Stage 2: UsherSign
    run_usher_sign(&state.client, state.protocol_version, address, &mut rhex)
        .await
        .map_err(|e| GatewayError::Internal(e.to_string()))?;
    if payload.request_type == 2 {
        return Ok(Json(PostAppendResponse {
            action: AppendStage::UsherSigned as u8,
            status: 0,
            final_hash: None,
            payload: None,
        }));
    }

    // Stage 3: QuorumSign (fan out to `k` scope ushers) + Blind-Hash ObserverSign (to meet `o`)
    let (k_req, o_req, scope_quorum_ushers, scope_observer_ushers) =
        fetch_quorum_and_observer_targets(&state, &intent.scope, &intent.rt, &intent.author, address).await;

    let mut quorum_collected = 0usize;
    let mut signed_peers = std::collections::HashSet::new();

    // Primary usher first
    if run_quorum_sign(&state.client, state.protocol_version, address, &mut rhex).await.is_ok() {
        quorum_collected += 1;
        signed_peers.insert(address);
    } else if k_req <= 1 {
        // Surface primary quorum failure when k <= 1
        run_quorum_sign(&state.client, state.protocol_version, address, &mut rhex)
            .await
            .map_err(|e| GatewayError::Internal(e.to_string()))?;
    }

    for peer in scope_quorum_ushers {
        if quorum_collected >= k_req {
            break;
        }
        if !signed_peers.insert(peer) {
            continue;
        }
        if run_quorum_sign(&state.client, state.protocol_version, peer, &mut rhex).await.is_ok() {
            quorum_collected += 1;
        }
    }

    if quorum_collected < k_req {
        return Err(GatewayError::Internal(format!(
            "Quorum count under policy requirement: collected {quorum_collected}/{k_req}"
        )));
    }

    let mut observer_collected = quorum_collected;
    if observer_collected < o_req {
        let mut obs_candidates = scope_observer_ushers;
        for obs in &state.observer_peers {
            if !obs_candidates.contains(obs) {
                obs_candidates.push(*obs);
            }
        }
        for obs_pk in obs_candidates {
            if observer_collected >= o_req {
                break;
            }
            if !signed_peers.insert(obs_pk) {
                continue;
            }
            if run_observer_sign(&state.client, state.protocol_version, obs_pk, &mut rhex).await.is_ok() {
                observer_collected += 1;
            }
        }
    }

    if observer_collected < o_req {
        return Err(GatewayError::Internal(format!(
            "Observer count under policy requirement: collected {observer_collected}/{o_req}"
        )));
    }
    if payload.request_type == 3 {
        return Ok(Json(PostAppendResponse {
            action: AppendStage::QuorumAcquiringOrMet as u8,
            status: 0,
            final_hash: None,
            payload: None,
        }));
    }

    // Stage 4: Final Submit
    let final_rhex = finalize(&rhex).map_err(|e| GatewayError::Internal(e.to_string()))?;
    let submit_req = ChatterRequest {
        version: state.protocol_version,
        address,
        request: ChatterRequestType::Submit(final_rhex),
    };
    let resp = state.client.send(vec![submit_req])
        .await
        .map_err(|e| GatewayError::Internal(e.to_string()))?;

    match resp.first().map(|r| &r.response) {
        Some(ChatterResponseType::Appended { final_hash, .. }) => Ok(Json(PostAppendResponse {
            action: AppendStage::FinalSubmissionSuccessful as u8,
            status: 0,
            final_hash: Some(URL_SAFE_NO_PAD.encode(final_hash)),
            payload: None,
        })),
        Some(ChatterResponseType::Rejected(_)) => Ok(Json(PostAppendResponse {
            action: AppendStage::FinalSubmissionSuccessful as u8,
            status: 1,
            final_hash: None,
            payload: None,
        })),
        _ => Ok(Json(PostAppendResponse {
            action: AppendStage::FinalSubmissionSuccessful as u8,
            status: 2,
            final_hash: None,
            payload: None,
        })),
    }
}

// ============================================================================
// Enclave & Chatter Helpers
pub async fn fetch_scope_head_bytes(
    state: &GatewayState,
    scope: &str,
    address: PublicKey,
) -> Result<Option<[u8; 32]>, GatewayError> {
    let author_sigil = pick_signing_sigil(&state.enclave).await?;
    let mut intent = RhexIntent::new();
    intent.scope = scope.to_string();
    intent.author = author_sigil;
    intent.usher = address;
    intent.rt = "query:head".to_string();

    let mut req_rhex = Rhex::build_with(&intent, &None, &vec![], &None);
    sign_rhex_query(&state.enclave, &mut req_rhex).await?;

    let req = ChatterRequest {
        version: state.protocol_version,
        address,
        request: ChatterRequestType::Submit(req_rhex),
    };
    let responses = state.client.send(vec![req])
        .await
        .map_err(|e| GatewayError::Internal(e.to_string()))?;

    let Some(first) = responses.first() else {
        return Ok(None);
    };
    if let ChatterResponseType::Accepted(_) = &first.response {
        if let Some(reply) = first.payload.first() {
            if let Ok(RhexData::Binary(bytes)) = cbor2::from_slice::<RhexData>(&reply.data) {
                if let Ok(head_opt) = cbor2::from_slice::<Option<[u8; 32]>>(&bytes) {
                    return Ok(head_opt);
                }
            }
        }
    }
    Ok(None)
}

// ============================================================================

pub async fn pick_signing_sigil(enclave: &Arc<RwLock<Enclave>>) -> Result<[u8; 10], GatewayError> {
    let guard = enclave.read().await;
    guard
        .sigil_ids
        .first()
        .copied()
        .ok_or_else(|| GatewayError::Internal("No keys loaded in Enclave".into()))
}

/// Resolves an optional `as_key` (either a `SigilID` string or a base64url `EndpointId`)
/// to a 10-byte `SigilID` present in the local `Enclave`.
pub async fn resolve_author_sigil(
    as_key: Option<&str>,
    enclave: &Arc<RwLock<Enclave>>,
) -> Result<[u8; 10], GatewayError> {
    if let Some(k) = as_key.map(str::trim).filter(|s| !s.is_empty()) {
        let guard = enclave.read().await;
        if let Some(sigil) = Key::parse_sigil_10(k) {
            if guard.has_sigil(&sigil) {
                return Ok(sigil);
            }
            return Err(GatewayError::BadRequest(
                "Selected SigilID is not loaded in this gateway's Enclave".into(),
            ));
        }
        let bytes = decode_32(k).map_err(|e| GatewayError::BadRequest(format!("Invalid as_key: {e}")))?;
        if let Some(sigil) = guard.endpoints.get(&bytes).copied() {
            return Ok(sigil);
        }
        return Err(GatewayError::BadRequest(
            "Selected as_key is not loaded in this gateway's Enclave".into(),
        ));
    }
    pick_signing_sigil(enclave).await
}

/// Resolves the derived Iroh `EndpointId` (`PublicKey`) for a `SigilID` in `Enclave`
/// (used only for transport-level peer protocols such as `rhex-blob/v1`).
pub async fn resolve_author_endpoint(
    sigil: &[u8; 10],
    enclave: &Arc<RwLock<Enclave>>,
) -> Result<PublicKey, GatewayError> {
    let guard = enclave.read().await;
    guard
        .sigils
        .get(sigil)
        .copied()
        .ok_or_else(|| GatewayError::Internal("No Iroh EndpointId associated with SigilID".into()))
}

pub async fn sign_rhex_author(
    enclave: &Arc<RwLock<Enclave>>,
    rhex: &mut Rhex,
) -> Result<(), GatewayError> {
    let hash = rhex.get_hash(RhexSignatureType::Author);
    let (is_pq, pk_bytes, sig) = {
        let guard = enclave.read().await;
        guard
            .sign_agile_sigil(&rhex.intent.author, &hash)
            .map_err(|e| GatewayError::Internal(format!("Enclave sign failed: {e}")))?
    };
    rhex.sigs.push(RhexSignature::from_agile_sigil(
        is_pq,
        &pk_bytes,
        sig,
        RhexSignatureType::Author,
    ));
    Ok(())
}

/// Signs a stateless ephemeral `query:*` R⬢ with the full inline public key
/// so scopes that haven't registered the querier's `SigilID` can still verify it.
pub async fn sign_rhex_query(
    enclave: &Arc<RwLock<Enclave>>,
    rhex: &mut Rhex,
) -> Result<(), GatewayError> {
    let hash = rhex.get_hash(RhexSignatureType::Author);
    let (is_pq, pk_bytes, sig) = {
        let guard = enclave.read().await;
        guard
            .sign_agile_sigil(&rhex.intent.author, &hash)
            .map_err(|e| GatewayError::Internal(format!("Enclave sign failed: {e}")))?
    };
    rhex.sigs.push(RhexSignature::from_agile_inline(
        is_pq,
        pk_bytes,
        sig,
        RhexSignatureType::Author,
    ));
    Ok(())
}

async fn run_remote_author_sign(
    client: &PeerClient,
    version: u16,
    address: PublicKey,
    rhex: &mut Rhex,
    token: Vec<u8>,
) -> Result<()> {
    let req = ChatterRequest {
        version,
        address,
        request: ChatterRequestType::AuthorSign {
            intent: rhex.intent.clone(),
            token,
        },
    };
    let response = client.send(vec![req]).await?;
    match &response
        .first()
        .ok_or_else(|| anyhow::anyhow!("Empty response"))?
        .response
    {
        ChatterResponseType::AuthorSignResponse { intent_hash, sig } => {
            if intent_hash != &rhex.intent.get_hash() {
                bail!("Intent hash mismatch on AuthorSignResponse");
            }
            rhex.sigs.push(sig.clone());
            Ok(())
        }
        ChatterResponseType::Rejected(status) => bail!("AuthorSign rejected: {:?}", status),
        other => bail!("Unexpected AuthorSign response: {:?}", other),
    }
}

pub async fn run_usher_sign(client: &PeerClient, version: u16, address: PublicKey, rhex: &mut Rhex) -> Result<()> {
    client.usher_sign(version, address, rhex).await
}

pub async fn run_quorum_sign(client: &PeerClient, version: u16, address: PublicKey, rhex: &mut Rhex) -> Result<()> {
    client.quorum_sign(version, address, rhex).await
}


pub async fn run_observer_sign(client: &PeerClient, version: u16, address: PublicKey, rhex: &mut Rhex) -> Result<()> {
    client.observer_sign(version, address, rhex).await
}

async fn fetch_quorum_and_observer_targets(
    state: &GatewayState,
    scope: &str,
    rt: &str,
    author_sigil: &[u8; 10],
    usher_addr: PublicKey,
) -> (usize, usize, Vec<PublicKey>, Vec<PublicKey>) {
    let mut k_req = 1usize;
    let mut o_req = 0usize;
    let mut quorum_ushers = Vec::new();
    let mut observer_ushers = Vec::new();

    let Ok(signer_sigil) = pick_signing_sigil(&state.enclave).await else {
        return (k_req, o_req, quorum_ushers, observer_ushers);
    };

    // 1. Fetch scope records (for author groups + usher:assign / usher:dismiss)
    let mut groups: Vec<String> = Vec::new();
    let mut r_intent = RhexIntent::new();
    r_intent.scope = scope.to_string();
    r_intent.author = signer_sigil;
    r_intent.usher = usher_addr;
    r_intent.rt = "query:rhex".to_string();
    let mut r_req = Rhex::build_with(&r_intent, &None, &vec![], &None);
    if sign_rhex_query(&state.enclave, &mut r_req).await.is_ok() {
        let req = ChatterRequest {
            version: state.protocol_version,
            address: usher_addr,
            request: ChatterRequestType::Submit(r_req),
        };
        if let Ok(resps) = state.client.send(vec![req]).await
            && let Some(first) = resps.first()
        {
            for rec in &first.payload {
                let Ok(rd) = RhexData::from_slice(&rec.data) else { continue };
                let bytes = match rd {
                    RhexData::Binary(b) => b,
                    _ => continue,
                };
                match rec.intent.rt.as_str() {
                    "key:grant" => {
                        if let Ok(kg) = RtKeyGrant::from_slice(&bytes)
                            && kg.keys.contains(author_sigil)
                        {
                            for g in kg.groups {
                                if !groups.contains(&g) {
                                    groups.push(g);
                                }
                            }
                        }
                    }
                    "key:revoke" => {
                        if let Ok(kr) = RtKeyRevoke::from_slice(&bytes)
                            && kr.keys.contains(author_sigil)
                        {
                            groups.retain(|g| !kr.groups.contains(g));
                        }
                    }
                    "usher:assign" => {
                        if let Ok(ua) = RtUsherAssign::from_slice(&bytes) {
                            for role in &ua.roles {
                                match role {
                                    UsherRole::Actor | UsherRole::Quorum => {
                                        for pk in &ua.keys {
                                            if !quorum_ushers.contains(pk) {
                                                quorum_ushers.push(*pk);
                                            }
                                        }
                                    }
                                    UsherRole::Observer => {
                                        for pk in &ua.keys {
                                            if !observer_ushers.contains(pk) {
                                                observer_ushers.push(*pk);
                                            }
                                        }
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                    "usher:dismiss" => {
                        if let Ok(ud) = RtUsherDismiss::from_slice(&bytes) {
                            quorum_ushers.retain(|pk| !ud.keys.contains(pk));
                            observer_ushers.retain(|pk| !ud.keys.contains(pk));
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    // 2. Fetch active policy for (rt, groups)
    let mut p_intent = RhexIntent::new();
    p_intent.scope = scope.to_string();
    p_intent.author = signer_sigil;
    p_intent.usher = usher_addr;
    p_intent.rt = "query:policy".to_string();
    let mut p_req = Rhex::build_with(&p_intent, &None, &vec![], &None);
    if sign_rhex_query(&state.enclave, &mut p_req).await.is_ok() {
        let req = ChatterRequest {
            version: state.protocol_version,
            address: usher_addr,
            request: ChatterRequestType::Submit(p_req),
        };
        if let Ok(resps) = state.client.send(vec![req]).await
            && let Some(first) = resps.first()
            && let Some(reply) = first.payload.first()
            && let Ok(RhexData::Binary(bytes)) = RhexData::from_slice(&reply.data)
            && let Ok(policy) = RtPolicySet::from_slice(&bytes)
        {
            let rt_s = rt.to_string();
            if let Ok(k) = policy.get_k(&rt_s, &groups) {
                k_req = k as usize;
            }
            if let Ok(o) = policy.get_o(&rt_s, &groups) {
                o_req = o as usize;
            }
        }
    }

    (k_req, o_req, quorum_ushers, observer_ushers)
}

pub fn finalize(rhex: &Rhex) -> Result<Rhex> {
    lattice::comms::submit::finalize_rhex(rhex)
}

// ============================================================================
// Wire <-> DAG Type Conversions
// ============================================================================

