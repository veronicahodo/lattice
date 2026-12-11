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
            key::RtKeyGrant,
            lattice::RtLatticeGenesis,
            policy::{RtPolicySet, Rule},
            request::RtRequestRhex,
            scope::{RtScopeCreate, RtScopeGenesis, RtScopeRequest},
            swarm::{
                ShareAllocation, StorageMedium, StorageShareConfig, SwarmInvitePayload,
                SwarmJoinClaim, compute_invite_id, compute_join_proof, format_lattice_uri,
                parse_lattice_uri,
            },
            usher::{RtUsherAssign, UsherRole},
        },
        signature::{RhexSignature, RhexSignatureType},
    },
};

use crate::{config::UsherIrohConfig, log};

fn now_unix_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn sign_self_record(
    rhex: &mut Rhex,
    enc: &Enclave,
    author_sigil: [u8; 10],
    usher_pk: PublicKey,
    at: u64,
    inline: bool,
) -> Result<()> {
    let a_hash = rhex.get_hash(RhexSignatureType::Author);
    let (a_pq, a_pk, a_sig) = enc.sign_agile_sigil(&author_sigil, &a_hash)?;
    rhex.sigs.push(if inline {
        RhexSignature::from_agile_inline(a_pq, a_pk, a_sig, RhexSignatureType::Author)
    } else {
        RhexSignature::from_agile_sigil(a_pq, &a_pk, a_sig, RhexSignatureType::Author)
    });

    rhex.context = Some(lattice::rhex::context::RhexContext { at, s: None });
    let u_hash = rhex.get_hash(RhexSignatureType::Usher);
    let (u_pq, u_pk, u_sig) = enc.sign_agile(&usher_pk, &u_hash)?;
    rhex.sigs.push(if inline {
        RhexSignature::from_agile_inline(u_pq, u_pk, u_sig, RhexSignatureType::Usher)
    } else {
        RhexSignature::from_agile_sigil(u_pq, &u_pk, u_sig, RhexSignatureType::Usher)
    });

    let q_hash = rhex.get_hash(RhexSignatureType::Quorum(at));
    let (q_pq, q_pk, q_sig) = enc.sign_agile(&usher_pk, &q_hash)?;
    rhex.sigs.push(RhexSignature::from_agile_sigil(
        q_pq,
        &q_pk,
        q_sig,
        RhexSignatureType::Quorum(at),
    ));
    rhex.finalize()?;
    Ok(())
}

fn write_rhex_to_scope(scopes_dir: &str, scope_name: &str, rhex: &Rhex) -> Result<()> {
    let folder = if scope_name.is_empty() { "-root-" } else { scope_name };
    let dir = format!("{scopes_dir}{folder}/");
    fs::create_dir_all(&dir)?;
    let fname = match rhex.intent.prev {
        None => "genesis.rhex".to_string(),
        Some(prev) => format!("{}.rhex", hex::encode(prev)),
    };
    fs::write(format!("{dir}{fname}"), cbor2::to_canonical_vec(rhex)?)?;
    Ok(())
}

fn write_node_config(
    dir: &str,
    usher_sigil: [u8; 10],
    bootstrap_usher: Option<String>,
    bootstrap_scope: Option<String>,
    storage_share: StorageShareConfig,
) -> Result<String> {
    let base = dir.trim_end_matches('/');
    let cfg_path = format!("{base}/config.json");
    let json = serde_json::json!({
        "config": cfg_path,
        "bind": "0.0.0.0",
        "port": 1984,
        "root": format!("{base}/"),
        "enclave": format!("{base}/keys/"),
        "usher_key": Key::format_sigil_10(&usher_sigil).to_lowercase(),
        "i_am": format!("{base}/iam.cbor"),
        "scopes": format!("{base}/scopes/"),
        "usher_map": format!("{base}/ushers.cbor"),
        "trans_registry": format!("{base}/trans.cbor"),
        "trans_store": format!("{base}/trans/"),
        "bootstrap": format!("{base}/bootstrap/"),
        "bootstrap_usher": bootstrap_usher,
        "bootstrap_scope": bootstrap_scope,
        "storage_share": storage_share,
        "auto_approve": false
    });
    fs::write(&cfg_path, serde_json::to_string_pretty(&json)?)?;
    Ok(cfg_path)
}

