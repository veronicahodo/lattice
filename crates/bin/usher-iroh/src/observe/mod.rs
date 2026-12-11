use anyhow::Result;
use lattice::comms::chatter::{ChatterResponse, ChatterResponseType};
use iroh::PublicKey;
use key::enclave::Enclave;
use lattice::{
    Rhex,
    rhex::signature::{RhexSignature, RhexSignatureType},
};

/// Signs a blind 32-byte `observer_digest` bound to the current Galactic Time in micromarks:
/// `SIG(BLAKE3("RHEX_OBSERVER_TIME_0" || blind_digest || time_micromarks))`.
/// Uses an inline public key so any scope can verify public observer timestamps.
pub fn sign_as_observer(
    enclave: &Enclave,
    key: &PublicKey,
    bin: &[u8; 32],
) -> Result<ChatterResponse> {
    let time = time::get_current_time();
    let msg = Rhex::observer_time_hash(bin, time);
    let (is_pq, pk_bytes, sig) = enclave.sign_agile(key, &msg)?;
    let rhex_sig = RhexSignature::from_agile_inline(
        is_pq,
        pk_bytes,
        sig,
        RhexSignatureType::Observer(time),
    );
    Ok(ChatterResponse {
        version: 0,
        response: ChatterResponseType::ObserverSignResponse(rhex_sig),
        payload: vec![],
    })
}
