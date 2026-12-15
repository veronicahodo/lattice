use std::sync::Arc;

use anyhow::Result;
use lattice::comms::{
    chatter::{ChatterRequest, ChatterRequestType, ChatterResponseType},
};
use iroh::PublicKey;
use key::{Key, enclave::Enclave};
use rhex::{
    Rhex,
    data::RhexData,
    intent::RhexIntent,
    signature::{RhexSignature, RhexSignatureType},
};
use tokio::sync::RwLock;

use crate::gateway::{GatewayError, GatewayState, convert::decode_32};

/// `POST /append` -> Signs with local `Enclave` (or delegates via `token`), then runs UsherSign -> QuorumSign -> Submit.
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


pub fn finalize(rhex: &Rhex) -> Result<Rhex> {
    lattice::comms::submit::finalize_rhex(rhex)
}

// ============================================================================
// Wire <-> DAG Type Conversions
// ============================================================================

