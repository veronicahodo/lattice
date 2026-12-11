use anyhow::Result;
use key::enclave::Enclave;
use lattice::{
    Rhex,
    rhex::signature::{RhexSignature, RhexSignatureType, sigil_bytes_for_pk},
    scope::Scope,
};

/// Chooses between a full inline public key (`from_agile_inline`) and a compact
/// 10-byte SigilID (`from_agile_sigil`).
///
/// Full inline keys are emitted whenever:
/// - the record is `lattice:genesis` or `scope:genesis`,
/// - the signature is an `Observer` timestamp,
/// - no `Scope` state is present (stateless / ephemeral requests), or
/// - the signer's key is not yet pinned in `scope.sigil_pq_keys` / `scope.sigil_keys`.
pub fn make_agile_sig(
    scope: Option<&Scope>,
    rt: &str,
    is_pq: bool,
    pk_bytes: Vec<u8>,
    sig: Vec<u8>,
    sig_type: RhexSignatureType,
) -> RhexSignature {
    let must_inline = rt == "lattice:genesis"
        || rt == "scope:genesis"
        || matches!(sig_type, RhexSignatureType::Observer(_))
        || match scope {
            None => true,
            Some(sc) => {
                let sigil = sigil_bytes_for_pk(&pk_bytes);
                sc.needs_inline_key(&sigil, is_pq)
            }
        };
    if must_inline {
        RhexSignature::from_agile_inline(is_pq, pk_bytes, sig, sig_type)
    } else {
        RhexSignature::from_agile_sigil(is_pq, &pk_bytes, sig, sig_type)
    }
}

pub fn do_usher_sig(
    enclave: &Enclave,
    rhex: &Rhex,
    scope: Option<&Scope>,
) -> Result<RhexSignature> {
    let hash = rhex.get_hash(RhexSignatureType::Usher);
    let (is_pq, pk_bytes, sig) = enclave.sign_agile(&rhex.intent.usher, &hash)?;
    Ok(make_agile_sig(
        scope,
        &rhex.intent.rt,
        is_pq,
        pk_bytes,
        sig,
        RhexSignatureType::Usher,
    ))
}
