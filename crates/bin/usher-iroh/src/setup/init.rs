use lattice::util::log;
use std::fs;

use anyhow::Result;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use key::enclave::Enclave;
use lattice::{
    Rhex,
    rhex::{
        data::RhexData,
        intent::RhexIntent,
        rt_structs::{
            key::RtKeyGrant,
            lattice::RtLatticeGenesis,
            policy::{RtPolicySet, Rule},
            scope::{RtScopeCreate, RtScopeGenesis, RtScopeRequest},
            swarm::StorageShareConfig,
            usher::{RtUsherAssign, UsherRole},
        },
    },
};

use crate::setup::helpers::{import_or_generate_key, sign_self_record, write_node_config, write_rhex_to_scope};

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
    let now_ms = time::get_current_time();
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

