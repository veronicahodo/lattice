use anyhow::Result;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

mod pq_pairs_bytes {
    use super::*;
    pub fn serialize<S: Serializer>(
        pairs: &Vec<([u8; 10], Vec<u8>)>,
        ser: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        let refs: Vec<([u8; 10], &serde_bytes::Bytes)> = pairs
            .iter()
            .map(|(s, b)| (*s, serde_bytes::Bytes::new(b)))
            .collect();
        refs.serialize(ser)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        de: D,
    ) -> std::result::Result<Vec<([u8; 10], Vec<u8>)>, D::Error> {
        let raw: Vec<([u8; 10], serde_bytes::ByteBuf)> = Vec::deserialize(de)?;
        Ok(raw.into_iter().map(|(s, b)| (s, b.into_vec())).collect())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RtKeyGrant {
    pub groups: Vec<String>,
    pub keys: Vec<[u8; 10]>,
    #[serde(default, with = "pq_pairs_bytes")]
    pub pq_keys: Vec<([u8; 10], Vec<u8>)>,
    pub eff: u64,
    pub exp: u64,
}

impl RtKeyGrant {
    pub fn from_slice(slice: &Vec<u8>) -> Result<Self> {
        Ok(cbor2::from_slice(slice)?)
    }

    pub fn to_vec(&self) -> Result<Vec<u8>> {
        Ok(cbor2::to_canonical_vec(self)?)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RtKeyRevoke {
    pub groups: Vec<String>,
    pub keys: Vec<[u8; 10]>,
}

impl RtKeyRevoke {
    pub fn from_slice(slice: &Vec<u8>) -> Result<Self> {
        Ok(cbor2::from_slice(slice)?)
    }

    pub fn to_vec(&self) -> Result<Vec<u8>> {
        Ok(cbor2::to_canonical_vec(self)?)
    }
}
