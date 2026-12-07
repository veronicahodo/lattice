use anyhow::{Result, bail};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use comms::{
    chatter::{ChatterRequest, ChatterRequestType, ChatterResponseType},
    submit::{PeerClient, finalize_rhex},
};
use iroh::PublicKey;
use key::enclave::Enclave;
use scope::rhex::{
    Rhex,
    data::RhexData,
    intent::RhexIntent,
    rt_structs::{
        data::RtRecordData,
        request::RtRequestRhex,
        swarm::{
            ShareAllocation, StorageMedium, SwarmInvitePayload, SwarmJoinClaim, SwarmPeerEntry,
            compute_invite_id, compute_join_proof, format_lattice_uri, parse_lattice_uri,
        },
    },
    signature::{RhexSignature, RhexSignatureType},
};

use crate::cli::SwarmCommands;
use crate::get_head::get_head_from_lattice;

fn decode_pubkey(s: &str) -> Result<PublicKey> {
    let bytes: [u8; 32] = URL_SAFE_NO_PAD
        .decode(s.trim())?
        .try_into()
        .map_err(|_| anyhow::anyhow!("Expected 32-byte base64url key"))?;
    Ok(PublicKey::from_bytes(&bytes)?)
}

fn load_enclave_and_first_key(enclave_path: Option<&str>, create_if_empty: bool) -> Result<(Enclave, PublicKey, [u8; 10])> {
    load_enclave_with_keyfile(enclave_path, create_if_empty, None)
}

fn load_enclave_with_keyfile(
    enclave_path: Option<&str>,
    create_if_empty: bool,
    key_file: Option<&str>,
) -> Result<(Enclave, PublicKey, [u8; 10])> {
    let path_str = enclave_path.unwrap_or("./keys").to_string();
    let mut enc = Enclave::new(Some(&path_str));
    enc.populate()?;
    if let Some(kf) = key_file.map(str::trim).filter(|s| !s.is_empty()) {
        let mut k = key::Key::from_slice(&std::fs::read(kf)?)?;
        k.ensure_falcon512();
        let pk = k.pk.ok_or_else(|| anyhow::anyhow!("Imported key missing public key"))?;
        std::fs::create_dir_all(&path_str)?;
        std::fs::write(format!("{path_str}/{}.key", hex::encode(pk.as_bytes())), k.to_vec()?)?;
        enc.populate()?;
        println!("Imported Falcon-512 key: 💠{}", k.to_sigid_id());
    } else if enc.keys.is_empty() && create_if_empty {
        let k = key::Key::generate(Some("swarm-node".to_string()), None, None);
        let pk = k.pk.unwrap();
        std::fs::create_dir_all(&path_str)?;
        std::fs::write(format!("{path_str}/{}.key", hex::encode(pk.as_bytes())), k.to_vec()?)?;
        enc.populate()?;
        println!("Generated new Falcon-512 node key: 💠{}", k.to_sigid_id());
    }
    let first = enc
        .keys
        .first()
        .copied()
        .ok_or_else(|| anyhow::anyhow!("No keys in enclave '{path_str}'"))?;
    let pk = PublicKey::from_bytes(&first)?;
    let sigil = enc.sigil_for_iroh(&pk)?;
    Ok((enc, pk, sigil))
}

