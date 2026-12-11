use anyhow::Result;
use lattice::comms::chatter::{ChatterResponse, ChatterResponseType};
use key::enclave::Enclave;
use lattice::rhex::{check::CheckStatus, intent::RhexIntent};

pub fn sign_as_author(
    _intent: &RhexIntent,
    _token: &[u8],
    _enclave: &Enclave,
) -> Result<ChatterResponse> {
    // Remote AuthorSign is disabled until capability-token authentication is wired;
    // clients sign locally via their own Enclave (e.g. lgateway / rhex-craft).
    Ok(ChatterResponse {
        version: 0,
        response: ChatterResponseType::Rejected(vec![CheckStatus::AccessDenied]),
        payload: vec![],
    })
}
