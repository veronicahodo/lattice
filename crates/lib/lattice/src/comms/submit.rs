use std::{collections::HashMap, sync::Arc};

use anyhow::{Result, bail};
use iroh::{Endpoint, EndpointId, endpoint::{Connection, presets}};
use crate::rhex::{Rhex, signature::RhexSignatureType};
use tokio::sync::RwLock;
use crate::util::log;

use crate::comms::{
    COMM_PROTOCOL,
    chatter::{ChatterRequest, ChatterRequestType, ChatterResponse, ChatterResponseType},
};

/// Persistent client that holds one `iroh::Endpoint` and reuses open QUIC
/// `Connection`s per `EndpointId`, opening lightweight bi-streams for each RPC.
#[derive(Clone)]
pub struct PeerClient {
    pub endpoint: Endpoint,
    conns: Arc<RwLock<HashMap<EndpointId, Connection>>>,
}

impl PeerClient {
    pub fn new(endpoint: Endpoint) -> Self {
        Self {
            endpoint,
            conns: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    pub async fn bind_default() -> Result<Self> {
        let endpoint = Endpoint::bind(presets::N0).await?;
        Ok(Self::new(endpoint))
    }

    pub async fn get_or_connect(&self, addr: EndpointId) -> Result<Connection> {
        {
            let guard = self.conns.read().await;
            if let Some(conn) = guard.get(&addr) {
                if conn.close_reason().is_none() {
                    return Ok(conn.clone());
                }
            }
        }
        let conn = self.endpoint.connect(addr, COMM_PROTOCOL).await?;
        self.conns.write().await.insert(addr, conn.clone());
        Ok(conn)
    }

    pub async fn close(&self) {
        let conns: Vec<Connection> = {
            let mut guard = self.conns.write().await;
            guard.drain().map(|(_, c)| c).collect()
        };
        for conn in conns {
            conn.close(0u32.into(), b"done");
        }
        let _ = tokio::time::timeout(
            std::time::Duration::from_millis(100),
            self.endpoint.close(),
        )
        .await;
    }

    pub async fn send(&self, requests: Vec<ChatterRequest>) -> Result<Vec<ChatterResponse>> {
        let max_size = 1024 * 1024;
        let mut responses = Vec::new();
        for req in requests {
            let connection = match self.get_or_connect(req.address).await {
                Ok(conn) => conn,
                Err(e) => {
                    log::warn(
                        "comms",
                        format!("connect {} failed: {e}", log::short_key(&req.address)),
                    );
                    continue;
                }
            };

            let (mut send_stream, mut recv_stream) = match connection.open_bi().await {
                Ok(streams) => streams,
                Err(_) => {
                    // Connection may have gone stale; evict and reconnect once
                    self.conns.write().await.remove(&req.address);
                    let fresh = self.get_or_connect(req.address).await?;
                    fresh.open_bi().await?
                }
            };

            let data = cbor2::to_canonical_vec(&vec![req.clone()])?;
            send_stream.write_all(&data).await?;
            send_stream.finish()?;

            let response_bytes = recv_stream.read_to_end(max_size).await?;
            let response: Vec<ChatterResponse> = cbor2::from_slice(&response_bytes)?;
            responses.extend(response.clone());

            log::info("comms", format!("response from {}", log::short_key(&req.address)));
            for r in response {
                log::info("comms", r.to_string()?.trim());
                for out in r.payload {
                    let scope_lbl = log::scope_label(&out.intent.scope);
                    let hash_lbl = log::short_opt_hash(out.curr);
                    let author_lbl = crate::rhex::signature::format_sigil(&out.intent.author);
                    log::info(
                        "comms",
                        format!("[{scope_lbl}/{hash_lbl} {} (author {author_lbl})]", out.intent.rt),
                    );
                }
            }
        }
        Ok(responses)
    }
    pub async fn usher_sign(&self, version: u16, address: EndpointId, rhex: &mut Rhex) -> Result<()> {
        let req = ChatterRequest {
            version,
            address,
            request: ChatterRequestType::UsherSign {
                intent: rhex.intent.clone(),
                sigs: rhex.sigs.clone(),
            },
        };
        let response = self.send(vec![req]).await?;
        match &response
            .first()
            .ok_or_else(|| anyhow::anyhow!("Empty response"))?
            .response
        {
            ChatterResponseType::UsherSignResponse {
                usher_hash,
                context,
                sig,
            } => {
                rhex.context = Some(context.clone());
                rhex.sigs.push(sig.clone());
                let expected = rhex.get_hash(RhexSignatureType::Usher);
                if usher_hash != &expected {
                    bail!("Usher hash mismatch on UsherSignResponse");
                }
                Ok(())
            }
            ChatterResponseType::Rejected(status) => bail!("UsherSign rejected: {:?}", status),
            other => bail!("Unexpected UsherSign response: {:?}", other),
        }
    }

    pub async fn quorum_sign(&self, version: u16, address: EndpointId, rhex: &mut Rhex) -> Result<()> {
        let context = rhex
            .context
            .clone()
            .ok_or_else(|| anyhow::anyhow!("Missing context before QuorumSign"))?;
        let req = ChatterRequest {
            version,
            address,
            request: ChatterRequestType::QuorumSign {
                intent: rhex.intent.clone(),
                context,
                sigs: rhex.sigs.clone(),
            },
        };
        let response = self.send(vec![req]).await?;
        match &response
            .first()
            .ok_or_else(|| anyhow::anyhow!("Empty response"))?
            .response
        {
            ChatterResponseType::QuorumSignResponse { sig_hash, sig } => {
                let quorum_time = match sig.t {
                    RhexSignatureType::Quorum(t) => t,
                    _ => bail!("Expected Quorum signature type"),
                };
                let expected = rhex.get_hash(RhexSignatureType::Quorum(quorum_time));
                if &expected != sig_hash {
                    bail!("Quorum hash mismatch");
                }
                rhex.sigs.push(sig.clone());
                Ok(())
            }
            ChatterResponseType::Rejected(status) => bail!("QuorumSign rejected: {:?}", status),
            other => bail!("Unexpected QuorumSign response: {:?}", other),
        }
    }

    /// Sends only the 32-byte blind `observer_digest` to an observer node, receives its
    /// micromark-timestamped signature, verifies it, and appends it to `rhex.sigs`.
    pub async fn observer_sign(&self, version: u16, address: EndpointId, rhex: &mut Rhex) -> Result<()> {
        let digest = rhex.observer_digest();
        let req = ChatterRequest {
            version,
            address,
            request: ChatterRequestType::ObserverSign(digest),
        };
        let response = self.send(vec![req]).await?;
        match &response
            .first()
            .ok_or_else(|| anyhow::anyhow!("Empty response"))?
            .response
        {
            ChatterResponseType::ObserverSignResponse(sig) => {
                let obs_time = match sig.t {
                    RhexSignatureType::Observer(t) => t,
                    _ => bail!("Expected Observer signature type"),
                };
                if sig.pk.key_bytes.len() > 10 {
                    let expected_msg = Rhex::observer_time_hash(&digest, obs_time);
                    if !sig
                        .validate_with_pq_bytes(&expected_msg, &sig.pk.key_bytes)
                        .unwrap_or(false)
                    {
                        bail!("Observer signature verification failed");
                    }
                }
                rhex.sigs.push(sig.clone());
                Ok(())
            }
            ChatterResponseType::Rejected(status) => bail!("ObserverSign rejected: {:?}", status),
            other => bail!("Unexpected ObserverSign response: {:?}", other),
        }
    }
}

pub fn finalize_rhex(rhex: &Rhex) -> Result<Rhex> {
    let mut r = rhex.clone();
    r.sort_sigs();
    let iroh = r.to_iroh()?;
    let hash = iroh.to_hash()?;
    r.curr = Some(*hash.as_bytes());
    Ok(r)
}

pub async fn submit(requests: Vec<ChatterRequest>) -> Result<Vec<ChatterResponse>> {
    let client = PeerClient::bind_default().await?;
    let output = client.send(requests).await;
    client.close().await;
    output
}

pub async fn submit_with_endpoint(
    endpoint: &Endpoint,
    requests: Vec<ChatterRequest>,
) -> Result<Vec<ChatterResponse>> {
    let client = PeerClient::new(endpoint.clone());
    client.send(requests).await
}
