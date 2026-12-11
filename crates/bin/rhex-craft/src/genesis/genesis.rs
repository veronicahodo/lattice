use std::time;

use anyhow::Result;
use iroh::PublicKey;
use key::enclave::Enclave;
use lattice::scope::rhex::{
    self,
    context::RhexContext,
    data::RhexData,
    signature::{RhexSignature, RhexSignatureType},
};
use serde_json::json;

pub fn genesis(key: &[u8; 32], enclave: &Enclave, output: &String) -> Result<[u8; 32]> {
    let mut rhex = rhex::Rhex::new();
    //let key = key::Key::disk_get(&key);
    let key_conv = PublicKey::from_bytes(&key)?;

    let json = json!({
        "at": &time::SystemTime::now().duration_since(time::UNIX_EPOCH).unwrap().as_millis(),
    })
    .to_string();

    // Build data
    let data = RhexData::Mixed {
        meta: json.as_bytes().to_vec(),
        binary: key.to_vec(),
    };
    let buf = cbor2::to_canonical_vec(&data)?;
    let mut hasher: blake3::Hasher = blake3::Hasher::new();
    hasher.update(&buf);
    let hash = hasher.finalize();
    rhex.data = data.to_vec()?;

    // Build intent
    rhex.intent.prev = None;
    rhex.intent.scope = "".to_string();
    rhex.intent.author = enclave.sigil_for_iroh(&key_conv).unwrap_or_else(|_| lattice::scope::rhex::signature::sigil_bytes_for_pk(key_conv.as_bytes()));
    rhex.intent.usher = key_conv.clone();
    rhex.intent.rt = "lattice:genesis".to_string();
    rhex.intent.schema = None;
    rhex.intent.data_hash = Some(hash.as_bytes().clone());

    // Add context since we are the usher too
    rhex.context = Some(RhexContext { at: 0, s: None });

    let (a_pq, a_pk, a_sig) = enclave.sign_agile(&key_conv, &rhex.get_hash(RhexSignatureType::Author))?;
    rhex.sigs.push(RhexSignature::from_agile_inline(
        a_pq,
        a_pk,
        a_sig,
        RhexSignatureType::Author,
    ));
    let (u_pq, u_pk, u_sig) = enclave.sign_agile(&key_conv, &rhex.get_hash(RhexSignatureType::Usher))?;
    rhex.sigs.push(RhexSignature::from_agile_sigil(
        u_pq,
        &u_pk,
        u_sig,
        RhexSignatureType::Usher,
    ));
    let (q_pq, q_pk, q_sig) = enclave.sign_agile(&key_conv, &rhex.get_hash(RhexSignatureType::Quorum(0)))?;
    rhex.sigs.push(RhexSignature::from_agile_sigil(
        q_pq,
        &q_pk,
        q_sig,
        RhexSignatureType::Quorum(0),
    ));

    // Mark us complete
    rhex.curr = Some(rhex.calc_curr());

    rhex.single_disk_put(format!("{}/genesis.rhex", &output).as_str())?;

    Ok(rhex.curr.unwrap())
}