fn import_or_generate_key(keys_dir: &str, name: &str, key_file: Option<&str>) -> Result<Key> {
    if let Some(kf) = key_file.map(str::trim).filter(|s| !s.is_empty()) {
        let raw = fs::read(kf)
            .map_err(|e| anyhow::anyhow!("Failed to read --key-file '{kf}': {e}"))?;
        let mut k = Key::from_slice(&raw)?;
        k.ensure_falcon512();
        let fname = Enclave::sigil_filename(&k.sigil_bytes());
        fs::write(format!("{keys_dir}{fname}"), k.to_vec()?)?;
        log::ok("key", format!("imported key 💠{} from {kf}", k.to_sigid_id()));
        return Ok(k);
    }
    let k = Key::generate(Some(name.to_string()), None, None);
    let fname = Enclave::sigil_filename(&k.sigil_bytes());
    fs::write(format!("{keys_dir}{fname}"), k.to_vec()?)?;
    Ok(k)
}

async fn is_node_already_enrolled(
    client: &PeerClient,
    addr: PublicKey,
    enc: &Enclave,
    sigil: [u8; 10],
    swarm_scope: &str,
    node_id_b64: &str,
) -> bool {
    let req_struct = RtRequestRhex {
        identifiers: vec![],
        include_data: Some(true),
        max_inline_bytes: None,
    };
    let Ok(q_vec) = req_struct.to_vec() else {
        return false;
    };
    let q_data = RhexData::Binary(q_vec);
    let Ok(q_bytes) = q_data.to_vec() else {
        return false;
    };
    let mut intent = RhexIntent::new();
    intent.scope = swarm_scope.to_string();
    intent.author = sigil;
    intent.usher = addr;
    intent.rt = "query:rhex".to_string();
    intent.data_hash = Some(q_data.get_data_hash());
    let mut rhex = Rhex::build_with(&intent, &None, &vec![], &Some(q_bytes));
    let h = rhex.get_hash(RhexSignatureType::Author);
    let Ok((pq, pk, sig)) = enc.sign_agile_sigil(&sigil, &h) else {
        return false;
    };
    rhex.sigs.push(RhexSignature::from_agile_inline(pq, pk, sig, RhexSignatureType::Author));
    let Ok(resp) = client
        .send(vec![ChatterRequest {
            version: 0,
            address: addr,
            request: ChatterRequestType::Submit(rhex),
        }])
        .await
    else {
        return false;
    };
    if let Some(first) = resp.first() {
        for r in &first.payload {
            if (r.intent.rt == "swarm:claim"
                || (r.intent.rt == "record:data"
                    && r.intent.schema.as_deref() == Some("lattice://schema.swarm.join_claim/@0")))
                && let Ok(rd) = RhexData::from_slice(&r.data)
                && let Ok(RtRecordData::Plain { payload, .. }) = RtRecordData::from_rhex_data(&rd)
                && let Ok(claim) = serde_json::from_value::<SwarmJoinClaim>(payload)
                && claim.node_id == node_id_b64
            {
                return true;
            }
        }
    }
    false
}

