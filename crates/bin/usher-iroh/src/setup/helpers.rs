use lattice::util::log;
use std::fs;

use anyhow::Result;
use lattice::comms::{
    chatter::{ChatterRequest, ChatterRequestType},
    submit::PeerClient,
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
            swarm::{StorageShareConfig, SwarmJoinClaim},
        },
        signature::{RhexSignature, RhexSignatureType},
    },
};

pub fn sign_self_record(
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

pub fn write_rhex_to_scope(scopes_dir: &str, scope_name: &str, rhex: &Rhex) -> Result<()> {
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

pub fn write_node_config(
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

pub fn import_or_generate_key(keys_dir: &str, name: &str, key_file: Option<&str>) -> Result<Key> {
    if let Some(kf) = key_file.map(str::trim).filter(|s| !s.is_empty()) {
        let raw = fs::read(kf)
            .map_err(|e| anyhow::anyhow!("Failed to read --key-file '{kf}': {e}"))?;
        let k = Key::from_slice(&raw)?;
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

pub async fn is_node_already_enrolled(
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

/// Generates a default node key (if the enclave is empty) and writes a default
/// `config.json` at `cfg_path` along with required data directories.
pub fn ensure_default_config(
    cfg_path: &str,
    enclave_override: Option<&str>,
    bootstrap_usher: Option<String>,
    bootstrap_scope: Option<String>,
) -> Result<()> {
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    use std::path::Path;

    let path = Path::new(cfg_path);
    let base_dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let base = base_dir.to_string_lossy();
    let base = base.trim_end_matches('/');

    let keys_dir = match enclave_override.map(str::trim).filter(|s| !s.is_empty()) {
        Some(e) => format!("{}/", e.trim_end_matches('/')),
        None => format!("{base}/keys/"),
    };
    fs::create_dir_all(&keys_dir)?;
    fs::create_dir_all(format!("{base}/scopes/"))?;
    fs::create_dir_all(format!("{base}/trans/"))?;
    fs::create_dir_all(format!("{base}/bootstrap/"))?;

    let mut enc = Enclave::new(Some(&keys_dir));
    enc.populate()?;
    let (sigil, pk_b64) = if let Some(first_pk) = enc.keys.first().copied() {
        let pk = PublicKey::from_bytes(&first_pk)?;
        let sigil = enc.sigil_for_iroh(&pk)?;
        log::info("init", format!("using existing key 💠{} from {keys_dir}", Key::format_sigil_10(&sigil)));
        (sigil, URL_SAFE_NO_PAD.encode(pk.as_bytes()))
    } else {
        let k = import_or_generate_key(&keys_dir, "node", None)?;
        let sigil = k.sigil_bytes();
        let pk = k.pk.ok_or_else(|| anyhow::anyhow!("Generated key missing public key"))?;
        log::ok(
            "init",
            format!(
                "generated new node key 💠{} ({})",
                k.to_sigid_id(),
                URL_SAFE_NO_PAD.encode(pk.as_bytes())
            ),
        );
        (sigil, URL_SAFE_NO_PAD.encode(pk.as_bytes()))
    };

    let json = serde_json::json!({
        "config": cfg_path,
        "bind": "0.0.0.0",
        "port": 1984,
        "root": format!("{base}/"),
        "enclave": keys_dir,
        "usher_key": Key::format_sigil_10(&sigil).to_lowercase(),
        "i_am": format!("{base}/iam.cbor"),
        "scopes": format!("{base}/scopes/"),
        "usher_map": format!("{base}/ushers.cbor"),
        "trans_registry": format!("{base}/trans.cbor"),
        "trans_store": format!("{base}/trans/"),
        "bootstrap": format!("{base}/bootstrap/"),
        "bootstrap_usher": bootstrap_usher,
        "bootstrap_scope": bootstrap_scope,
        "storage_share": StorageShareConfig::default(),
        "auto_approve": false
    });
    fs::write(cfg_path, serde_json::to_string_pretty(&json)?)?;
    log::ok("config", format!("wrote default config to {cfg_path} (EndpointId: {pk_b64})"));
    Ok(())
}
