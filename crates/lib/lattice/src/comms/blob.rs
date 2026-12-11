use anyhow::{Result, bail};
use iroh::{PublicKey, Signature};
use key::enclave::Enclave;
use crate::Rhex;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

pub const MAX_BLOB_CONTROL_FRAME: usize = 1024 * 1024; // 1 MiB for JSON/CBOR headers
pub const DEFAULT_BLOB_TOKEN_TTL_MS: u64 = 180_000; // 3 minutes

/// Claims inside a short-lived Ed25519 capability token authorizing a key
/// to read a specific `hash` within `scope`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlobCapClaims {
    pub scope: String,
    pub hash: [u8; 32],
    pub grantee: [u8; 32],
    pub issued_by: [u8; 32],
    pub iat: u64,
    pub exp: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlobCapToken {
    pub claims: BlobCapClaims,
    pub sig: Vec<u8>,
}

impl BlobCapToken {
    pub fn sign_with_enclave(claims: BlobCapClaims, enclave: &Enclave) -> Result<Self> {
        let issuer = PublicKey::from_bytes(&claims.issued_by)?;
        let msg = cbor2::to_canonical_vec(&claims)?;
        let sig = enclave.sign(&issuer, &msg)?;
        Ok(Self {
            claims,
            sig: sig.to_vec(),
        })
    }

    pub fn verify(&self, expected_scope: &str, expected_hash: &[u8; 32], now_ms: u64) -> Result<()> {
        if self.claims.scope != expected_scope {
            bail!("BlobCapToken scope mismatch");
        }
        if &self.claims.hash != expected_hash {
            bail!("BlobCapToken hash mismatch");
        }
        if now_ms > self.claims.exp {
            bail!("BlobCapToken expired");
        }
        let issuer = PublicKey::from_bytes(&self.claims.issued_by)?;
        let sig_arr: [u8; 64] = self
            .sig
            .clone()
            .try_into()
            .map_err(|_| anyhow::anyhow!("Invalid BlobCapToken signature length"))?;
        let sig = Signature::from_bytes(&sig_arr);
        let msg = cbor2::to_canonical_vec(&self.claims)?;
        issuer
            .verify(&msg, &sig)
            .map_err(|e| anyhow::anyhow!("Invalid BlobCapToken signature: {e}"))?;
        Ok(())
    }

    /// Computes the Proof-of-Possession message signed by `grantee` when
    /// `conn.remote_id()` differs from `claims.grantee`.
    pub fn pop_message(&self, nonce: &[u8; 32]) -> Vec<u8> {
        let mut out = Vec::with_capacity(32 + self.sig.len());
        out.extend_from_slice(nonce);
        out.extend_from_slice(&self.sig);
        out
    }

