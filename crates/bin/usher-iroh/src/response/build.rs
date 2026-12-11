use anyhow::Result;
use lattice::comms::chatter::{ChatterResponse, ChatterResponseType};
use lattice::Rhex;

pub fn build_response(
    response_type: &ChatterResponseType,
    rhex: &Vec<Rhex>,
) -> Result<ChatterResponse> {
    Ok(ChatterResponse {
        version: 0,
        response: response_type.clone(),
        payload: rhex.clone(),
    })
}
