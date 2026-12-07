use anyhow::Result;
use rhex::{data::RhexData, intent::RhexIntent};
use serde::{Deserialize, Serialize};

use crate::error::TransformError;

/// A follow-up record emitted by an `Appending` transform, carrying both
/// the `RhexIntent` and its canonical CBOR `RhexData` bytes.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutboundRecord {
    pub intent: RhexIntent,
    #[serde(default)]
    pub data: Vec<u8>,
}

/// # TransformOutput
/// Deserialized from the plugin's CBOR output buffer, carrying outbound
/// intents/records and optional errors.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransformOutput {
    #[serde(default)]
    pub outbound_intents: Option<Vec<RhexIntent>>,
    #[serde(default)]
    pub outbound_records: Option<Vec<OutboundRecord>>,
    #[serde(default)]
    pub err: Option<Vec<TransformError>>,
}

impl TransformOutput {
    pub fn new() -> Self {
        Self {
            outbound_intents: None,
            outbound_records: None,
            err: None,
        }
    }

    pub fn push_intent(&mut self, intent: RhexIntent) {
        self.outbound_intents
            .get_or_insert_with(Vec::new)
            .push(intent);
    }

    pub fn push_record(&mut self, mut intent: RhexIntent, data: &RhexData) -> Result<()> {
        intent.data_hash = Some(data.get_data_hash());
        let bytes = data.to_vec()?;
        self.outbound_records
            .get_or_insert_with(Vec::new)
            .push(OutboundRecord {
                intent,
                data: bytes,
            });
        Ok(())
    }

    /// Returns true if the transform should cause the current action to fail.
    pub fn fatal_error(&self) -> bool {
        if let Some(errs) = self.err.as_ref() {
            for err in errs {
                if err.severity == crate::error::TransformErrorSeverity::Fatal
                    || err.severity == crate::error::TransformErrorSeverity::Error
                {
                    return true;
                }
            }
        }
        false
    }

    pub fn from_slice(data: &[u8]) -> Result<Self> {
        Ok(cbor2::from_slice::<Self>(data)?)
    }
}
