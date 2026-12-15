use anyhow::{Result, bail};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use iroh::EndpointId;
use crate::{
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

impl ChatterRequestType {
    /// Enforces the strict Chatter state machine:
    /// - `UsherSign` requires at least one `Author` signature.
    /// - `QuorumSign` requires at least one `Author` signature and one `Usher` signature.
    /// - `ObserverSign` only accepts a 32-byte blind digest.
    /// - `Submit` for non-query records requires `context` and `curr` when finalized, or at least one `Author` signature.
    pub fn validate_stage_order(&self) -> Result<()> {
        match self {
            ChatterRequestType::AuthorSign { .. } => Ok(()),
            ChatterRequestType::UsherSign { sigs, .. } => {
                if !sigs.iter().any(|s| matches!(s.t, RhexSignatureType::Author)) {
                    bail!("UsherSign rejected: missing Author signature");
                }
                Ok(())
            }
            ChatterRequestType::QuorumSign { sigs, .. } => {
                let has_author = sigs.iter().any(|s| matches!(s.t, RhexSignatureType::Author));
                let has_usher = sigs.iter().any(|s| matches!(s.t, RhexSignatureType::Usher));
                if !has_author || !has_usher {
                    bail!("QuorumSign rejected: requires both Author and Usher signatures");
                }
                Ok(())
            }
            ChatterRequestType::ObserverSign(_) => Ok(()),
            ChatterRequestType::Submit(rhex) => {
                if !rhex.sigs.iter().any(|s| matches!(s.t, RhexSignatureType::Author)) {
                    bail!("Submit rejected: missing Author signature");
                }
                Ok(())
            }
        }
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use rhex::signature::{AgileKey, RhexSigAlgo};

    fn dummy_sig(t: RhexSignatureType) -> RhexSignature {
        RhexSignature {
            t,
            pk: AgileKey {
                algo: RhexSigAlgo::Falcon512,
                key_bytes: vec![1u8; 10],
            },
            sig: vec![2u8; 64],
        }
    }

    #[test]
    fn chatter_stage_order_blocks_skipping_steps() {
        let req = ChatterRequestType::UsherSign {
            intent: RhexIntent::new(),
            sigs: vec![],
        };
        assert!(req.validate_stage_order().is_err());

        let req_q_no_usher = ChatterRequestType::QuorumSign {
            intent: RhexIntent::new(),
            context: RhexContext { at: 1, s: None },
            sigs: vec![dummy_sig(RhexSignatureType::Author)],
        };
        assert!(req_q_no_usher.validate_stage_order().is_err());

        let req_q_ok = ChatterRequestType::QuorumSign {
            intent: RhexIntent::new(),
            context: RhexContext { at: 1, s: None },
            sigs: vec![
                dummy_sig(RhexSignatureType::Author),
                dummy_sig(RhexSignatureType::Usher),
            ],
        };
        assert!(req_q_ok.validate_stage_order().is_ok());
    }
}
