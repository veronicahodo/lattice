use anyhow::Result;
use rhex::Rhex;
use serde::{Deserialize, Serialize};

/// Canonical CBOR envelope passed into a Wasm transform via `rhex_transform(ptr, len)`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransformInput {
    pub rhex: Rhex,
    pub scope_data: Vec<(String, Vec<Rhex>)>,
}

impl TransformInput {
    pub fn to_vec(&self) -> Result<Vec<u8>> {
        Ok(cbor2::to_canonical_vec(self)?)
    }

    pub fn from_slice(data: &[u8]) -> Result<Self> {
        Ok(cbor2::from_slice(data)?)
    }
}
