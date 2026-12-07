use anyhow::{Result, bail};
use iroh::PublicKey;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

mod pq_usher_pairs_bytes {
    use super::*;
    pub fn serialize<S: Serializer>(
        pairs: &Vec<(PublicKey, Vec<u8>)>,
        ser: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        let refs: Vec<(PublicKey, &serde_bytes::Bytes)> = pairs
            .iter()
            .map(|(pk, b)| (*pk, serde_bytes::Bytes::new(b)))
            .collect();
        refs.serialize(ser)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        de: D,
    ) -> std::result::Result<Vec<(PublicKey, Vec<u8>)>, D::Error> {
        let raw: Vec<(PublicKey, serde_bytes::ByteBuf)> = Vec::deserialize(de)?;
        Ok(raw.into_iter().map(|(pk, b)| (pk, b.into_vec())).collect())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RtUsherAssign {
    pub roles: Vec<UsherRole>,
    pub keys: Vec<PublicKey>,
    #[serde(default, with = "pq_usher_pairs_bytes")]
    pub pq_keys: Vec<(PublicKey, Vec<u8>)>,
    pub eff: u64,
    pub exp: u64,
}

impl RtUsherAssign {
    pub fn from_slice(slice: &Vec<u8>) -> Result<Self> {
        Ok(cbor2::from_slice(slice)?)
    }

    pub fn to_vec(&self) -> Result<Vec<u8>> {
        Ok(cbor2::to_canonical_vec(self)?)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RtUsherMirror {
    pub keys: Vec<PublicKey>,
    pub eff: u64,
    pub exp: u64,
}

impl RtUsherMirror {
    pub fn from_slice(slice: &Vec<u8>) -> Result<Self> {
        Ok(cbor2::from_slice(slice)?)
    }

    pub fn to_vec(&self) -> Result<Vec<u8>> {
        Ok(cbor2::to_canonical_vec(self)?)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RtUsherDismiss {
    pub roles: Vec<UsherRole>,
    pub keys: Vec<PublicKey>,
}

impl RtUsherDismiss {
    pub fn from_slice(slice: &Vec<u8>) -> Result<Self> {
        Ok(cbor2::from_slice(slice)?)
    }

    pub fn to_vec(&self) -> Result<Vec<u8>> {
        Ok(cbor2::to_canonical_vec(self)?)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Hash)]
pub enum UsherRole {
    Actor,
    Mirror,
    Cache,
    Quorum,
    Observer,
    Other,
}

impl UsherRole {
    pub fn to_str(&self) -> Result<String> {
        let string = match self {
            UsherRole::Actor => "actor".to_string(),
            UsherRole::Cache => "cache".to_string(),
            UsherRole::Mirror => "mirror".to_string(),
            UsherRole::Quorum => "quorum".to_string(),
            UsherRole::Observer => "observer".to_string(),
            UsherRole::Other => "other".to_string(),
        };
        Ok(string)
    }

    pub fn from_string(string: &String) -> Result<Self> {
        let role = match string.as_str() {
            "actor" => UsherRole::Actor,
            "cache" => UsherRole::Cache,
            "mirror" => UsherRole::Mirror,
            "quorum" => UsherRole::Quorum,
            "observer" => UsherRole::Observer,
            "other" => UsherRole::Other,
            _ => bail!("Invalid type in UsherRole::from_string"),
        };
        Ok(role)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UsherAssignment {
    pub issued: u64,
    pub priority: u8,
    pub roles: Vec<UsherRole>,
    pub eff: u64,
    pub exp: u64,
    pub by: [u8; 32],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UsherStatus {
    pub issued: u64,
    pub eff: u64,
    pub exp: u64,
    pub by: [u8; 10],
}
