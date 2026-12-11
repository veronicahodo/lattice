use anyhow::{Result, bail};
use iroh::PublicKey;
use key::{
    crypto::{
        EncryptedEnvelope, decrypt_record_data, derive_key_from_enclave, encrypt_record_data,
        key_id_for_pubkey, try_decrypt_with_enclave,
    },
    enclave::Enclave,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    data::RhexData,
};

/// Payload representation for `record:data` records, supporting both plaintext
/// structured/binary data and authenticated `EncryptedEnvelope` payloads.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum RtRecordData {
    Plain {
        content_type: String,
        payload: Value,
    },
    Encrypted {
        envelope: EncryptedEnvelope,
    },
}

impl RtRecordData {
    pub fn plain_json(payload: Value) -> Self {
        Self::Plain {
            content_type: "application/json".to_string(),
            payload,
        }
    }

    pub fn encrypt_json(
        payload: &Value,
        scope_key: &[u8; 32],
        key_id: impl Into<String>,
        scope: impl Into<String>,
    ) -> Result<Self> {
        let plaintext = serde_json::to_vec(payload)?;
        let envelope = encrypt_record_data(scope_key, key_id, scope, "record:data", &plaintext)?;
        Ok(Self::Encrypted { envelope })
    }

    pub fn encrypt_with_enclave(
        payload: &Value,
        enclave: &Enclave,
        pk: &PublicKey,
        scope: &str,
    ) -> Result<Self> {
        let scope_key = derive_key_from_enclave(enclave, pk, scope)?;
        let key_id = enclave
            .sigil_for_iroh(pk)
            .map(|s| format!("💠{}", key::Key::format_sigil_10(&s)))
            .unwrap_or_else(|_| key_id_for_pubkey(pk));
        Self::encrypt_json(payload, &scope_key, key_id, scope)
    }

    pub fn is_encrypted(&self) -> bool {
        matches!(self, Self::Encrypted { .. })
    }

    pub fn decrypt_bytes(&self, scope_key: &[u8; 32], expected_scope: Option<&str>) -> Result<Vec<u8>> {
        match self {
            Self::Plain { payload, .. } => Ok(serde_json::to_vec(payload)?),
            Self::Encrypted { envelope } => decrypt_record_data(scope_key, expected_scope, envelope),
        }
    }

    pub fn decrypt_json(&self, scope_key: &[u8; 32], expected_scope: Option<&str>) -> Result<Value> {
        match self {
            Self::Plain { payload, .. } => Ok(payload.clone()),
            Self::Encrypted { envelope } => {
                let bytes = decrypt_record_data(scope_key, expected_scope, envelope)?;
                Ok(serde_json::from_slice(&bytes)?)
            }
        }
    }

    pub fn decrypt_with_enclave(
        &self,
        enclave: &Enclave,
        expected_scope: Option<&str>,
    ) -> Result<(Option<PublicKey>, Value)> {
        match self {
            Self::Plain { payload, .. } => Ok((None, payload.clone())),
            Self::Encrypted { envelope } => {
                let (pk, bytes) = try_decrypt_with_enclave(enclave, expected_scope, envelope)?;
                let val: Value = serde_json::from_slice(&bytes)?;
                Ok((Some(pk), val))
            }
        }
    }

    pub fn to_rhex_data(&self) -> Result<RhexData> {
        Ok(RhexData::Binary(cbor2::to_canonical_vec(self)?))
    }

    pub fn from_rhex_data(rd: &RhexData) -> Result<Self> {
        match rd {
            RhexData::Binary(bytes) => Ok(cbor2::from_slice(bytes)?),
            RhexData::Json(bytes) => {
                let val: Value = serde_json::from_slice(bytes)?;
                match val.get("mode").and_then(|m| m.as_str()) {
                    Some("plain") => Ok(Self::Plain {
                        content_type: val
                            .get("content_type")
                            .and_then(|v| v.as_str())
                            .unwrap_or("application/json")
                            .to_string(),
                        payload: val.get("payload").cloned().unwrap_or(Value::Null),
                    }),
                    Some("encrypted") => {
                        let env_val = val
                            .get("envelope")
                            .cloned()
                            .ok_or_else(|| anyhow::anyhow!("Missing envelope in encrypted record:data"))?;
                        Ok(Self::Encrypted {
                            envelope: serde_json::from_value(env_val)?,
                        })
                    }
                    _ => Ok(Self::plain_json(val)),
                }
            }
            _ => bail!("Unsupported RhexData variant for record:data"),
        }
    }

    pub fn from_raw_rhex_data(raw: &[u8]) -> Result<Self> {
        let rd: RhexData = cbor2::from_slice(raw)?;
        Self::from_rhex_data(&rd)
    }
}

