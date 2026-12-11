use anyhow::{Result, bail};
use lattice::comms::chatter::{ChatterRequest, ChatterRequestType, ChatterResponseType};
use iroh::EndpointId;
use key::enclave::Enclave;
use lattice::scope::rhex::{
    Rhex,
    data::RhexData,
    intent::RhexIntent,
    signature::{RhexSignature, RhexSignatureType},
};

pub async fn get_head_from_lattice(
    as_key: &[u8; 10],
    address: &EndpointId,
    scope: &String,
    enclave_path: Option<&String>,
) -> Result<Option<[u8; 32]>> {
    let mut intent = RhexIntent::new();
    intent.scope = scope.clone();
    intent.author = *as_key;
    intent.usher = address.clone();
    intent.schema = Some("lattice://schema.request.head/@0".to_string());
    intent.rt = "query:head".to_string();
    intent.data_hash = None;
    let mut rhex = Rhex::build_with(&intent, &None, &vec![], &None);

    if let Some(path) = enclave_path {
        let mut enc = Enclave::new(Some(path));
        enc.populate()?;
        if enc.sigils.contains_key(as_key) {
            let hash = rhex.get_hash(RhexSignatureType::Author);
            let (is_pq, pk_bytes, sig) = enc.sign_agile_sigil(as_key, &hash)?;
            rhex.sigs.push(RhexSignature::from_agile_inline(
                is_pq,
                pk_bytes,
                sig,
                RhexSignatureType::Author,
            ));
        }
    }

    let request = ChatterRequest {
        version: 0,
        address: address.clone(),
        request: ChatterRequestType::Submit(rhex),
    };
    let result = lattice::comms::submit::submit(vec![request]).await?;
    let result: lattice::comms::chatter::ChatterResponse = result[0].clone();
    let head: Option<[u8; 32]> = match result.response {
        ChatterResponseType::Accepted(_hash) => {
            let data = RhexData::from_slice(&result.payload[0].data).unwrap();
            match data {
                RhexData::Binary(head) => cbor2::from_slice(&head)?,
                _ => bail!("Wrong data type"),
            }
        }
        ChatterResponseType::Rejected(st) => bail!("query:head rejected: {:?}", st),
        other => bail!("Invalid response when getting head: {:?}", other),
    };

    Ok(head)
}
