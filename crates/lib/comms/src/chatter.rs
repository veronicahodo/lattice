use anyhow::{Result, bail};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use iroh::EndpointId;
use lattice::{
    Rhex,
    rhex::{
        check::CheckStatus,
        context::RhexContext,
        intent::RhexIntent,
        signature::{RhexSignature, RhexSignatureType},
    },
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatterRequest {
    pub version: u16,
    pub address: EndpointId,
    pub request: ChatterRequestType,
}

impl ChatterRequest {
    pub fn to_vec(&self) -> Result<Vec<u8>> {
        Ok(cbor2::to_canonical_vec(self)?)
    }

    pub fn from_slice(slice: &[u8]) -> Result<Self> {
        Ok(cbor2::from_slice(slice)?)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatterResponse {
    pub version: u16,
    pub response: ChatterResponseType,
    pub payload: Vec<Rhex>,
}

impl ChatterResponse {
    pub fn to_vec(&self) -> Result<Vec<u8>> {
        Ok(cbor2::to_canonical_vec(self)?)
    }

    pub fn from_slice(slice: &[u8]) -> Result<Self> {
        Ok(cbor2::from_slice(slice)?)
    }

    pub fn to_string(&self) -> Result<String> {
        let response = match &self.response {
            ChatterResponseType::Accepted(hash) => {
                format!("Accepted ({})", URL_SAFE_NO_PAD.encode(&hash))
            }
            ChatterResponseType::Appended { scope, final_hash } => format!(
                "Appended to scope `{}`, final hash is {}",
                scope,
                URL_SAFE_NO_PAD.encode(final_hash)
            ),
            ChatterResponseType::AuthorSignResponse { intent_hash, sig } => format!(
                "Author signed over {} with the signature being {}",
                URL_SAFE_NO_PAD.encode(intent_hash),
                URL_SAFE_NO_PAD.encode(&sig.sig)
            ),
            ChatterResponseType::UsherSignResponse {
                usher_hash,
                context,
                sig,
            } => format!(
                "Usher stamped time as {}, then signed over {} with the signature being {}",
                context.at,
                URL_SAFE_NO_PAD.encode(usher_hash),
                URL_SAFE_NO_PAD.encode(&sig.sig)
            ),
            ChatterResponseType::QuorumSignResponse { sig_hash, sig } => {
                let time = match sig.t {
                    RhexSignatureType::Quorum(time) => time,
                    _ => bail!("Uh, wut?"),
                };
                format!(
                    "Quorum signed @ {} over {}, with the sig being {}",
                    time::print_gt(&time),
                    URL_SAFE_NO_PAD.encode(sig_hash),
                    URL_SAFE_NO_PAD.encode(&sig.sig)
                )
            }
            ChatterResponseType::ObserverSignResponse(sig) => {
                let time = match sig.t {
                    RhexSignatureType::Observer(time) => time,
                    _ => bail!("Once again... wut?"),
                };
                format!(
                    "Observer signed @ {}, with the sig being {}",
                    time::print_gt(&time),
                    URL_SAFE_NO_PAD.encode(&sig.sig)
                )
            }
            ChatterResponseType::UnknownQuery(rt) => format!("Unknown query type: {rt}"),
            ChatterResponseType::Rejected(status) => {
                let mut reasons = Vec::new();
                for s in status {
                    reasons.push(format!("{}", s.clone()));
                }
                format!("Rejected for these reasons: {:?}", reasons)
            }
        };
        let final_str = format!("Chatter Response:\n{}\n", response);
        Ok(final_str)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ChatterRequestType {
    AuthorSign {
        intent: RhexIntent,
        token: Vec<u8>,
    },
    UsherSign {
        intent: RhexIntent,
        sigs: Vec<RhexSignature>,
    },
    QuorumSign {
        intent: RhexIntent,
        context: RhexContext,
        sigs: Vec<RhexSignature>,
    },
    ObserverSign([u8; 32]),
    Submit(Rhex),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ChatterResponseType {
    AuthorSignResponse {
        intent_hash: [u8; 32],
        sig: RhexSignature,
    },
    UsherSignResponse {
        usher_hash: [u8; 32],
        context: RhexContext,
        sig: RhexSignature,
    },
    QuorumSignResponse {
        sig_hash: [u8; 32],
        sig: RhexSignature,
    },
    ObserverSignResponse(RhexSignature),
    Appended {
        scope: String,
        final_hash: [u8; 32],
    },
    Accepted([u8; 32]),
    UnknownQuery(String),
    Rejected(Vec<CheckStatus>),
}
