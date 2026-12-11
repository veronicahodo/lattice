use anyhow::Result;
use iroh::PublicKey;
use key::enclave::Enclave;
use lattice::scope::rhex::{
    Rhex,
    context::RhexContext,
    data::RhexData,
    intent::RhexIntent,
    rt_structs::policy::{RtPolicySet, Rule},
    signature::{RhexSignature, RhexSignatureType},
};

pub fn first_policy(
    prev: &[u8; 32],
    key: &[u8; 32],
    enclave: &Enclave,
    output: &String,
) -> Result<[u8; 32]> {
    let policy = RtPolicySet {
        desc: "Inital Lattice Policy Set".to_string(),
        rules: vec![Rule {
            append: vec!["world_line_zero".to_string()],
            k: 1,
            o: 1,
            quorum: vec!["world_line_zero".to_string(), "root_group".to_string()],
            delay: 1_000,
            rt: vec![
                "request:*".to_string(),
                "policy:*".to_string(),
                "key:*".to_string(),
                "usher:*".to_string(),
                "scope:*".to_string(),
                "record:markdown".to_string(),
            ],
            window: 100_000,
        }],
        eff: 1,
        exp: 1_000_000_000_000_000,
        tags: vec![],
        issued: 1,
    };

    let data = RhexData::Binary(policy.to_vec()?);
    let pubkey = PublicKey::from_bytes(key)?;

    let mut intent = RhexIntent::new();
    intent.prev = Some(prev.clone());
    intent.scope = "".to_string();
    intent.author = enclave.sigil_for_iroh(&pubkey).unwrap_or_else(|_| lattice::scope::rhex::signature::sigil_bytes_for_pk(pubkey.as_bytes()));
    intent.usher = pubkey.clone();
    intent.schema = Some("lattice://schema.scopes.policy.set/@0".to_string());
    intent.rt = "policy:set".to_string();
    intent.data_hash = Some(data.get_data_hash());

    let context = RhexContext { at: 1, s: None };

    let mut rhex = Rhex::build_with(&intent, &Some(context), &vec![], &Some(data.to_vec()?));
    let (a_pq, a_pk, a_sig) = enclave.sign_agile(&pubkey, &rhex.get_hash(RhexSignatureType::Author))?;
    rhex.sigs.push(RhexSignature::from_agile_sigil(a_pq, &a_pk, a_sig, RhexSignatureType::Author));
    let (u_pq, u_pk, u_sig) = enclave.sign_agile(&pubkey, &rhex.get_hash(RhexSignatureType::Usher))?;
    rhex.sigs.push(RhexSignature::from_agile_sigil(u_pq, &u_pk, u_sig, RhexSignatureType::Usher));
    let (q_pq, q_pk, q_sig) = enclave.sign_agile(&pubkey, &rhex.get_hash(RhexSignatureType::Quorum(1)))?;
    rhex.sigs.push(RhexSignature::from_agile_sigil(q_pq, &q_pk, q_sig, RhexSignatureType::Quorum(1)));
    rhex.curr = Some(rhex.calc_curr());
    rhex.single_disk_put(format!("{}/first_policy.rhex", output).as_str())?;

    Ok(rhex.curr.unwrap())
}
