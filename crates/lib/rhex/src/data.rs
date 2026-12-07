use anyhow::Result;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::check::CheckStatus;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum RhexData {
    None,
    Json(#[serde(with = "serde_bytes")] Vec<u8>),
    Binary(#[serde(with = "serde_bytes")] Vec<u8>),
    Mixed {
        #[serde(with = "serde_bytes")]
        meta: Vec<u8>,
        #[serde(with = "serde_bytes")]
        binary: Vec<u8>,
    },
    Removed(String),
    BlobRef {
        hash: [u8; 32],
        size: u64,
        mime: String,
    },
}

impl RhexData {
    pub fn print(&self) -> String {
        match self {
            RhexData::None => "None".to_string(),
            RhexData::Json(json) => serde_json::to_string(json).unwrap(),
            RhexData::Binary(data) => URL_SAFE_NO_PAD.encode(data),
            RhexData::Mixed { meta, binary } => {
                let meta_str: Value = serde_json::from_slice(meta).unwrap();
                let binary_str = URL_SAFE_NO_PAD.encode(binary);
                format!("Meta: {}\n\t\tBinary: {}", meta_str, binary_str)
            }
            RhexData::Removed(s) => {
                format!("Removed (Reason: {})", s)
            }
            RhexData::BlobRef { hash, size, mime } => {
                format!("BlobRef (hash: {}, size: {} B, mime: {})", URL_SAFE_NO_PAD.encode(hash), size, mime)
            }
        }
    }

    pub fn to_vec(&self) -> Result<Vec<u8>> {
        Ok(cbor2::to_canonical_vec(self)?)
    }

    pub fn from_slice(slice: &Vec<u8>) -> Result<Self, CheckStatus> {
        let data = cbor2::from_slice::<Self>(slice);
        match data {
            Err(_) => Err(CheckStatus::DataFailedCborDecode),
            Ok(data) => Ok(data),
        }
    }

    pub fn get_hash(&self) -> [u8; 32] {
        let mut hasher = blake3::Hasher::new();
        hasher.update(&self.to_vec().unwrap());
        hasher.finalize().into()
    }

    pub fn get_data_hash(&self) -> [u8; 32] {
        let mut hasher = blake3::Hasher::new();
        let data = self.to_vec().unwrap();
        hasher.update(&data);
        hasher.update(&data);
        hasher.finalize().into()
    }

    pub fn get_type_string(&self) -> Result<String> {
        Ok(match self {
            RhexData::None => "none".to_string(),
            RhexData::Binary(_) => "binary".to_string(),
            RhexData::Mixed { meta: _, binary: _ } => "mixed".to_string(),
            RhexData::Json(_) => "json".to_string(),
            RhexData::Removed(_) => "removed".to_string(),
            RhexData::BlobRef { .. } => "blob_ref".to_string(),
        })
    }

    pub fn is_control_rt(rt: &str) -> bool {
        rt.starts_with("lattice:")
            || rt.starts_with("scope:")
            || rt.starts_with("policy:")
            || rt.starts_with("key:")
            || rt.starts_with("usher:")
            || rt.starts_with("alias:")
    }
}
