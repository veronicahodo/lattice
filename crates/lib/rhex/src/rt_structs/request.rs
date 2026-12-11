use std::collections::HashMap;

use anyhow::{Result, bail};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RtRequestRhex {
    pub identifiers: Vec<String>,
    #[serde(default)]
    pub include_data: Option<bool>,
    #[serde(default)]
    pub max_inline_bytes: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RtRequestBlob {
    pub hash: [u8; 32],
    #[serde(default)]
    pub offset: u64,
    #[serde(default)]
    pub len: Option<u64>,
}

impl RtRequestBlob {
    pub fn from_slice(slice: &[u8]) -> Result<Self> {
        Ok(cbor2::from_slice(slice)?)
    }

    pub fn to_vec(&self) -> Result<Vec<u8>> {
        Ok(cbor2::to_canonical_vec(self)?)
    }
}

impl RtRequestRhex {
    pub fn from_slice(slice: &Vec<u8>) -> Result<Self> {
        Ok(cbor2::from_slice(slice)?)
    }

    pub fn to_vec(&self) -> Result<Vec<u8>> {
        Ok(cbor2::to_canonical_vec(self)?)
    }

    pub fn identifiers_to_addresses(
        &self,
        aliases: &HashMap<String, [u8; 32]>,
    ) -> Result<Vec<[u8; 32]>> {
        self.identifiers_to_addresses_with_head(aliases, None)
    }

    pub fn identifiers_to_addresses_with_head(
        &self,
        aliases: &HashMap<String, [u8; 32]>,
        head: Option<[u8; 32]>,
    ) -> Result<Vec<[u8; 32]>> {
        let mut output = Vec::new();
        for i in &self.identifiers {
            if let Some(alias) = i.strip_prefix('@') {
                let key = alias.to_ascii_lowercase();
                let address = aliases.get(&key).or_else(|| aliases.get(alias)).copied();
                let resolved = match address {
                    Some(addr) => addr,
                    None if key == "latest" => head.ok_or_else(|| {
                        anyhow::anyhow!("Alias not resolved: @latest (scope has no head)")
                    })?,
                    None => bail!("Alias not resolved: @{key}"),
                };
                output.push(resolved);
            } else if let Some(h) = i.strip_prefix("hex:") {
                let address: [u8; 32] = hex::decode(h.trim())?
                    .try_into()
                    .map_err(|_| anyhow::anyhow!("Invalid hex identifier length"))?;
                output.push(address);
            } else if let Some(b) = i.strip_prefix("base64:") {
                let address: [u8; 32] = URL_SAFE_NO_PAD
                    .decode(b.trim())?
                    .try_into()
                    .map_err(|_| anyhow::anyhow!("Invalid base64 identifier length"))?;
                output.push(address);
            } else if i.len() == 64 && i.chars().all(|c| c.is_ascii_hexdigit()) {
                let address: [u8; 32] = hex::decode(i)?
                    .try_into()
                    .map_err(|_| anyhow::anyhow!("Invalid hex identifier length"))?;
                output.push(address);
            }
        }

        Ok(output)
    }
}
