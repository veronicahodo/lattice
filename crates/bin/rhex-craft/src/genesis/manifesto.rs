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

pub fn make_manifesto_entry(
    key: &PublicKey,
    prev: &[u8; 32],
    payload: &String,
    count: &usize,
    enclave: &Enclave,
    output: &String,
) -> Result<[u8; 32]> {
    let data = RhexData::Binary(payload.as_bytes().to_vec());
    let time = (count + 2) as u64;

    let mut intent = RhexIntent::new();
    intent.prev = Some(prev.clone());
    intent.scope = "".to_string();
    intent.author = enclave.sigil_for_iroh(key).unwrap_or_else(|_| lattice::scope::rhex::signature::sigil_bytes_for_pk(key.as_bytes()));
    intent.usher = key.clone();
    intent.schema = Some("lattice://schema.lattice.manifesto/@0".to_string());
    intent.rt = "record:markdown".to_string();
    intent.data_hash = Some(data.get_data_hash());

    let context = RhexContext {
        at: time.clone(),
        s: None,
    };

    let mut rhex = Rhex::build_with(&intent, &Some(context), &vec![], &Some(data.to_vec()?));
    let (a_pq, a_pk, a_sig) = enclave.sign_agile(key, &rhex.get_hash(RhexSignatureType::Author))?;
    rhex.sigs.push(RhexSignature::from_agile_sigil(a_pq, &a_pk, a_sig, RhexSignatureType::Author));

    let (u_pq, u_pk, u_sig) = enclave.sign_agile(key, &rhex.get_hash(RhexSignatureType::Usher))?;
    rhex.sigs.push(RhexSignature::from_agile_sigil(u_pq, &u_pk, u_sig, RhexSignatureType::Usher));

    let (q_pq, q_pk, q_sig) = enclave.sign_agile(key, &rhex.get_hash(RhexSignatureType::Quorum(time.clone())))?;
    rhex.sigs.push(RhexSignature::from_agile_sigil(q_pq, &q_pk, q_sig, RhexSignatureType::Quorum(time.clone())));

    rhex.curr = Some(rhex.calc_curr());

    let path = format!("{}manifesto_{}.rhex", output, count);
    println!("Path: {}", path);
    rhex.single_disk_put(&path.as_str())?;
    Ok(rhex.curr.unwrap())
}
