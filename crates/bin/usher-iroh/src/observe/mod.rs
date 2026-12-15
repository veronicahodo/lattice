use anyhow::Result;
use iroh::PublicKey;
use key::enclave::Enclave;
use lattice::comms::{
    append::sign_observer_digest,
    chatter::{ChatterResponse, ChatterResponseType},
};

/// Signs a blind 32-byte `observer_digest` bound to the current Galactic Time in micromarks.
pub fn sign_as_observer(
    enclave: &Enclave,
    key: &PublicKey,
    bin: &[u8; 32],
) -> Result<ChatterResponse> {
    let rhex_sig = sign_observer_digest(enclave, key, bin)?;
    Ok(ChatterResponse {
        version: 0,
        response: ChatterResponseType::ObserverSignResponse(rhex_sig),
        payload: vec![],
    })
}