fn sign_author_local(enc: &Enclave, rhex: &mut Rhex, inline: bool) -> Result<()> {
    let hash = rhex.get_hash(RhexSignatureType::Author);
    let (is_pq, pk_bytes, sig) = enc.sign_agile_sigil(&rhex.intent.author, &hash)?;
    rhex.sigs.push(if inline {
        RhexSignature::from_agile_inline(is_pq, pk_bytes, sig, RhexSignatureType::Author)
    } else {
        RhexSignature::from_agile_sigil(is_pq, &pk_bytes, sig, RhexSignatureType::Author)
    });
    Ok(())
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub async fn run(action: SwarmCommands) -> Result<()> {
    match action {
        SwarmCommands::Nodes { address, enclave } => {
            let addr = decode_pubkey(&address)?;
            let (enc, _, sigil) = load_enclave_and_first_key(enclave.as_deref(), false)?;
            let mut intent = RhexIntent::new();
            intent.scope = String::new();
            intent.author = sigil;
            intent.usher = addr;
            intent.rt = "request:swarm_nodes".to_string();
            let mut rhex = Rhex::build_with(&intent, &None, &vec![], &None);
            sign_author_local(&enc, &mut rhex, false)?;

            let client = PeerClient::bind_default().await?;
            let resp = client
                .send(vec![ChatterRequest {
                    version: 0,
                    address: addr,
                    request: ChatterRequestType::Submit(rhex),
                }])
                .await;
            client.close().await;
            let resp = resp?;
            if let Some(first) = resp.first()
                && let Some(reply) = first.payload.first()
                && let Ok(RhexData::Binary(bytes)) = RhexData::from_slice(&reply.data)
                && let Ok(nodes) = cbor2::from_slice::<Vec<SwarmPeerEntry>>(&bytes)
            {
                for n in nodes {
                    println!(
                        "{} | {} | approved={} | medium={:?} | used={} / {} B",
                        n.status.sigil,
                        n.status.node_id,
                        n.approved,
                        n.status.medium,
                        n.status.used_bytes,
                        n.status.shared_quota_bytes
                    );
                }
            }
            Ok(())
        }
        SwarmCommands::Approve { address, node, enclave } => {
            let addr = decode_pubkey(&address)?;
            let (enc, _, sigil) = load_enclave_and_first_key(enclave.as_deref(), false)?;
            let data = RhexData::Binary(cbor2::to_canonical_vec(&node)?);
            let mut intent = RhexIntent::new();
            intent.scope = String::new();
            intent.author = sigil;
            intent.usher = addr;
            intent.rt = "request:swarm_approve".to_string();
            intent.data_hash = Some(data.get_data_hash());
            let mut rhex = Rhex::build_with(&intent, &None, &vec![], &Some(data.to_vec()?));
            sign_author_local(&enc, &mut rhex, false)?;

            let client = PeerClient::bind_default().await?;
            let resp = client
                .send(vec![ChatterRequest {
                    version: 0,
                    address: addr,
                    request: ChatterRequestType::Submit(rhex),
                }])
                .await;
            client.close().await;
            let resp = resp?;
            println!("Approve result: {:?}", resp.first().map(|r| &r.response));
            Ok(())
        }
        SwarmCommands::Inspect { scope, address, enclave } => {
            let addr = decode_pubkey(&address)?;
            let (enc, _, sigil) = load_enclave_and_first_key(enclave.as_deref(), false)?;
            let req_struct = RtRequestRhex {
                identifiers: vec![],
                include_data: Some(true),
                max_inline_bytes: None,
            };
            let data = RhexData::Binary(req_struct.to_vec()?);
            let mut intent = RhexIntent::new();
            intent.scope = scope.clone();
            intent.author = sigil;
            intent.usher = addr;
            intent.rt = "query:rhex".to_string();
            intent.data_hash = Some(data.get_data_hash());
            let mut rhex = Rhex::build_with(&intent, &None, &vec![], &Some(data.to_vec()?));
            sign_author_local(&enc, &mut rhex, false)?;

            let client = PeerClient::bind_default().await?;
            let resp = client
                .send(vec![ChatterRequest {
                    version: 0,
                    address: addr,
                    request: ChatterRequestType::Submit(rhex),
                }])
                .await;
            client.close().await;
            let resp = resp?;
            if let Some(first) = resp.first() {
                for r in &first.payload {
                    let h = r.curr.map(|c| URL_SAFE_NO_PAD.encode(c)).unwrap_or_default();
                    println!(
                        "{} | {} | author={} | {} B",
                        h,
                        r.intent.rt,
                        key::Key::format_sigil_10(&r.intent.author),
                        r.data.len()
                    );
                }
            }
            Ok(())
        }
        SwarmCommands::Invite {
            scope,
            address,
            alias,
            ttl,
            role,
            linked,
            enclave,
        } => {
            let scope = scope.trim().to_ascii_lowercase();
            let addr = decode_pubkey(&address)?;
            let enc_path_opt = enclave.as_deref().map(|s| s.to_string());
            let (enc, pk, sigil) = load_enclave_and_first_key(enclave.as_deref(), false)?;
            let invite_secret: [u8; 32] = rand::random();
            let invite_id = compute_invite_id(&invite_secret);
            let now = now_ms();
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
            let prev = get_head_from_lattice(&sigil, &addr, &scope, enc_path_opt.as_ref()).await?;

            let mut intent = RhexIntent::new();
            intent.prev = prev;
            intent.scope = scope.clone();
            intent.author = sigil;
            intent.usher = addr;
            intent.rt = "record:data".to_string();
            intent.schema = Some("lattice://schema.swarm.invite/@0".to_string());
            intent.data_hash = Some(rhex_data.get_data_hash());

            let mut rhex = Rhex::build_with(&intent, &None, &vec![], &Some(rhex_data.to_vec()?));
            sign_author_local(&enc, &mut rhex, false)?;

            let client = PeerClient::bind_default().await?;
            let res: Result<[u8; 32]> = async {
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
            client.close().await;
            let final_hash = res?;
            let _ = pk;
            let mut id_str = hex::encode(final_hash);
            if let Some(raw_alias) = alias.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                let label = raw_alias.trim_start_matches('@').to_ascii_lowercase();
                let alias_data = RhexData::Binary(
                    scope::rhex::rt_structs::alias::RtAliasSet {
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
                sign_author_local(&enc, &mut a_rhex, false)?;
                let a_client = PeerClient::bind_default().await?;
                let a_res: Result<()> = async {
                    a_client.usher_sign(0, addr, &mut a_rhex).await?;
                    a_client.quorum_sign(0, addr, &mut a_rhex).await?;
                    let a_final = finalize_rhex(&a_rhex)?;
                    let _ = a_client
                        .send(vec![ChatterRequest {
                            version: 0,
                            address: addr,
                            request: ChatterRequestType::Submit(a_final),
                        }])
                        .await?;
                    Ok(())
                }
                .await;
                a_client.close().await;
                a_res?;
                id_str = format!("@{label}");
            }
            let uri = format_lattice_uri(Some(&sigil), &scope, Some(&id_str));
            let usher_b64 = URL_SAFE_NO_PAD.encode(addr.as_bytes());
            let key_b64 = URL_SAFE_NO_PAD.encode(invite_secret);
            println!("URI:   {uri}");
            println!("Usher: {usher_b64}");
            println!("Key:   {key_b64}");
            println!("Join:  rhex-craft swarm join \"{uri}\" --usher {usher_b64} --key {key_b64}");
            Ok(())
        }
        SwarmCommands::Join {
            uri,
            usher,
            key: key_b64,
            key_file,
            enclave,
            medium,
            percent,
        } => {
            let parsed = parse_lattice_uri(&uri)?;
            let ticket_scope = parsed.scope.clone();
            let (enc, node_pk, sigil) = load_enclave_with_keyfile(enclave.as_deref(), true, key_file.as_deref())?;
            let addr = match usher.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                Some(u) => decode_pubkey(u)?,
                None => match parsed.sigil {
                    Some(s) => *enc
                        .sigils
                        .get(&s)
                        .ok_or_else(|| anyhow::anyhow!("Usher SigilID not in local enclave; pass --usher <endpoint_b64>"))?,
                    None => anyhow::bail!("Provide --usher <endpoint_b64> or include <sigil>: in the URI"),
                },
            };
            let node_id_b64 = URL_SAFE_NO_PAD.encode(node_pk.as_bytes());
            let sigil_str = key::Key::format_sigil_10(&sigil);

            let client = PeerClient::bind_default().await?;
            // Check if already enrolled in swarm; skip challenge if so
            let mut chk_int = RhexIntent::new();
            chk_int.scope = String::new();
            chk_int.author = sigil;
            chk_int.usher = addr;
            chk_int.rt = "request:swarm_nodes".to_string();
            let mut chk_rhex = Rhex::build_with(&chk_int, &None, &vec![], &None);
            sign_author_local(&enc, &mut chk_rhex, false)?;
            if let Ok(chk_resp) = client
                .send(vec![ChatterRequest {
                    version: 0,
                    address: addr,
                    request: ChatterRequestType::Submit(chk_rhex),
                }])
                .await
                && let Some(first) = chk_resp.first()
                && let Some(reply) = first.payload.first()
                && let Ok(RhexData::Binary(bytes)) = RhexData::from_slice(&reply.data)
                && let Ok(nodes) = cbor2::from_slice::<Vec<SwarmPeerEntry>>(&bytes)
                && nodes.iter().any(|n| n.approved && n.status.node_id == node_id_b64)
            {
                client.close().await;
                println!("Key 💠{sigil_str} already enrolled in swarm; skipping challenge.");
                return Ok(());
            }

            let id_str = parsed
                .id
                .ok_or_else(|| anyhow::anyhow!("Invite URI must include a record ID or @alias (e.g. lattice://swarm/@invite)"))?;
            let key_raw = key_b64
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| anyhow::anyhow!("--key <secret_b64> is required for new nodes"))?;
            let invite_secret: [u8; 32] = URL_SAFE_NO_PAD
                .decode(key_raw)?
                .try_into()
                .map_err(|_| anyhow::anyhow!("Invalid --key (expected 32-byte base64url)"))?;

            // 1. Fetch encrypted invite R⬢ via `query:rhex`
            let req_struct = RtRequestRhex {
                identifiers: vec![id_str],
                include_data: Some(true),
                max_inline_bytes: None,
            };
            let q_data = RhexData::Binary(req_struct.to_vec()?);
            let mut q_intent = RhexIntent::new();
            q_intent.scope = ticket_scope.clone();
            q_intent.author = sigil;
            q_intent.usher = addr;
            q_intent.rt = "query:rhex".to_string();
            q_intent.data_hash = Some(q_data.get_data_hash());
            let mut q_rhex = Rhex::build_with(&q_intent, &None, &vec![], &Some(q_data.to_vec()?));
            sign_author_local(&enc, &mut q_rhex, true)?;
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

            let RhexData::Json(jbytes) = RhexData::from_slice(&invite_rhex.data)
                .map_err(|e| anyhow::anyhow!("Invalid invite RhexData: {e}"))?
            else {
                bail!("Expected Json RhexData in invite record");
            };
            let rec_data: RtRecordData = serde_json::from_slice(&jbytes)?;
            let dec_val = rec_data.decrypt_json(&invite_secret, Some(ticket_scope.as_str()))?;
            let invite: SwarmInvitePayload = serde_json::from_value(dec_val)?;
            let now = now_ms();
            if now > invite.expires_at_ms {
                client.close().await;
                bail!("Invite ticket has expired");
            }

            // 2. Post signed SwarmJoinClaim to `swarm`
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
                invite_id_hex: invite.invite_id_hex,
                invite_secret_b64: URL_SAFE_NO_PAD.encode(invite_secret),
                proof_hex: hex::encode(compute_join_proof(&invite_secret, &node_id_b64)),
                medium: if medium == "ram" {
                    StorageMedium::Ram
                } else {
                    StorageMedium::Disk
                },
                allocation: ShareAllocation::Percent { percent },
                claimed_at_ms: now,
            };
            let claim_data = RtRecordData::plain_json(serde_json::to_value(&claim)?).to_rhex_data()?;
            let mut c_intent = RhexIntent::new();
            c_intent.prev = get_head_from_lattice(&sigil, &addr, &invite.swarm_scope, enclave.as_ref()).await.ok().flatten();
            c_intent.scope = invite.swarm_scope.clone();
            c_intent.author = sigil;
            c_intent.usher = addr;
            c_intent.rt = "record:data".to_string();
            c_intent.schema = Some("lattice://schema.swarm.join_claim/@0".to_string());
            c_intent.data_hash = Some(claim_data.get_data_hash());
            let mut c_rhex = Rhex::build_with(&c_intent, &None, &vec![], &Some(claim_data.to_vec()?));
            sign_author_local(&enc, &mut c_rhex, true)?;
            client.usher_sign(0, addr, &mut c_rhex).await?;
            client.quorum_sign(0, addr, &mut c_rhex).await?;
            let final_claim = finalize_rhex(&c_rhex)?;
            let c_resp = client
                .send(vec![ChatterRequest {
                    version: 0,
                    address: addr,
                    request: ChatterRequestType::Submit(final_claim),
                }])
                .await;
            client.close().await;
            println!("Submitted join claim to '{}': {:?}", invite.swarm_scope, c_resp?.first().map(|r| &r.response));
            Ok(())
        }
    }
}
