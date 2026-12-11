use axum::{Json, extract::State};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use key::crypto::EncryptedEnvelope;
use rhex::rt_structs::data::RtRecordData;
use serde::{Deserialize, Serialize};

use super::{
    GatewayError, GatewayState,
    append::{resolve_author_endpoint, resolve_author_sigil},
};

#[derive(Debug, Deserialize)]
pub struct SwarmEncryptReq {
    pub scope: String,
    pub author: Option<String>,
    pub payload: serde_json::Value,
    #[serde(default)]
    pub one_time: bool,
    #[serde(default)]
    pub key_id: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct SwarmEncryptResp {
    pub record_data: RtRecordData,
    pub key_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub passkey: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct SwarmDecryptReq {
    pub scope: Option<String>,
    pub envelope: EncryptedEnvelope,
}

#[derive(Debug, Serialize)]
pub struct SwarmDecryptResp {
    pub payload: serde_json::Value,
}

pub async fn post_swarm_encrypt(
    State(state): State<GatewayState>,
    Json(req): Json<SwarmEncryptReq>,
) -> Result<Json<SwarmEncryptResp>, GatewayError> {
    if req.one_time {
        let secret: [u8; 32] = rand::random();
        let invite_id_hex = hex::encode(rhex::rt_structs::swarm::compute_invite_id(&secret));
        let mut payload = req.payload;
        if let Some(obj) = payload.as_object_mut()
            && obj.contains_key("invite_id_hex")
        {
            obj.insert(
                "invite_id_hex".to_string(),
                serde_json::Value::String(invite_id_hex.clone()),
            );
        }
        let key_id = req
            .key_id
            .unwrap_or_else(|| format!("invite:{}", &invite_id_hex[..12]));
        let rec = RtRecordData::encrypt_json(&payload, &secret, key_id.clone(), &req.scope)
            .map_err(|e| GatewayError::Internal(format!("One-time encrypt failed: {e}")))?;
        return Ok(Json(SwarmEncryptResp {
            record_data: rec,
            key_id,
            passkey: Some(URL_SAFE_NO_PAD.encode(secret)),
        }));
    }

    let author_sigil = resolve_author_sigil(req.author.as_deref(), &state.enclave).await?;
    let author_pk = resolve_author_endpoint(&author_sigil, &state.enclave).await?;
    let enclave = state.enclave.read().await;
    let rec = RtRecordData::encrypt_with_enclave(&req.payload, &enclave, &author_pk, &req.scope)
        .map_err(|e| GatewayError::Internal(format!("Encrypt failed: {e}")))?;
    let key_id = match &rec {
        RtRecordData::Encrypted { envelope } => envelope.key_id.clone(),
        _ => String::new(),
    };
    Ok(Json(SwarmEncryptResp {
        record_data: rec,
        key_id,
        passkey: None,
    }))
}

pub async fn post_swarm_decrypt(
    State(state): State<GatewayState>,
    Json(req): Json<SwarmDecryptReq>,
) -> Result<Json<SwarmDecryptResp>, GatewayError> {
    let rec = RtRecordData::Encrypted {
        envelope: req.envelope,
    };
    let enclave = state.enclave.read().await;
    let (_, payload) = rec
        .decrypt_with_enclave(&enclave, req.scope.as_deref())
        .map_err(|e| GatewayError::BadRequest(format!("Decrypt failed: {e}")))?;
    Ok(Json(SwarmDecryptResp { payload }))
}