pub fn run_init(dir: String, name: String, key_file: Option<String>) -> Result<()> {
    let base = dir.trim_end_matches('/');
    let keys_dir = format!("{base}/keys/");
    let scopes_dir = format!("{base}/scopes/");
    fs::create_dir_all(&keys_dir)?;
    fs::create_dir_all(&scopes_dir)?;
    fs::create_dir_all(format!("{base}/trans/"))?;
    fs::create_dir_all(format!("{base}/bootstrap/"))?;

    let k = import_or_generate_key(&keys_dir, &name, key_file.as_deref())?;
    let pk = k.pk.unwrap();
    let pq_pk = k.pq_pk.clone().unwrap_or_default();
    let sigil = k.sigil_bytes();
    let sigil_str = k.to_sigid_id();

    let mut enc = Enclave::new(Some(&keys_dir));
    enc.populate()?;

    // 1. Root "" scope: lattice:genesis -> policy:set -> key:grant -> usher:assign -> scope:request -> scope:create
    let now_ms = now_unix_ms();
    let gen_data = RhexData::Json(serde_json::to_vec(&RtLatticeGenesis {
        at: now_ms as i64,
        genesis_key: pk,
    })?);
    let mut g_int = RhexIntent::new();
    g_int.author = sigil;
    g_int.usher = pk;
    g_int.rt = "lattice:genesis".to_string();
    g_int.data_hash = Some(gen_data.get_data_hash());
    let mut g_rhex = Rhex::build_with(&g_int, &None, &vec![], &Some(gen_data.to_vec()?));
    sign_self_record(&mut g_rhex, &enc, sigil, pk, 0, true)?;
    write_rhex_to_scope(&scopes_dir, "", &g_rhex)?;
    let mut root_prev = g_rhex.curr;

    let root_policy = RtPolicySet {
        desc: "Root Policy".to_string(),
        eff: 0,
        exp: 1_000_000_000_000_000,
        issued: 0,
        tags: vec![],
        rules: vec![
            Rule {
                rt: vec![
                    "scope:request", "scope:create", "key:*", "usher:*",
                    "policy:set", "value:set", "alias:set", "lens:default", "record:data",
                ]
                .into_iter()
                .map(String::from)
                .collect(),
                append: vec!["world_line_zero", "creator", "authors"].into_iter().map(String::from).collect(),
                quorum: vec!["world_line_zero", "creator", "authors"].into_iter().map(String::from).collect(),
                k: 1,
                o: 1,
                delay: 0,
                window: 25_000,
            },
            Rule {
                rt: vec!["query:*".to_string()],
                append: vec!["world_line_zero", "creator", "authors"].into_iter().map(String::from).collect(),
                quorum: vec!["world_line_zero", "creator", "authors"].into_iter().map(String::from).collect(),
                k: 1,
                o: 1,
                delay: 0,
                window: 25_000,
            },
        ],
    };
    let rp_data = RhexData::Binary(root_policy.to_vec()?);
    let mut rp_int = RhexIntent::new();
    rp_int.prev = root_prev;
    rp_int.author = sigil;
    rp_int.usher = pk;
    rp_int.rt = "policy:set".to_string();
    rp_int.data_hash = Some(rp_data.get_data_hash());
    let mut rp_rhex = Rhex::build_with(&rp_int, &None, &vec![], &Some(rp_data.to_vec()?));
    sign_self_record(&mut rp_rhex, &enc, sigil, pk, 1, false)?;
    write_rhex_to_scope(&scopes_dir, "", &rp_rhex)?;
    root_prev = rp_rhex.curr;

    let kg = RtKeyGrant {
        groups: vec!["world_line_zero".into(), "creator".into(), "authors".into()],
        keys: vec![sigil],
        pq_keys: vec![(sigil, pq_pk.clone())],
        eff: 0,
        exp: 1_000_000_000_000_000,
    };
    let kg_data = RhexData::Binary(kg.to_vec()?);
    let mut kg_int = RhexIntent::new();
    kg_int.prev = root_prev;
    kg_int.author = sigil;
    kg_int.usher = pk;
    kg_int.rt = "key:grant".to_string();
    kg_int.data_hash = Some(kg_data.get_data_hash());
    let mut kg_rhex = Rhex::build_with(&kg_int, &None, &vec![], &Some(kg_data.to_vec()?));
    sign_self_record(&mut kg_rhex, &enc, sigil, pk, 2, false)?;
    write_rhex_to_scope(&scopes_dir, "", &kg_rhex)?;
    root_prev = kg_rhex.curr;

    let ua = RtUsherAssign {
        roles: vec![UsherRole::Actor, UsherRole::Quorum],
        keys: vec![pk],
        pq_keys: vec![(pk, pq_pk.clone())],
        eff: 0,
        exp: 1_000_000_000_000_000,
    };
    let ua_data = RhexData::Binary(ua.to_vec()?);
    let mut ua_int = RhexIntent::new();
    ua_int.prev = root_prev;
    ua_int.author = sigil;
    ua_int.usher = pk;
    ua_int.rt = "usher:assign".to_string();
    ua_int.data_hash = Some(ua_data.get_data_hash());
    let mut ua_rhex = Rhex::build_with(&ua_int, &None, &vec![], &Some(ua_data.to_vec()?));
    sign_self_record(&mut ua_rhex, &enc, sigil, pk, 3, false)?;
    write_rhex_to_scope(&scopes_dir, "", &ua_rhex)?;
    root_prev = ua_rhex.curr;

    let sr = RtScopeRequest {
        scope: "swarm".to_string(),
        token: b"init".to_vec(),
        ushers: vec![pk],
    };
    let sr_data = RhexData::Binary(sr.to_vec()?);
    let mut sr_int = RhexIntent::new();
    sr_int.prev = root_prev;
    sr_int.author = sigil;
    sr_int.usher = pk;
    sr_int.rt = "scope:request".to_string();
    sr_int.data_hash = Some(sr_data.get_data_hash());
    let mut sr_rhex = Rhex::build_with(&sr_int, &None, &vec![], &Some(sr_data.to_vec()?));
    sign_self_record(&mut sr_rhex, &enc, sigil, pk, 4, false)?;
    write_rhex_to_scope(&scopes_dir, "", &sr_rhex)?;
    root_prev = sr_rhex.curr;

    let sc = RtScopeCreate {
        scope: "swarm".to_string(),
        creator: sigil,
        ushers: vec![pk],
    };
    let sc_data = RhexData::Binary(sc.to_vec()?);
    let mut sc_int = RhexIntent::new();
    sc_int.prev = root_prev;
    sc_int.author = sigil;
    sc_int.usher = pk;
    sc_int.rt = "scope:create".to_string();
    sc_int.schema = Some("lattice://schema.scope.create/@0".to_string());
    sc_int.data_hash = Some(sc_data.get_data_hash());
    let mut sc_rhex = Rhex::build_with(&sc_int, &None, &vec![], &Some(sc_data.to_vec()?));
    sign_self_record(&mut sc_rhex, &enc, sigil, pk, 5, false)?;
    write_rhex_to_scope(&scopes_dir, "", &sc_rhex)?;

    // 2. `swarm` scope: scope:genesis -> policy:set (query:* open to "*") -> key:grant -> usher:assign
    let sg_data = RhexData::Json(
        RtScopeGenesis {
            desc: format!("scope=swarm creator=💠{sigil_str}"),
            parent_create_hash: sc_rhex.curr,
            parent_at: Some(5),
        }
        .to_vec()?,
    );
    let mut sg_int = RhexIntent::new();
    sg_int.scope = "swarm".to_string();
    sg_int.author = sigil;
    sg_int.usher = pk;
    sg_int.rt = "scope:genesis".to_string();
    sg_int.schema = Some("lattice://schema.scope.genesis/@0".to_string());
    sg_int.data_hash = Some(sg_data.get_data_hash());
    let mut sg_rhex = Rhex::build_with(&sg_int, &None, &vec![], &Some(sg_data.to_vec()?));
    sign_self_record(&mut sg_rhex, &enc, sigil, pk, 6, true)?;
    write_rhex_to_scope(&scopes_dir, "swarm", &sg_rhex)?;
    let mut sw_prev = sg_rhex.curr;

    let sw_policy = RtPolicySet {
        desc: "Swarm Policy".to_string(),
        eff: 0,
        exp: 1_000_000_000_000_000,
        issued: 0,
        tags: vec![],
        rules: vec![
            Rule {
                rt: vec![
                    "swarm:init",
                    "swarm:remove",
                    "record:data",
                    "value:set",
                    "alias:set",
                    "lens:default",
                    "key:*",
                    "usher:*",
                    "policy:set",
                ]
                .into_iter()
                .map(String::from)
                .collect(),
                append: vec!["creator", "swarm_admins"].into_iter().map(String::from).collect(),
                quorum: vec!["creator", "swarm_admins"].into_iter().map(String::from).collect(),
                k: 1,
                o: 1,
                delay: 0,
                window: 25_000,
            },
            Rule {
                rt: vec!["swarm:claim".to_string(), "swarm:join".to_string()],
                append: vec!["*".to_string()],
                quorum: vec!["creator", "swarm_admins"].into_iter().map(String::from).collect(),
                k: 1,
                o: 1,
                delay: 0,
                window: 25_000,
            },
            Rule {
                rt: vec!["query:*".to_string(), "swarm:node.status".to_string()],
                append: vec!["*".to_string()],
                quorum: vec!["creator", "swarm_admins"].into_iter().map(String::from).collect(),
                k: 1,
                o: 1,
                delay: 0,
                window: 25_000,
            },
        ],
    };
    let sp_data = RhexData::Binary(sw_policy.to_vec()?);
    let mut sp_int = RhexIntent::new();
    sp_int.prev = sw_prev;
    sp_int.scope = "swarm".to_string();
    sp_int.author = sigil;
    sp_int.usher = pk;
    sp_int.rt = "policy:set".to_string();
    sp_int.data_hash = Some(sp_data.get_data_hash());
    let mut sp_rhex = Rhex::build_with(&sp_int, &None, &vec![], &Some(sp_data.to_vec()?));
    sign_self_record(&mut sp_rhex, &enc, sigil, pk, 7, false)?;
    write_rhex_to_scope(&scopes_dir, "swarm", &sp_rhex)?;
    sw_prev = sp_rhex.curr;

    let sw_kg_data = RhexData::Binary(
        RtKeyGrant {
            groups: vec!["creator".into(), "swarm_admins".into()],
            keys: vec![sigil],
            pq_keys: vec![(sigil, pq_pk.clone())],
            eff: 0,
            exp: 1_000_000_000_000_000,
        }
        .to_vec()?,
    );
    let mut sk_int = RhexIntent::new();
    sk_int.prev = sw_prev;
    sk_int.scope = "swarm".to_string();
    sk_int.author = sigil;
    sk_int.usher = pk;
    sk_int.rt = "key:grant".to_string();
    sk_int.data_hash = Some(sw_kg_data.get_data_hash());
    let mut sk_rhex = Rhex::build_with(&sk_int, &None, &vec![], &Some(sw_kg_data.to_vec()?));
    sign_self_record(&mut sk_rhex, &enc, sigil, pk, 8, false)?;
    write_rhex_to_scope(&scopes_dir, "swarm", &sk_rhex)?;
    sw_prev = sk_rhex.curr;

    let sw_ua_data = RhexData::Binary(ua.to_vec()?);
    let mut su_int = RhexIntent::new();
    su_int.prev = sw_prev;
    su_int.scope = "swarm".to_string();
    su_int.author = sigil;
    su_int.usher = pk;
    su_int.rt = "usher:assign".to_string();
    su_int.data_hash = Some(sw_ua_data.get_data_hash());
    let mut su_rhex = Rhex::build_with(&su_int, &None, &vec![], &Some(sw_ua_data.to_vec()?));
    sign_self_record(&mut su_rhex, &enc, sigil, pk, 9, false)?;
    write_rhex_to_scope(&scopes_dir, "swarm", &su_rhex)?;
    sw_prev = su_rhex.curr;

    let init_payload = serde_json::json!({
        "kind": "swarm:init",
        "swarm_scope": "swarm",
        "node_id": URL_SAFE_NO_PAD.encode(pk.as_bytes()),
        "sigil": format!("💠{sigil_str}"),
        "creator_sigil": format!("💠{sigil_str}"),
        "role": "usher",
        "created_at_ms": now_ms,
    });
    let si_data = RhexData::Json(serde_json::to_vec(&init_payload)?);
    let mut si_int = RhexIntent::new();
    si_int.prev = sw_prev;
    si_int.scope = "swarm".to_string();
    si_int.author = sigil;
    si_int.usher = pk;
    si_int.rt = "swarm:init".to_string();
    si_int.schema = Some("lattice://schema.swarm.init/@0".to_string());
    si_int.data_hash = Some(si_data.get_data_hash());
    let mut si_rhex = Rhex::build_with(&si_int, &None, &vec![], &Some(si_data.to_vec()?));
    sign_self_record(&mut si_rhex, &enc, sigil, pk, 10, false)?;
    write_rhex_to_scope(&scopes_dir, "swarm", &si_rhex)?;

    let cfg_path = write_node_config(base, sigil, None, None, StorageShareConfig::default())?;
    log::ok("init", format!("initialized node 💠{sigil_str} ({})", URL_SAFE_NO_PAD.encode(pk.as_bytes())));
    println!("Config: {cfg_path}");
    println!("Start node: usher-iroh listen --config {cfg_path}");
    Ok(())
}

pub async fn run_invite(config_path: String, scope: String, alias: Option<String>, ttl: u64, role: String, linked: Option<String>) -> Result<()> {
    let scope = scope.trim().to_ascii_lowercase();
    let cfg = UsherIrohConfig::from_disk(config_path)?;
    let addr = PublicKey::from_bytes(&cfg.usher_key)?;
    let mut enc = Enclave::new(Some(&cfg.enclave));
    enc.populate()?;
    let sigil = enc.sigil_for_iroh(&addr)?;

    let invite_secret: [u8; 32] = rand::random();
    let invite_id = compute_invite_id(&invite_secret);
    let now = now_unix_ms();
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
        let now = now_unix_ms();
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
