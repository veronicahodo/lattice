use anyhow::Result;
use key::enclave::Enclave;
use lattice::{
    Rhex,
    rhex::signature::{RhexSignature, RhexSignatureType},
};

pub fn do_usher_sig(enclave: &Enclave, rhex: &Rhex) -> Result<RhexSignature> {
    let hash = rhex.get_hash(RhexSignatureType::Usher);
    let (is_pq, pk_bytes, sig) = enclave.sign_agile(&rhex.intent.usher, &hash)?;
    if rhex.intent.rt == "lattice:genesis" || rhex.intent.rt == "scope:genesis" {
        Ok(RhexSignature::from_agile_inline(
            is_pq,
            pk_bytes,
            sig,
            RhexSignatureType::Usher,
        ))
    } else {
        Ok(RhexSignature::from_agile_sigil(
            is_pq,
            &pk_bytes,
            sig,
            RhexSignatureType::Usher,
        ))
    }
}
