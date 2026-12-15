use anyhow::{Result, bail};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use iroh::PublicKey;
use key::enclave::Enclave;
use lattice::{
    Rhex,
    comms::{
        BLOB_PROTOCOL,
        blob::{BlobStreamReply, BlobStreamRequest, read_cbor_frame, write_cbor_frame},
        chatter::{ChatterRequest, ChatterRequestType, ChatterResponseType},
        submit::PeerClient,
    },
    rhex::{
        data::RhexData,
        intent::RhexIntent,
        signature::{RhexSignature, RhexSignatureType},
    },
};

pub fn decode_pk(b64: &str) -> Result<PublicKey> {
    let raw: [u8; 32] = URL_SAFE_NO_PAD
        .decode(b64.trim())?
        .try_into()
        .map_err(|_| anyhow::anyhow!("Expected 32-byte base64url public key"))?;
    Ok(PublicKey::from_bytes(&raw)?)
}

pub fn sign_author(enclave: &Enclave, rhex: &mut Rhex) -> Result<()> {
    let hash = rhex.get_hash(RhexSignatureType::Author);
    let (is_pq, pk_bytes, sig) = enclave.sign_agile_sigil(&rhex.intent.author, &hash)?;
    rhex.sigs.push(RhexSignature::from_agile_sigil(
        is_pq,
        &pk_bytes,
        sig,
        RhexSignatureType::Author,
    ));
    Ok(())
}

pub async fn push_blob(
    client: &PeerClient,
    enclave: &Enclave,
    author: PublicKey,
    usher: PublicKey,
    scope: &str,
    bytes: &[u8],
) -> Result<[u8; 32]> {
    let mut intent = RhexIntent::new();
    intent.scope = scope.to_string();
    let author_sigil = enclave
        .sigil_for_iroh(&author)
        .unwrap_or_else(|_| lattice::rhex::signature::sigil_bytes_for_pk(author.as_bytes()));
    intent.author = author_sigil;
    intent.usher = usher;
    intent.rt = "record:data".to_string();
    let mut auth_rhex = Rhex::build_with(&intent, &None, &vec![], &None);
    sign_author(enclave, &mut auth_rhex)?;

    let conn = client.endpoint.connect(usher, BLOB_PROTOCOL).await?;
    let (mut send, mut recv) = conn.open_bi().await?;
    write_cbor_frame(
        &mut send,
        &BlobStreamRequest::Push {
            scope: scope.to_string(),
            mime: Some("application/vnd.lattice.transform+zstd".to_string()),
            expected_size: Some(bytes.len() as u64),
            auth_rhex: Some(auth_rhex),
        },
    )
    .await?;
    let ack: BlobStreamReply = read_cbor_frame(&mut recv).await?;
    if !ack.ok {
        bail!("{}", ack.error.unwrap_or_else(|| "Blob push rejected".into()));
    }
    send.write_all(bytes).await?;
    send.finish()?;
    let done: BlobStreamReply = read_cbor_frame(&mut recv).await?;
    if !done.ok {
        bail!("{}", done.error.unwrap_or_else(|| "Blob push failed".into()));
    }
    done.hash.ok_or_else(|| anyhow::anyhow!("Missing hash from usher"))
}

pub async fn query_head(
    client: &PeerClient,
    enclave: &Enclave,
    author: PublicKey,
    usher: PublicKey,
    scope: &str,
) -> Result<Option<[u8; 32]>> {
    let mut intent = RhexIntent::new();
    intent.scope = scope.to_string();
    let author_sigil = enclave
        .sigil_for_iroh(&author)
        .unwrap_or_else(|_| lattice::rhex::signature::sigil_bytes_for_pk(author.as_bytes()));
    intent.author = author_sigil;
    intent.usher = usher;
    intent.rt = "query:head".to_string();
    let mut req_rhex = Rhex::build_with(&intent, &None, &vec![], &None);
    sign_author(enclave, &mut req_rhex)?;
    let resp = client
        .send(vec![ChatterRequest {
            version: 0,
            address: usher,
            request: ChatterRequestType::Submit(req_rhex),
        }])
        .await?;
    let first = resp
        .first()
        .ok_or_else(|| anyhow::anyhow!("Empty query:head response"))?;
    if let ChatterResponseType::Accepted(_) = &first.response
        && let Some(r) = first.payload.first()
        && let RhexData::Binary(b) = cbor2::from_slice::<RhexData>(&r.data)?
    {
        return Ok(cbor2::from_slice(&b)?);
    }
    Ok(None)
}

pub async fn append_record(
    client: &PeerClient,
    enclave: &Enclave,
    author: PublicKey,
    usher: PublicKey,
    scope: &str,
    prev: Option<[u8; 32]>,
    rt: &str,
    data: RhexData,
) -> Result<[u8; 32]> {
    let mut intent = RhexIntent::new();
    intent.prev = prev;
    intent.scope = scope.to_string();
    let author_sigil = enclave
        .sigil_for_iroh(&author)
        .unwrap_or_else(|_| lattice::rhex::signature::sigil_bytes_for_pk(author.as_bytes()));
    intent.author = author_sigil;
    intent.usher = usher;
    intent.rt = rt.to_string();
    intent.data_hash = Some(data.get_data_hash());
    let mut rhex = Rhex::build_with(&intent, &None, &vec![], &Some(data.to_vec()?));
    sign_author(enclave, &mut rhex)?;

    // UsherSign
    let u_resp = client
        .send(vec![ChatterRequest {
            version: 0,
            address: usher,
            request: ChatterRequestType::UsherSign {
                intent: rhex.intent.clone(),
                sigs: rhex.sigs.clone(),
            },
        }])
        .await?;
    match &u_resp
        .first()
        .ok_or_else(|| anyhow::anyhow!("Empty UsherSign"))?
        .response
    {
        ChatterResponseType::UsherSignResponse { context, sig, .. } => {
            rhex.context = Some(context.clone());
            rhex.sigs.push(sig.clone());
        }
        other => bail!("UsherSign failed: {other:?}"),
    }

    // QuorumSign
    let q_resp = client
        .send(vec![ChatterRequest {
            version: 0,
            address: usher,
            request: ChatterRequestType::QuorumSign {
                intent: rhex.intent.clone(),
                context: rhex.context.clone().unwrap(),
                sigs: rhex.sigs.clone(),
            },
        }])
        .await?;
    match &q_resp
        .first()
        .ok_or_else(|| anyhow::anyhow!("Empty QuorumSign"))?
        .response
    {
        ChatterResponseType::QuorumSignResponse { sig, .. } => {
            rhex.sigs.push(sig.clone());
        }
        other => bail!("QuorumSign failed: {other:?}"),
    }

    rhex.sort_sigs();
    rhex.finalize()?;
    let s_resp = client
        .send(vec![ChatterRequest {
            version: 0,
            address: usher,
            request: ChatterRequestType::Submit(rhex),
        }])
        .await?;
    match &s_resp
        .first()
        .ok_or_else(|| anyhow::anyhow!("Empty Submit"))?
        .response
    {
        ChatterResponseType::Appended { final_hash, .. } => Ok(*final_hash),
        other => bail!("Submit failed: {other:?}"),
    }
}
