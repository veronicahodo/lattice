use anyhow::Result;
use iroh::PublicKey;
use key::enclave::Enclave;
use lattice::scope::rhex::{
    Rhex,
    context::RhexContext,
    data::RhexData,
    intent::RhexIntent,
    signature::{RhexSignature, RhexSignatureType},
};
use serde_json::json;

pub fn first_key_grant(
    prev: &[u8; 32],
    master_key: &PublicKey,
    keys: &Vec<PublicKey>,
    enclave: &Enclave,
    time: &u64,
    output: &String,
) -> Result<[u8; 32]> {
    let json = json!({
        "groups": ["root"],
    });
    let data = RhexData::Mixed {
        meta: serde_json::to_vec(&json)?,
        binary: cbor2::to_canonical_vec(keys)?,
    };
    let mut intent = RhexIntent::new();

    intent.prev = Some(prev.clone());
    intent.scope = "".to_string();
    intent.author = enclave.sigil_for_iroh(master_key).unwrap_or_else(|_| lattice::scope::rhex::signature::sigil_bytes_for_pk(master_key.as_bytes()));
    intent.usher = master_key.clone();
    intent.schema = Some("lattice://schema.key.grant/@0".to_string());
    intent.rt = "key:grant".to_string();
    intent.data_hash = Some(data.get_data_hash());

    let context = RhexContext {
        at: time.clone(),
        s: None,
    };

    let mut rhex = Rhex::build_with(&intent, &Some(context), &vec![], &Some(data.to_vec()?));
    let (a_pq, a_pk, a_sig) = enclave.sign_agile(master_key, &rhex.get_hash(RhexSignatureType::Author))?;
    rhex.sigs.push(RhexSignature::from_agile_sigil(a_pq, &a_pk, a_sig, RhexSignatureType::Author));

    let (u_pq, u_pk, u_sig) = enclave.sign_agile(master_key, &rhex.get_hash(RhexSignatureType::Usher))?;
    rhex.sigs.push(RhexSignature::from_agile_sigil(u_pq, &u_pk, u_sig, RhexSignatureType::Usher));

    let (q_pq, q_pk, q_sig) = enclave.sign_agile(master_key, &rhex.get_hash(RhexSignatureType::Quorum(time.clone())))?;
    rhex.sigs.push(RhexSignature::from_agile_sigil(q_pq, &q_pk, q_sig, RhexSignatureType::Quorum(time.clone())));

    rhex.curr = Some(rhex.calc_curr());
    rhex.single_disk_put(format!("{}/key_grant.rhex", output).as_str())?;

    Ok(rhex.curr.unwrap())
}
