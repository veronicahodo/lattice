use anyhow::{Result, bail};
use comms::chatter::{ChatterRequest, ChatterRequestType, ChatterResponseType};
use iroh::{EndpointId, PublicKey};
use scope::rhex::{Rhex, data::RhexData, intent::RhexIntent};

pub async fn get_head_from_lattice(
    as_key: &PublicKey,
    address: &EndpointId,
    scope: &String,
) -> Result<Option<[u8; 32]>> {
    let mut intent = RhexIntent::new();
    intent.scope = scope.clone();
    intent.author = as_key.clone();
    intent.usher = address.clone();
    intent.schema = Some("rhex://schema.request.head/@0".to_string());
    intent.rt = "request:head".to_string();
    intent.data_hash = None;
    let rhex = Rhex::build_with(&intent, &None, &vec![], &None);

    let request = ChatterRequest {
        version: 0,
        address: address.clone(),
        request: ChatterRequestType::Submit(rhex),
    };
    let result = comms::submit::submit(vec![request]).await?;
    let result: comms::chatter::ChatterResponse = result[0].clone();
    let head: Option<[u8; 32]> = match result.response {
        ChatterResponseType::Accepted(_hash) => {
            let data = RhexData::from_slice(&result.payload[0].data).unwrap();
            match data {
                RhexData::Binary(head) => cbor2::from_slice(&head)?,
                _ => bail!("Wrong data type"),
            }
        }
        _ => bail!("Invalid response when getting head"),
    };

    Ok(head)
}
