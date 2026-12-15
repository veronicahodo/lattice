use std::{collections::HashMap, fs, path::Path};

use anyhow::{Result, bail};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use iroh::PublicKey;
use lattice::{
    Rhex,
    rhex::{data::RhexData, signature::format_sigil},
};
use serde::{Deserialize, Serialize};

use lattice::util::log;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlockedEntry {
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until_gt: Option<u64>,
    pub created_gt: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WhitelistedEntry {
    pub note: String,
    pub created_gt: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct KeyAccessList {
    #[serde(default)]
    pub blocked_endpoints: HashMap<[u8; 32], BlockedEntry>,
    #[serde(default)]
    pub blocked_sigils: HashMap<[u8; 10], BlockedEntry>,
    #[serde(default)]
    pub whitelisted_endpoints: HashMap<[u8; 32], WhitelistedEntry>,
    #[serde(default)]
    pub whitelisted_sigils: HashMap<[u8; 10], WhitelistedEntry>,
}

impl KeyAccessList {
    pub fn load_or_default(path: &str) -> Self {
        if !Path::new(path).exists() {
            return Self::default();
        }
        match fs::read(path).ok().and_then(|b| cbor2::from_slice(&b).ok()) {
            Some(list) => list,
            None => {
                log::warn("access", format!("failed to decode {path}; starting with empty access list"));
                Self::default()
            }
        }
    }

    pub fn save(&self, path: &str) -> Result<()> {
        if let Some(parent) = Path::new(path).parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        let bytes = cbor2::to_canonical_vec(self)?;
        fs::write(path, bytes)?;
        Ok(())
    }

    pub fn is_whitelisted_endpoint(&self, pk: &PublicKey) -> bool {
        self.whitelisted_endpoints.contains_key(pk.as_bytes())
    }

    pub fn is_whitelisted_sigil(&self, sigil: &[u8; 10]) -> bool {
        self.whitelisted_sigils.contains_key(sigil)
    }

    pub fn is_blocked_endpoint(&self, pk: &PublicKey, now_gt: u64) -> Option<&str> {
        let entry = self.blocked_endpoints.get(pk.as_bytes())?;
        if let Some(until) = entry.until_gt
            && now_gt >= until
        {
            return None;
        }
        Some(&entry.reason)
    }

    pub fn is_blocked_sigil(&self, sigil: &[u8; 10], now_gt: u64) -> Option<&str> {
        let entry = self.blocked_sigils.get(sigil)?;
        if let Some(until) = entry.until_gt
            && now_gt >= until
        {
            return None;
        }
        Some(&entry.reason)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccessTargetReq {
    /// Either a SigilID (`xxxx-xxxx-xxxx-xxxx` / `💠...`) or a 32-byte base64url EndpointId.
    pub target: String,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub until_gt: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccessListSnapshot {
    pub blocked_endpoints: Vec<(String, BlockedEntry)>,
    pub blocked_sigils: Vec<(String, BlockedEntry)>,
    pub whitelisted_endpoints: Vec<(String, WhitelistedEntry)>,
    pub whitelisted_sigils: Vec<(String, WhitelistedEntry)>,
}

enum ParsedTarget {
    Sigil([u8; 10]),
    Endpoint([u8; 32]),
}

fn parse_target(raw: &str) -> Result<ParsedTarget> {
    let t = raw.trim();
    if let Some(sigil) = key::Key::parse_sigil_10(t) {
        return Ok(ParsedTarget::Sigil(sigil));
    }
    let decoded = URL_SAFE_NO_PAD
        .decode(t)
        .map_err(|_| anyhow::anyhow!("Target must be a SigilID or 32-byte base64url EndpointId"))?;
    let arr: [u8; 32] = decoded
        .try_into()
        .map_err(|_| anyhow::anyhow!("EndpointId must decode to 32 bytes"))?;
    Ok(ParsedTarget::Endpoint(arr))
}

fn decode_req(rhex: &Rhex) -> Result<AccessTargetReq> {
    let rd = RhexData::from_slice(&rhex.data)
        .map_err(|e| anyhow::anyhow!("Invalid access request RhexData: {e}"))?;
    match rd {
        RhexData::Binary(b) => Ok(cbor2::from_slice(&b)?),
        RhexData::Json(b) => Ok(serde_json::from_slice(&b)?),
        _ => bail!("Expected Binary or Json payload for access request"),
    }
}

pub fn handle_access_request(
    remote_pk: &PublicKey,
    rhex: &Rhex,
    access_list: &mut KeyAccessList,
    access_path: &str,
    self_pk: &PublicKey,
    self_sigil: &[u8; 10],
) -> Result<Vec<Rhex>> {
    if &rhex.intent.author != self_sigil && remote_pk != self_pk {
        bail!(
            "Unauthorized access-list request from {}",
            format_sigil(&rhex.intent.author)
        );
    }

    let now_gt = time::get_current_time();
    let mut reply = Rhex::reply_to(rhex, &"".to_string(), &None, &RhexData::None)?;

    match rhex.intent.rt.as_str() {
        "request:access.block" => {
            let req = decode_req(rhex)?;
            let entry = BlockedEntry {
                reason: req.reason.unwrap_or_else(|| "Abuse / rate violation".to_string()),
                until_gt: req.until_gt,
                created_gt: now_gt,
            };
            match parse_target(&req.target)? {
                ParsedTarget::Sigil(s) => {
                    access_list.whitelisted_sigils.remove(&s);
                    access_list.blocked_sigils.insert(s, entry);
                }
                ParsedTarget::Endpoint(e) => {
                    access_list.whitelisted_endpoints.remove(&e);
                    access_list.blocked_endpoints.insert(e, entry);
                }
            }
            access_list.save(access_path)?;
            let data = RhexData::Binary(cbor2::to_canonical_vec(&true)?);
            reply.intent.rt = "response:access.block".to_string();
            reply.data = data.to_vec()?;
            reply.intent.data_hash = Some(data.get_data_hash());
            Ok(vec![reply])
        }
        "request:access.unblock" => {
            let req = decode_req(rhex)?;
            let removed = match parse_target(&req.target)? {
                ParsedTarget::Sigil(s) => access_list.blocked_sigils.remove(&s).is_some(),
                ParsedTarget::Endpoint(e) => access_list.blocked_endpoints.remove(&e).is_some(),
            };
            access_list.save(access_path)?;
            let data = RhexData::Binary(cbor2::to_canonical_vec(&removed)?);
            reply.intent.rt = "response:access.unblock".to_string();
            reply.data = data.to_vec()?;
            reply.intent.data_hash = Some(data.get_data_hash());
            Ok(vec![reply])
        }
        "request:access.whitelist" => {
            let req = decode_req(rhex)?;
            let entry = WhitelistedEntry {
                note: req.reason.unwrap_or_else(|| "Whitelisted".to_string()),
                created_gt: now_gt,
            };
            match parse_target(&req.target)? {
                ParsedTarget::Sigil(s) => {
                    access_list.blocked_sigils.remove(&s);
                    access_list.whitelisted_sigils.insert(s, entry);
                }
                ParsedTarget::Endpoint(e) => {
                    access_list.blocked_endpoints.remove(&e);
                    access_list.whitelisted_endpoints.insert(e, entry);
                }
            }
            access_list.save(access_path)?;
            let data = RhexData::Binary(cbor2::to_canonical_vec(&true)?);
            reply.intent.rt = "response:access.whitelist".to_string();
            reply.data = data.to_vec()?;
            reply.intent.data_hash = Some(data.get_data_hash());
            Ok(vec![reply])
        }
        "request:access.unwhitelist" => {
            let req = decode_req(rhex)?;
            let removed = match parse_target(&req.target)? {
                ParsedTarget::Sigil(s) => access_list.whitelisted_sigils.remove(&s).is_some(),
                ParsedTarget::Endpoint(e) => access_list.whitelisted_endpoints.remove(&e).is_some(),
            };
            access_list.save(access_path)?;
            let data = RhexData::Binary(cbor2::to_canonical_vec(&removed)?);
            reply.intent.rt = "response:access.unwhitelist".to_string();
            reply.data = data.to_vec()?;
            reply.intent.data_hash = Some(data.get_data_hash());
            Ok(vec![reply])
        }
        "request:access.list" => {
            let snap = AccessListSnapshot {
                blocked_endpoints: access_list
                    .blocked_endpoints
                    .iter()
                    .map(|(k, v)| (URL_SAFE_NO_PAD.encode(k), v.clone()))
                    .collect(),
                blocked_sigils: access_list
                    .blocked_sigils
                    .iter()
                    .map(|(k, v)| (format_sigil(k), v.clone()))
                    .collect(),
                whitelisted_endpoints: access_list
                    .whitelisted_endpoints
                    .iter()
                    .map(|(k, v)| (URL_SAFE_NO_PAD.encode(k), v.clone()))
                    .collect(),
                whitelisted_sigils: access_list
                    .whitelisted_sigils
                    .iter()
                    .map(|(k, v)| (format_sigil(k), v.clone()))
                    .collect(),
            };
            let data = RhexData::Json(serde_json::to_vec(&snap)?);
            reply.intent.rt = "response:access.list".to_string();
            reply.data = data.to_vec()?;
            reply.intent.data_hash = Some(data.get_data_hash());
            Ok(vec![reply])
        }
        _ => Ok(vec![]),
    }
}
