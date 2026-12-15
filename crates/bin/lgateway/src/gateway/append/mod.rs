pub mod helpers;
pub mod pipeline;

pub use helpers::*;
pub use pipeline::*;


use anyhow::Result;
use axum::{Json, extract::State};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use lattice::comms::{
    chatter::{ChatterRequest, ChatterRequestType, ChatterResponseType},
};
use iroh::PublicKey;
use key::Key;
use rhex::{
    Rhex,
    data::RhexData,
    rt_structs::{
        data::RtRecordData,

    },
};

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

    let is_ephemeral = rhex::rt::is_ephemeral_rt(&intent.rt);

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
