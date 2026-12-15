use lattice::util::log;
use std::fs;
use std::path::PathBuf;

use anyhow::{Result, bail};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use lattice::comms::{
    chatter::{ChatterRequest, ChatterRequestType, ChatterResponseType},
    submit::{PeerClient, finalize_rhex},
};
use iroh::PublicKey;
use key::{Key, enclave::Enclave};
use lattice::{
    Rhex,
    rhex::{
        data::RhexData,
        intent::RhexIntent,
        rt_structs::{
            data::RtRecordData,
            request::RtRequestRhex,
            swarm::{
                ShareAllocation, StorageMedium, StorageShareConfig, SwarmInvitePayload,
                SwarmJoinClaim, compute_join_proof, parse_lattice_uri,
            },
        },
        signature::{RhexSignature, RhexSignatureType},
    },
};

use crate::setup::helpers::{import_or_generate_key, is_node_already_enrolled, write_node_config};

pub async fn run_join(uri: String, usher: Option<String>, key_b64: Option<String>, key_file: Option<String>, dir: String, medium: String, percent: f32) -> Result<()> {
    let parsed = parse_lattice_uri(&uri)?;
    let ticket_scope = parsed.scope.clone();
    let base = dir.trim_end_matches('/');
    let keys_dir = format!("{base}/keys/");
    fs::create_dir_all(&keys_dir)?;
    fs::create_dir_all(format!("{base}/scopes/"))?;
    fs::create_dir_all(format!("{base}/trans/"))?;
    fs::create_dir_all(format!("{base}/bootstrap/"))?;

    let mut enc = Enclave::new(Some(&keys_dir));
    enc.populate()?;
    if key_file.is_some() || enc.keys.is_empty() {
        let k = import_or_generate_key(&keys_dir, "node", key_file.as_deref())?;
        enc.populate()?;
        if key_file.is_none() {
            log::ok("join", format!("generated node key 💠{}", k.to_sigid_id()));
        }
    }
    let node_pk = PublicKey::from_bytes(&enc.keys[0])?;
    let sigil = enc.sigil_for_iroh(&node_pk)?;
    let addr = match usher.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(u) => {
            let b: [u8; 32] = URL_SAFE_NO_PAD
                .decode(u)?
                .try_into()
                .map_err(|_| anyhow::anyhow!("Invalid --usher length (expected 32 bytes)"))?;
            PublicKey::from_bytes(&b)?
        }
        None => match parsed.sigil {
            Some(s) => *enc
                .sigils
                .get(&s)
                .ok_or_else(|| anyhow::anyhow!("Usher SigilID not in local enclave; pass --usher <endpoint_b64>"))?,
            None => bail!("Provide --usher <endpoint_b64> or include <sigil>: in the URI"),
        },
    };
    let node_id_b64 = URL_SAFE_NO_PAD.encode(node_pk.as_bytes());
    let sigil_str = Key::format_sigil_10(&sigil);

    let client = PeerClient::bind_default().await?;
    if is_node_already_enrolled(&client, addr, &enc, sigil, &ticket_scope, &node_id_b64).await {
        client.close().await;
        log::ok("join", format!("key 💠{sigil_str} already enrolled in swarm; skipping challenge"));
        let share = StorageShareConfig {
            medium: if medium == "ram" {
                StorageMedium::Ram
            } else {
                StorageMedium::Disk
            },
            allocation: ShareAllocation::Percent { percent },
        };
        let cfg_path = write_node_config(
            base,
            sigil,
            Some(URL_SAFE_NO_PAD.encode(addr.as_bytes())),
            Some(ticket_scope),
            share,
        )?;
        println!("Start node: usher-iroh listen --config {cfg_path}");
        return Ok(());
    }

    let id_str = parsed
        .id
        .ok_or_else(|| anyhow::anyhow!("Invite URI must include a record ID or @alias (e.g. lattice://swarm/@invite)"))?;
    let key_raw = key_b64
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow::anyhow!("--key <secret_b64> is required for new nodes not yet enrolled in the swarm"))?;
    let invite_secret: [u8; 32] = URL_SAFE_NO_PAD
        .decode(key_raw)?
        .try_into()
        .map_err(|_| anyhow::anyhow!("Invalid --key (expected 32-byte base64url)"))?;

    let res: Result<SwarmInvitePayload> = async {
        let req_struct = RtRequestRhex {
            identifiers: vec![id_str],
            include_data: Some(true),
            max_inline_bytes: None,
        };
        let q_data = RhexData::Binary(req_struct.to_vec()?);
        let mut q_int = RhexIntent::new();
        q_int.scope = ticket_scope.clone();
        q_int.author = sigil;
        q_int.usher = addr;
        q_int.rt = "query:rhex".to_string();
        q_int.data_hash = Some(q_data.get_data_hash());
        let mut q_rhex = Rhex::build_with(&q_int, &None, &vec![], &Some(q_data.to_vec()?));
        let q_hash = q_rhex.get_hash(RhexSignatureType::Author);
        let (qpq, qpk, qsig) = enc.sign_agile_sigil(&sigil, &q_hash)?;
        q_rhex.sigs.push(RhexSignature::from_agile_inline(qpq, qpk, qsig, RhexSignatureType::Author));

        let q_resp = client
            .send(vec![ChatterRequest {
                version: 0,
                address: addr,
                request: ChatterRequestType::Submit(q_rhex),
            }])
            .await?;
        let invite_rhex = q_resp
            .first()
            .and_then(|r| r.payload.first())
            .ok_or_else(|| anyhow::anyhow!("Invite R⬢ not found on usher"))?;
        let rd = RhexData::from_slice(&invite_rhex.data)
            .map_err(|e| anyhow::anyhow!("Invalid invite RhexData: {e}"))?;
        let rec = RtRecordData::from_rhex_data(&rd)?;
        let dec = rec.decrypt_json(&invite_secret, Some(ticket_scope.as_str()))?;
        let invite: SwarmInvitePayload = serde_json::from_value(dec)?;
        let now = time::get_current_time();
        if now > invite.expires_at_ms {
            bail!("Invite ticket has expired");
        }

        // Fetch current `swarm` head
        let mut h_int = RhexIntent::new();
        h_int.scope = invite.swarm_scope.clone();
        h_int.author = sigil;
        h_int.usher = addr;
        h_int.rt = "query:head".to_string();
        let mut h_rhex = Rhex::build_with(&h_int, &None, &vec![], &None);
        let h_hash = h_rhex.get_hash(RhexSignatureType::Author);
        let (hpq, hpk, hsig) = enc.sign_agile_sigil(&sigil, &h_hash)?;
        h_rhex.sigs.push(RhexSignature::from_agile_inline(hpq, hpk, hsig, RhexSignatureType::Author));
        let h_resp = client
            .send(vec![ChatterRequest {
                version: 0,
                address: addr,
                request: ChatterRequestType::Submit(h_rhex),
            }])
            .await?;
        let prev = h_resp
            .first()
            .and_then(|r| r.payload.first())
            .and_then(|p| RhexData::from_slice(&p.data).ok())
            .and_then(|rd| match rd {
                RhexData::Binary(b) => cbor2::from_slice::<Option<[u8; 32]>>(&b).ok().flatten(),
                _ => None,
            });

        let pq_pk_b64 = enc
            .disk_get(&node_pk)?
            .pq_pk
            .map(|b| URL_SAFE_NO_PAD.encode(b))
            .unwrap_or_default();
        let claim = SwarmJoinClaim {
            kind: "swarm:join_claim".to_string(),
            node_id: node_id_b64.clone(),
            sigil: format!("💠{sigil_str}"),
            pq_pk_b64,
            invite_id_hex: invite.invite_id_hex.clone(),
            invite_secret_b64: URL_SAFE_NO_PAD.encode(invite_secret),
            proof_hex: hex::encode(compute_join_proof(&invite_secret, &node_id_b64)),
            claimed_at_ms: now,
        };
        let claim_data = RtRecordData::plain_json(serde_json::to_value(&claim)?).to_rhex_data()?;
        let mut c_int = RhexIntent::new();
        c_int.prev = prev;
        c_int.scope = invite.swarm_scope.clone();
        c_int.author = sigil;
        c_int.usher = addr;
        c_int.rt = "swarm:claim".to_string();
        c_int.schema = Some("lattice://schema.swarm.join_claim/@0".to_string());
        c_int.data_hash = Some(claim_data.get_data_hash());
        let mut c_rhex = Rhex::build_with(&c_int, &None, &vec![], &Some(claim_data.to_vec()?));
        let c_hash = c_rhex.get_hash(RhexSignatureType::Author);
        let (cpq, cpk, csig) = enc.sign_agile_sigil(&sigil, &c_hash)?;
        c_rhex.sigs.push(RhexSignature::from_agile_inline(cpq, cpk, csig, RhexSignatureType::Author));

        client.usher_sign(0, addr, &mut c_rhex).await?;
        client.quorum_sign(0, addr, &mut c_rhex).await?;
        let final_claim = finalize_rhex(&c_rhex)?;
        let resp = client
            .send(vec![ChatterRequest {
                version: 0,
                address: addr,
                request: ChatterRequestType::Submit(final_claim),
            }])
            .await?;
        match resp.first().map(|r| &r.response) {
            Some(ChatterResponseType::Appended { .. }) => Ok(invite),
            other => bail!("Join claim failed: {other:?}"),
        }
    }
    .await;
    client.close().await;
    let invite = res?;

    let share = StorageShareConfig {
        medium: if medium == "ram" {
            StorageMedium::Ram
        } else {
            StorageMedium::Disk
        },
        allocation: ShareAllocation::Percent { percent },
    };
    let cfg_path = write_node_config(
        base,
        sigil,
        Some(URL_SAFE_NO_PAD.encode(addr.as_bytes())),
        Some(invite.swarm_scope),
        share,
    )?;
    let _ = PathBuf::from(&cfg_path);
    log::ok("join", format!("enrolled 💠{sigil_str}; config written to {cfg_path}"));
    println!("Start node: usher-iroh listen --config {cfg_path}");
    Ok(())
}
