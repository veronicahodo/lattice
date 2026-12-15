
use anyhow::{Result, bail};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use lattice::comms::{
    chatter::{ChatterRequest, ChatterRequestType, ChatterResponseType},
    submit::{PeerClient, finalize_rhex},
};
use iroh::PublicKey;
use key::enclave::Enclave;
use lattice::{
    Rhex,
    rhex::{
        data::RhexData,
        intent::RhexIntent,
        rt_structs::{
            data::RtRecordData,
            swarm::{SwarmInvitePayload, compute_invite_id, format_lattice_uri},
        },
        signature::{RhexSignature, RhexSignatureType},
    },
};

use crate::{config::UsherIrohConfig};
pub async fn run_invite(config_path: String, scope: String, alias: Option<String>, ttl: u64, role: String, linked: Option<String>) -> Result<()> {
    let scope = scope.trim().to_ascii_lowercase();
    let cfg = UsherIrohConfig::from_disk(config_path)?;
    let addr = PublicKey::from_bytes(&cfg.usher_key)?;
    let mut enc = Enclave::new(Some(&cfg.enclave));
    enc.populate()?;
    let sigil = enc.sigil_for_iroh(&addr)?;

    let invite_secret: [u8; 32] = rand::random();
    let invite_id = compute_invite_id(&invite_secret);
    let now = time::get_current_time();
    let linked_scopes = linked
        .unwrap_or_default()
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();

    let payload = SwarmInvitePayload {
        invite_id_hex: hex::encode(invite_id),
        swarm_scope: scope.clone(),
        linked_scopes,
        gossip_peers: vec![URL_SAFE_NO_PAD.encode(addr.as_bytes())],
        role,
        issued_at_ms: now,
        expires_at_ms: now.saturating_add(ttl.saturating_mul(1000)),
    };
    let rec_data = RtRecordData::encrypt_json(
        &serde_json::to_value(&payload)?,
        &invite_secret,
        format!("invite:{}", &hex::encode(invite_id)[..12]),
        &scope,
    )?;
    let rhex_data = rec_data.to_rhex_data()?;

    let client = PeerClient::bind_default().await?;
    let res: Result<[u8; 32]> = async {
        // Fetch current `swarm` head via query:head
        let mut h_int = RhexIntent::new();
        h_int.scope = scope.clone();
        h_int.author = sigil;
        h_int.usher = addr;
        h_int.rt = "query:head".to_string();
        let mut h_rhex = Rhex::build_with(&h_int, &None, &vec![], &None);
        let h_hash = h_rhex.get_hash(RhexSignatureType::Author);
        let (hpq, hpk, hsig) = enc.sign_agile_sigil(&sigil, &h_hash)?;
        h_rhex.sigs.push(RhexSignature::from_agile_sigil(hpq, &hpk, hsig, RhexSignatureType::Author));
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

        let mut intent = RhexIntent::new();
        intent.prev = prev;
        intent.scope = scope.clone();
        intent.author = sigil;
        intent.usher = addr;
        intent.rt = "record:data".to_string();
        intent.schema = Some("lattice://schema.swarm.invite/@0".to_string());
        intent.data_hash = Some(rhex_data.get_data_hash());
        let mut rhex = Rhex::build_with(&intent, &None, &vec![], &Some(rhex_data.to_vec()?));
        let a_hash = rhex.get_hash(RhexSignatureType::Author);
        let (apq, apk, asig) = enc.sign_agile_sigil(&sigil, &a_hash)?;
        rhex.sigs.push(RhexSignature::from_agile_sigil(apq, &apk, asig, RhexSignatureType::Author));

        client.usher_sign(0, addr, &mut rhex).await?;
        client.quorum_sign(0, addr, &mut rhex).await?;
        let final_rhex = finalize_rhex(&rhex)?;
        let resp = client
            .send(vec![ChatterRequest {
                version: 0,
                address: addr,
                request: ChatterRequestType::Submit(final_rhex),
            }])
            .await?;
        match resp.first().map(|r| &r.response) {
            Some(ChatterResponseType::Appended { final_hash, .. }) => Ok(*final_hash),
            other => bail!("Invite append failed: {other:?}"),
        }
    }
    .await;
    let final_hash = res?;
    let mut id_str = hex::encode(final_hash);
    if let Some(raw_alias) = alias.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let label = raw_alias.trim_start_matches('@').to_ascii_lowercase();
        let alias_data = RhexData::Binary(
            lattice::rhex::rt_structs::alias::RtAliasSet {
                label: label.clone(),
                address: final_hash,
            }
            .to_vec()?,
        );
        let mut a_int = RhexIntent::new();
        a_int.prev = Some(final_hash);
        a_int.scope = scope.clone();
        a_int.author = sigil;
        a_int.usher = addr;
        a_int.rt = "alias:set".to_string();
        a_int.data_hash = Some(alias_data.get_data_hash());
        let mut a_rhex = Rhex::build_with(&a_int, &None, &vec![], &Some(alias_data.to_vec()?));
        let a_hash = a_rhex.get_hash(RhexSignatureType::Author);
        let (apq, apk, asig) = enc.sign_agile_sigil(&sigil, &a_hash)?;
        a_rhex.sigs.push(RhexSignature::from_agile_sigil(apq, &apk, asig, RhexSignatureType::Author));
        client.usher_sign(0, addr, &mut a_rhex).await?;
        client.quorum_sign(0, addr, &mut a_rhex).await?;
        let a_final = finalize_rhex(&a_rhex)?;
        let _ = client
            .send(vec![ChatterRequest {
                version: 0,
                address: addr,
                request: ChatterRequestType::Submit(a_final),
            }])
            .await?;
        id_str = format!("@{label}");
    }
    client.close().await;
    let uri = format_lattice_uri(Some(&sigil), &scope, Some(&id_str));
    let usher_b64 = URL_SAFE_NO_PAD.encode(addr.as_bytes());
    let key_b64 = URL_SAFE_NO_PAD.encode(invite_secret);
    println!("URI (expires in {ttl}s): {uri}");
    println!("Usher: {usher_b64}");
    println!("Key:   {key_b64}");
    println!("Join:  usher-iroh join \"{uri}\" --usher {usher_b64} --key {key_b64}");
    Ok(())
}

