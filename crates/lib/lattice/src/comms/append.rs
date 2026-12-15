use anyhow::{Result, bail};
use iroh::EndpointId;
use key::enclave::Enclave;
use rhex::{
    Rhex,
    data::RhexData,
    intent::RhexIntent,
    rt,
    signature::{RhexSignature, RhexSignatureType},
};

use crate::comms::{
    chatter::{ChatterRequest, ChatterRequestType, ChatterResponse, ChatterResponseType},
    submit::PeerClient,
};

/// Signs `intent` (and optional `data`) locally with the author key in `enclave`,
/// returning an unsigned-by-usher `Rhex` ready for `PeerClient::usher_sign`.
pub fn author_sign_local(
    intent: &RhexIntent,
    data: Option<&RhexData>,
    enclave: &Enclave,
    inline_full_key: bool,
) -> Result<Rhex> {
    let raw_data = match data {
        Some(d) => Some(d.to_vec()?),
        None => None,
    };
    let mut rhex = Rhex::build_with(intent, &None, &vec![], &raw_data);
    let h = rhex.get_hash(RhexSignatureType::Author);
    let (is_pq, pk_bytes, sig) = enclave.sign_agile_sigil(&intent.author, &h)?;
    let rhex_sig = if inline_full_key {
        RhexSignature::from_agile_inline(is_pq, pk_bytes, sig, RhexSignatureType::Author)
    } else {
        RhexSignature::from_agile_sigil(is_pq, &pk_bytes, sig, RhexSignatureType::Author)
    };
    rhex.sigs.push(rhex_sig);
    Ok(rhex)
}

/// Queries the current head hash of `scope` from `usher`.
pub async fn query_head(
    client: &PeerClient,
    version: u16,
    usher: EndpointId,
    scope: &str,
    author_sigil: [u8; 10],
    enclave: &Enclave,
    inline_full_key: bool,
) -> Result<Option<[u8; 32]>> {
    let mut intent = RhexIntent::new();
    intent.scope = scope.to_string();
    intent.author = author_sigil;
    intent.usher = usher;
    intent.rt = rt::QUERY_HEAD.to_string();

    let rhex = author_sign_local(&intent, None, enclave, inline_full_key)?;
    let req = ChatterRequest {
        version,
        address: usher,
        request: ChatterRequestType::Submit(rhex),
    };
    let responses = client.send(vec![req]).await?;
    let first = responses
        .first()
        .ok_or_else(|| anyhow::anyhow!("Empty response from usher on query:head"))?;
    match &first.response {
        ChatterResponseType::Accepted(head) => Ok(if *head == [0u8; 32] { None } else { Some(*head) }),
        ChatterResponseType::Rejected(reasons) => bail!("query:head rejected: {:?}", reasons),
        other => bail!("Unexpected query:head response: {:?}", other),
    }
}

/// Runs the shared `UsherSign` -> `QuorumSign` -> `ObserverSign` -> `finalize` -> `Submit` pipeline.
pub async fn submit_rhex_pipeline(
    client: &PeerClient,
    version: u16,
    rhex: &mut Rhex,
    quorum_peers: &[EndpointId],
    observer_peers: &[EndpointId],
) -> Result<ChatterResponse> {
    let usher = rhex.intent.usher;
    client.usher_sign(version, usher, rhex).await?;

    for q_peer in quorum_peers {
        client.quorum_sign(version, *q_peer, rhex).await?;
    }
    for o_peer in observer_peers {
        client.observer_sign(version, *o_peer, rhex).await?;
    }

    rhex.finalize()?;
    let req = ChatterRequest {
        version,
        address: usher,
        request: ChatterRequestType::Submit(rhex.clone()),
    };
    let responses = client.send(vec![req]).await?;
    let first = responses
        .into_iter()
        .next()
        .ok_or_else(|| anyhow::anyhow!("Empty response on Submit"))?;
    if let ChatterResponseType::Rejected(ref reasons) = first.response {
        bail!("Submit rejected: {:?}", reasons);
    }
    Ok(first)
}

/// Signs a blind 32-byte `observer_digest` bound to the current Galactic Time in micromarks:
/// `SIG(BLAKE3("RHEX_OBSERVER_TIME_0" || blind_digest || time_micromarks))`.
pub fn sign_observer_digest(
    enclave: &Enclave,
    key: &iroh::PublicKey,
    digest: &[u8; 32],
) -> Result<RhexSignature> {
    let time = time::get_current_time();
    let msg = Rhex::observer_time_hash(digest, time);
    let (is_pq, pk_bytes, sig) = enclave.sign_agile(key, &msg)?;
    Ok(RhexSignature::from_agile_inline(
        is_pq,
        pk_bytes,
        sig,
        RhexSignatureType::Observer(time),
    ))
}