    pub fn verify_pop(&self, nonce: &[u8; 32], pop_sig: &[u8]) -> Result<()> {
        let grantee = PublicKey::from_bytes(&self.claims.grantee)?;
        let sig_arr: [u8; 64] = pop_sig
            .try_into()
            .map_err(|_| anyhow::anyhow!("Invalid PoP signature length"))?;
        let sig = Signature::from_bytes(&sig_arr);
        let msg = self.pop_message(nonce);
        grantee
            .verify(&msg, &sig)
            .map_err(|e| anyhow::anyhow!("Invalid PoP signature: {e}"))?;
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum BlobStreamRequest {
    Pull {
        scope: String,
        hash: [u8; 32],
        offset: u64,
        len: Option<u64>,
        token: Option<BlobCapToken>,
    },
    Head {
        scope: String,
        hash: [u8; 32],
        token: Option<BlobCapToken>,
    },
    Push {
        scope: String,
        mime: Option<String>,
        expected_size: Option<u64>,
        auth_rhex: Option<Rhex>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlobStreamReply {
    pub ok: bool,
    pub error: Option<String>,
    pub size: Option<u64>,
    pub mime: Option<String>,
    pub hash: Option<[u8; 32]>,
    pub challenge: Option<[u8; 32]>,
}

impl BlobStreamReply {
    pub fn err(msg: impl Into<String>) -> Self {
        Self {
            ok: false,
            error: Some(msg.into()),
            size: None,
            mime: None,
            hash: None,
            challenge: None,
        }
    }
}

pub async fn write_cbor_frame<W: AsyncWrite + Unpin, T: Serialize>(w: &mut W, val: &T) -> Result<()> {
    let bytes = cbor2::to_canonical_vec(val)?;
    if bytes.len() > MAX_BLOB_CONTROL_FRAME {
        bail!("Control frame too large: {} bytes", bytes.len());
    }
    let len = (bytes.len() as u32).to_be_bytes();
    w.write_all(&len).await?;
    w.write_all(&bytes).await?;
    w.flush().await?;
    Ok(())
}

pub async fn read_cbor_frame<R: AsyncRead + Unpin, T: serde::de::DeserializeOwned>(r: &mut R) -> Result<T> {
    let mut len_buf = [0u8; 4];
    r.read_exact(&mut len_buf).await?;
    let len = u32::from_be_bytes(len_buf) as usize;
    if len == 0 || len > MAX_BLOB_CONTROL_FRAME {
        bail!("Invalid control frame length: {len}");
    }
    let mut buf = vec![0u8; len];
    r.read_exact(&mut buf).await?;
    Ok(cbor2::from_slice(&buf)?)
}


use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::Arc;
use tokio::sync::{Mutex, RwLock, mpsc};
use crate::comms::{
    BLOB_PROTOCOL,
    chatter::{ChatterRequest, ChatterRequestType, ChatterResponseType},
    submit::PeerClient,
};
use crate::rhex::{
    data::RhexData,
    intent::RhexIntent,
    rt_structs::request::RtRequestBlob,
    signature::{RhexSignature, RhexSignatureType},
};

pub const FUNNEL_BLOCK_SIZE: u64 = 512 * 1024; // 512 KiB
pub const FUNNEL_LOOKAHEAD: usize = 4;

pub type BlobCapCache = Arc<RwLock<HashMap<(String, [u8; 32], [u8; 32]), BlobCapToken>>>;

fn now_unix_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub async fn fetch_blob_cap_token(
    client: &PeerClient,
    cache: &BlobCapCache,
    enclave: &Arc<RwLock<Enclave>>,
    version: u16,
    address: PublicKey,
    scope: &str,
    hash: [u8; 32],
    author_pk: PublicKey,
) -> Result<BlobCapToken> {
    let cache_key = (scope.to_string(), hash, *author_pk.as_bytes());
    let now_ms = now_unix_ms();
    {
        let guard = cache.read().await;
        if let Some(tok) = guard.get(&cache_key) {
            if now_ms.saturating_add(15_000) < tok.claims.exp {
                return Ok(tok.clone());
            }
        }
    }
    let req_struct = RtRequestBlob {
        hash,
        offset: 0,
        len: None,
    };
    let data = RhexData::Binary(req_struct.to_vec()?);
    let mut intent = RhexIntent::new();
    intent.scope = scope.to_string();
    let (author_sigil, is_pq, pk_bytes, sig) = {
        let enc = enclave.read().await;
        let sigil = enc
            .sigil_for_iroh(&author_pk)
            .unwrap_or_else(|_| crate::rhex::signature::sigil_bytes_for_pk(author_pk.as_bytes()));
        intent.author = sigil;
        intent.usher = address;
        intent.rt = "query:blob.token".to_string();
        intent.data_hash = Some(data.get_data_hash());
        let tmp_rhex = Rhex::build_with(&intent, &None, &vec![], &Some(data.to_vec()?));
        let h = tmp_rhex.get_hash(RhexSignatureType::Author);
        let (is_pq, pk_bytes, sig) = enc.sign_agile_sigil(&sigil, &h)?;
        (sigil, is_pq, pk_bytes, sig)
    };
    intent.author = author_sigil;
    let mut req_rhex = Rhex::build_with(&intent, &None, &vec![], &Some(data.to_vec()?));
    req_rhex.sigs.push(RhexSignature::from_agile_sigil(
        is_pq,
        &pk_bytes,
        sig,
        RhexSignatureType::Author,
    ));

    let req = ChatterRequest {
        version,
        address,
        request: ChatterRequestType::Submit(req_rhex),
    };
    let responses = client.send(vec![req]).await?;
    let first = responses
        .first()
        .ok_or_else(|| anyhow::anyhow!("Empty response from usher"))?;
    match &first.response {
        ChatterResponseType::Accepted(_) => {
            let reply = first
                .payload
                .first()
                .ok_or_else(|| anyhow::anyhow!("Missing token payload"))?;
            let rd = RhexData::from_slice(&reply.data).map_err(|e| anyhow::anyhow!("{e:?}"))?;
            match rd {
                RhexData::Binary(bytes) => {
                    let tok: BlobCapToken = cbor2::from_slice(&bytes)?;
                    cache.write().await.insert(cache_key, tok.clone());
                    Ok(tok)
                }
                _ => bail!("Expected Binary BlobCapToken"),
            }
        }
        ChatterResponseType::Rejected(st) => bail!("Rejected: {st:?}"),
        other => bail!("Unexpected response: {other:?}"),
    }
}

async fn answer_pop_if_needed(
    enclave: &Arc<RwLock<Enclave>>,
    token: &BlobCapToken,
    challenge: Option<[u8; 32]>,
    author_pk: PublicKey,
    send: &mut iroh::endpoint::SendStream,
) -> Result<()> {
    if let Some(nonce) = challenge {
        let msg = token.pop_message(&nonce);
        let sig = enclave.read().await.sign(&author_pk, &msg)?;
        send.write_all(&sig).await?;
        send.flush().await?;
    }
    Ok(())
}

pub async fn query_blob_head(
    endpoint: &iroh::Endpoint,
    enclave: &Arc<RwLock<Enclave>>,
    peer: PublicKey,
    scope: &str,
    hash: [u8; 32],
    token: &BlobCapToken,
    author_pk: PublicKey,
) -> Result<(u64, Option<String>)> {
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        let conn = endpoint.connect(peer, BLOB_PROTOCOL).await?;
        let (mut send, mut recv) = conn.open_bi().await?;
        write_cbor_frame(
            &mut send,
            &BlobStreamRequest::Head {
                scope: scope.to_string(),
                hash,
                token: Some(token.clone()),
            },
        )
        .await?;
        let reply: BlobStreamReply = read_cbor_frame(&mut recv).await?;
        if !reply.ok {
            bail!("{}", reply.error.unwrap_or_else(|| "Head rejected".into()));
        }
        answer_pop_if_needed(enclave, token, reply.challenge, author_pk, &mut send).await?;
        let _ = send.finish();
        Ok((reply.size.unwrap_or(0), reply.mime))
    })
    .await
    .map_err(|_| anyhow::anyhow!("query_blob_head timed out"))?
}

async fn pull_authed_block(
    endpoint: &iroh::Endpoint,
    enclave: &Arc<RwLock<Enclave>>,
    peer: PublicKey,
    scope: &str,
    hash: [u8; 32],
    offset: u64,
    len: u64,
    token: &BlobCapToken,
    author_pk: PublicKey,
) -> Result<Vec<u8>> {
    tokio::time::timeout(std::time::Duration::from_secs(30), async {
        let conn = endpoint.connect(peer, BLOB_PROTOCOL).await?;
        let (mut send, mut recv) = conn.open_bi().await?;
        write_cbor_frame(
            &mut send,
            &BlobStreamRequest::Pull {
                scope: scope.to_string(),
                hash,
                offset,
                len: Some(len),
                token: Some(token.clone()),
            },
        )
        .await?;
        let reply: BlobStreamReply = read_cbor_frame(&mut recv).await?;
        if !reply.ok {
            bail!("{}", reply.error.unwrap_or_else(|| "Pull rejected".into()));
        }
        answer_pop_if_needed(enclave, token, reply.challenge, author_pk, &mut send).await?;
        let _ = send.finish();
        let bytes = recv.read_to_end((len as usize) + 1024).await?;
        Ok(bytes)
    })
    .await
    .map_err(|_| anyhow::anyhow!("pull_authed_block timed out"))?
}

pub async fn run_sliding_window_funnel(
    endpoint: iroh::Endpoint,
    enclave: Arc<RwLock<Enclave>>,
    peers: Vec<PublicKey>,
    scope: String,
    hash: [u8; 32],
    start: u64,
    total_len: u64,
    full_blob_size: u64,
    token: BlobCapToken,
    author_pk: PublicKey,
    out_tx: mpsc::Sender<Result<Vec<u8>, std::io::Error>>,
) -> Result<()> {
    let verify_full = start == 0 && total_len == full_blob_size;
    let mut full_hasher = if verify_full { Some(blake3::Hasher::new()) } else { None };
    let num_blocks = total_len.div_ceil(FUNNEL_BLOCK_SIZE);
    let pending = Arc::new(Mutex::new((0..num_blocks).collect::<VecDeque<u64>>()));
    let in_flight = Arc::new(Mutex::new(HashSet::<u64>::new()));
    let reorder = Arc::new(Mutex::new(BTreeMap::<u64, Vec<u8>>::new()));
    let next_emit = Arc::new(Mutex::new(0u64));
    let (notify_tx, mut notify_rx) = mpsc::channel::<()>(32);

    let mut workers = Vec::new();
    for peer in peers {
        let ep = endpoint.clone();
        let enc = Arc::clone(&enclave);
        let sc = scope.clone();
        let tok = token.clone();
        let pend = Arc::clone(&pending);
        let inf = Arc::clone(&in_flight);
        let reo = Arc::clone(&reorder);
        let nxt = Arc::clone(&next_emit);
        let ntx = notify_tx.clone();

        workers.push(tokio::spawn(async move {
            loop {
                let idx_opt = {
                    let cur_next = *nxt.lock().await;
                    let mut pg = pend.lock().await;
                    match pg.front().copied() {
                        Some(idx) if idx < cur_next + (FUNNEL_LOOKAHEAD as u64) => {
                            pg.pop_front();
                            inf.lock().await.insert(idx);
                            Some(idx)
                        }
                        _ => None,
                    }
                };
                let Some(idx) = idx_opt else {
                    if pend.lock().await.is_empty() && inf.lock().await.is_empty() {
                        break;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(15)).await;
                    continue;
                };

                let off = start + idx * FUNNEL_BLOCK_SIZE;
                let len = (total_len - idx * FUNNEL_BLOCK_SIZE).min(FUNNEL_BLOCK_SIZE);
                match pull_authed_block(&ep, &enc, peer, &sc, hash, off, len, &tok, author_pk).await {
                    Ok(bytes) => {
                        reo.lock().await.insert(idx, bytes);
                        inf.lock().await.remove(&idx);
                        let _ = ntx.try_send(());
                    }
                    Err(_) => {
                        inf.lock().await.remove(&idx);
                        pend.lock().await.push_front(idx);
                        break;
                    }
                }
            }
        }));
    }
    drop(notify_tx);

    loop {
        loop {
            let cur = *next_emit.lock().await;
            let chunk_opt = reorder.lock().await.remove(&cur);
            let Some(chunk) = chunk_opt else {
                break;
            };
            *next_emit.lock().await = cur + 1;
            if let Some(h) = full_hasher.as_mut() {
                h.update(&chunk);
            }
            if out_tx.send(Ok(chunk)).await.is_err() {
                return Ok(());
            }
        }
        if *next_emit.lock().await >= num_blocks {
            break;
        }
        if notify_rx.recv().await.is_none() {
            let cur = *next_emit.lock().await;
            if cur >= num_blocks {
                break;
            }
            if !reorder.lock().await.contains_key(&cur) {
                bail!("Stream ended early at block {cur}/{num_blocks}");
            }
        }
    }

    for w in workers {
        let _ = w.await;
    }
    if let Some(h) = full_hasher {
        let actual: [u8; 32] = h.finalize().into();
        if actual != hash {
            bail!("Full-blob BLAKE3 verification failed");
        }
    }
    Ok(())
}
