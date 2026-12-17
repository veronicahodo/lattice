use std::fmt::{self};

use anyhow::Result;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};

use crate::{Rhex, signature::RhexSigAlgo};

impl Rhex {
    /// Validates that a scope name is safe (empty for root, or lowercase `[a-z0-9.-]`,
    /// no `_`, no `..`, no leading/trailing `.`, no path separators, max 255 bytes).
    pub fn is_valid_scope_name(scope: &str) -> bool {
        if scope.is_empty() {
            return true;
        }
        if scope.len() > 255 {
            return false;
        }
        scope.split('.').all(|seg| {
            !seg.is_empty()
                && !seg.starts_with('-')
                && !seg.ends_with('-')
                && seg
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
    }

    /// Validates that an alias label obeys scope naming practices:
    /// non-empty, max 255 bytes, starts with `[a-z0-9]`, no `_`, no `..`, no trailing `.`,
    /// and only `[a-z0-9.-]`.
    pub fn is_valid_alias_label(label: &str) -> bool {
        let clean = label.strip_prefix('@').unwrap_or(label);
        if clean.is_empty()
            || clean.len() > 255
            || clean.ends_with('.')
            || clean.contains("..")
        {
            return false;
        }
        let bytes = clean.as_bytes();
        if !(bytes[0].is_ascii_lowercase() || bytes[0].is_ascii_digit()) {
            return false;
        }
        bytes
            .iter()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'.' || *b == b'-')
    }

    /// Validates that a record type (`rt`) only uses `[a-zA-Z0-9:.-]` (no `_`, max 128 bytes).
    pub fn is_valid_rt(rt: &str) -> bool {
        !rt.is_empty()
            && rt.len() <= 128
            && rt
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b':' || b == b'-' || b == b'.')
    }

    /// # check_curr_hash
    /// Checks if the Rhex's proposed `curr` matches the calculated
    /// final hash of the object
    ///
    pub fn check_curr_hash(&self) -> Result<CheckStatus> {
        let Some(presented) = self.curr else {
            return Ok(CheckStatus::CurrentHashNotSet);
        };
        if self.context.is_none() {
            return Ok(CheckStatus::CurrentHashNotSet);
        }
        let calc_curr = self.calc_curr();
        if calc_curr != presented {
            return Ok(CheckStatus::CurrentHashMismatch {
                presented,
                calculated: calc_curr,
            });
        }
        Ok(CheckStatus::Success)
    }

    /// # check_data_size
    /// Very basically checks to see if the CBOR data size is over 1k
    ///
    pub fn check_data_size(&self) -> Result<CheckStatus> {
        let size = self.data_size();
        if size > Rhex::MAX_DATA {
            return Ok(CheckStatus::DataBloated(size));
        }
        Ok(CheckStatus::Success)
    }

    /// # check_schema
    /// Validates `intent.schema` URI formatting and ensures non-empty payloads
    /// are well-formed for schema-tagged records.
    pub fn check_schema(&self) -> Result<CheckStatus> {
        let Some(ref schema) = self.intent.schema else {
            return Ok(CheckStatus::Success);
        };
        if schema.is_empty()
            || schema.len() > 512
            || schema.chars().any(|c| c.is_whitespace() || c.is_control())
            || (!schema.starts_with("lattice://")
                && !schema.starts_with("https://")
                && !schema.starts_with("http://"))
        {
            return Ok(CheckStatus::SchemaFailed(format!(
                "Invalid schema URI: {schema}"
            )));
        }
        if self.data.is_empty() {
            return Ok(CheckStatus::Success);
        }
        match crate::data::RhexData::from_slice(&self.data) {
            Ok(crate::data::RhexData::Json(ref b)) => {
                if serde_json::from_slice::<serde_json::Value>(b).is_err() {
                    return Ok(CheckStatus::SchemaFailed(
                        "Schema-tagged Json payload is not valid JSON".to_string(),
                    ));
                }
                Ok(CheckStatus::Success)
            }
            Ok(crate::data::RhexData::Mixed { ref meta, .. }) => {
                if serde_json::from_slice::<serde_json::Value>(meta).is_err() {
                    return Ok(CheckStatus::SchemaFailed(
                        "Schema-tagged Mixed metadata is not valid JSON".to_string(),
                    ));
                }
                Ok(CheckStatus::Success)
            }
            Ok(crate::data::RhexData::Binary(ref b)) => {
                if !b.is_empty()
                    && cbor2::from_slice::<cbor2::Value>(b).is_err()
                    && serde_json::from_slice::<serde_json::Value>(b).is_err()
                {
                    return Ok(CheckStatus::SchemaFailed(
                        "Schema-tagged Binary payload is neither valid CBOR nor JSON".to_string(),
                    ));
                }
                Ok(CheckStatus::Success)
            }
            Ok(_) => Ok(CheckStatus::Success),
            Err(status) => Ok(status),
        }
    }

    /// # check_sig
    /// Checks a singular signature by position in rhex.sigs
    ///
    pub fn check_sig(&self, pos: usize) -> Result<CheckStatus> {
        if pos >= self.sigs.len() || self.sigs.len() > 64 {
            return Ok(CheckStatus::SignatureInvalid(pos.min(255) as u8));
        }
        let sig_status = match self.sigs[pos].pk.algo {
            RhexSigAlgo::Falcon512 => self.validate_sig(pos)?,
        };
        if !sig_status {
            return Ok(CheckStatus::SignatureInvalid(pos.min(255) as u8));
        }
        Ok(CheckStatus::Success)
    }

    pub fn check_data_hash(&self) -> Result<CheckStatus> {
        if self.data.is_empty() {
            return match self.intent.data_hash {
                None => Ok(CheckStatus::Success),
                Some(_) => Ok(CheckStatus::DataIncorrectType {
                    submitted: "empty data".to_string(),
                    expected: "matching intent.data_hash".to_string(),
                }),
            };
        }
        match crate::data::RhexData::from_slice(&self.data) {
            Ok(rd) => {
                if Some(rd.get_data_hash()) == self.intent.data_hash {
                    Ok(CheckStatus::Success)
                } else {
                    Ok(CheckStatus::DataIncorrectType {
                        submitted: "data_hash mismatch".to_string(),
                        expected: "matching intent.data_hash".to_string(),
                    })
                }
            }
            Err(status) => Ok(status),
        }
    }

    /// # check_total_size
    /// Checks the completed total size of the Rhex and errors if it's
    /// over 4k
    ///
    pub fn check_total_size(&self) -> Result<CheckStatus> {
        let bin = cbor2::to_canonical_vec(&self)?;
        if bin.len() > Rhex::MAX_OVERALL {
            return Ok(CheckStatus::RhexBloated(bin.len()));
        }
        Ok(CheckStatus::Success)
    }
}

/// # CheckStatus
/// This is all the possible outcomes of the "check" functions
///
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum CheckStatus {
    // **** GENERIC ****
    Success,
    Unsupported,
    Unknown,

    // **** INTENT RELATED ****
    PrevHashMismatch {
        presented: Option<[u8; 32]>,
        expected: Option<[u8; 32]>,
    },
    NotThisScope {
        presented: String,
        expected: String,
    },
    NotUsherForThisScope,
    ScopeRevoked,
    NonceReused,
    AccessDenied,
    InvalidUsher,
    NotMe,
    RtNotAllowed,
    InvalidScope(String),
    InvalidRt(String),
    DataBloated(usize),
    InteractionAborted {
        transform: String,
        exitcode: usize,
    },
    SchemaFailed(String),
    SchemaNotFound(String),

    // **** DATA RELATED ****
    DataIncorrectType {
        submitted: String,
        expected: String,
    },
    DataFailedCborDecode,

    // **** CONTEXT RELATED ****
    SpacialDataIncorrect(String),
    TimeReversal {
        presented: u64,
        prev: u64,
    },

    // **** SIGNATURE RELATED ****
    SignatureInvalid(u8),
    QuorumCountUnder {
        provided: usize,
        k: usize,
    },
    ObserverCountUnder {
        provided: usize,
        o: usize,
    },
    SignatureNotInWindow(u8),
    DelayNotMet {
        earliest: u64,
        presented: u64,
    },

    // **** FINAL RELATED ****
    CurrentHashMismatch {
        presented: [u8; 32],
        calculated: [u8; 32],
    },
    CurrentHashNotSet,
    RhexBloated(usize),

    // **** ALIAS / QUERY RELATED ****
    AliasNotResolved(String),
    InvalidAliasTarget(String),
    QueryFailed(String),
}

impl fmt::Display for CheckStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CheckStatus::AccessDenied => write!(f, "Access Denied"),
            CheckStatus::CurrentHashMismatch {
                presented,
                calculated,
            } => write!(
                f,
                "Current Hash Mismatch. Presented {}, calculated {}",
                URL_SAFE_NO_PAD.encode(presented),
                URL_SAFE_NO_PAD.encode(calculated),
            ),
            CheckStatus::CurrentHashNotSet => write!(f, "Current Hash not set"),
            CheckStatus::DelayNotMet { earliest, presented } => write!(
                f,
                "Submission delay not met. Earliest {}, presented {}",
                earliest, presented
            ),
            CheckStatus::DataBloated(size) => write!(f, "Data field bloated, size is {}", size),
            CheckStatus::DataFailedCborDecode => write!(f, "Data failed CBOR to RhexData"),
            CheckStatus::DataIncorrectType {
                submitted,
                expected,
            } => write!(
                f,
                "Data is incorrect type. Expected {}, received {}",
                expected, submitted
            ),
            CheckStatus::InteractionAborted {
                transform,
                exitcode,
            } => write!(
                f,
                "Interaction Aborted by {}, with exit code {}",
                transform, exitcode
            ),
            CheckStatus::InvalidUsher => write!(f, "Invalid usher"),
            CheckStatus::NonceReused => write!(f, "Nonce reused"),
            CheckStatus::NotMe => write!(f, "Not me"),
            CheckStatus::NotThisScope {
                presented,
                expected,
            } => write!(
                f,
                "Not this scope. Presented {}, expected {}",
                presented, expected,
            ),
            CheckStatus::NotUsherForThisScope => write!(f, "Not the usher for this scope"),
            CheckStatus::ScopeRevoked => write!(f, "Scope has been revoked"),
            CheckStatus::ObserverCountUnder { provided, o } => write!(
                f,
                "Observer count under `o`. Provided {}, and o is {}",
                provided, o
            ),
            CheckStatus::PrevHashMismatch {
                presented,
                expected,
            } => {
                let p = match presented {
                    Some(hash) => URL_SAFE_NO_PAD.encode(hash),
                    None => "None".to_string(),
                };
                let e = match expected {
                    Some(hash) => URL_SAFE_NO_PAD.encode(hash),
                    None => "None".to_string(),
                };
                write!(f, "Previous Hash Mismatch. Presented {}, expected {}", p, e)
            }
            CheckStatus::QuorumCountUnder { provided, k } => write!(
                f,
                "Quorum count under `k`. Provided {}, and k is {}",
                provided, k
            ),
            CheckStatus::RhexBloated(size) => write!(f, "R⬢ is bloated. Total size is {}", size),
            CheckStatus::RtNotAllowed => write!(f, "R⬢ type not allowed by policy"),
            CheckStatus::InvalidScope(s) => write!(f, "Invalid scope name: {}", s),
            CheckStatus::InvalidRt(rt) => write!(f, "Invalid record type: {}", rt),
            CheckStatus::SchemaFailed(reason) => write!(f, "Schema failed because: {}", reason),
            CheckStatus::SchemaNotFound(schema) => write!(f, "Schema not found ({})", schema),
            CheckStatus::SignatureInvalid(pos) => {
                write!(f, "Signature in position {} is invalid", pos)
            }
            CheckStatus::SignatureNotInWindow(pos) => {
                write!(f, "Signature in position {} is outside the window", pos)
            }
            CheckStatus::SpacialDataIncorrect(reason) => {
                write!(f, "Spacial is incorrect according to: {}", reason)
            }
            CheckStatus::Success => write!(f, "SUCCESS!"),
            CheckStatus::TimeReversal { presented, prev } => write!(
                f,
                "Time reversal is beyond acceptable. Presented {}, previous {}",
                presented, prev
            ),
            CheckStatus::AliasNotResolved(msg) => write!(f, "{}", msg),
            CheckStatus::InvalidAliasTarget(msg) => write!(f, "Invalid alias target: {}", msg),
            CheckStatus::QueryFailed(msg) => write!(f, "Query failed: {}", msg),
            CheckStatus::Unknown => write!(f, "Unknown error"),
            CheckStatus::Unsupported => write!(f, "Unsupported action"),
        }
    }
}

pub trait ProcessChecks {
    /// Appends all statuses to `output` and returns `Err(errors)`
    /// if any errors were present, enabling the `?` operator.
    fn check_and_push_into(self, output: &mut Vec<CheckStatus>) -> Result<(), Vec<CheckStatus>>;
}

impl<I: IntoIterator<Item = CheckStatus>> ProcessChecks for I {
    fn check_and_push_into(self, output: &mut Vec<CheckStatus>) -> Result<(), Vec<CheckStatus>> {
        let mut errors = Vec::new();

        for status in self {
            if status != CheckStatus::Success {
                errors.push(status.clone());
            }
            output.push(status);
        }

        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        data::RhexData,
        signature::{AgileKey, RhexSigAlgo, RhexSignature, RhexSignatureType},
    };

    #[test]
    fn rejects_mismatched_data_hash() {
        let mut r = Rhex::new();
        let d1 = RhexData::Json(b"{}".to_vec());
        let d2 = RhexData::Json(b"{\"evil\":true}".to_vec());
        r.intent.data_hash = Some(d1.get_data_hash());
        r.data = d2.to_vec().unwrap();
        assert_ne!(r.check_data_hash().unwrap(), CheckStatus::Success);
    }

    #[test]
    fn scope_name_rejects_leading_trailing_hyphens_and_underscores() {
        assert!(Rhex::is_valid_scope_name(""));
        assert!(Rhex::is_valid_scope_name("motor.h0d0-wq7v-s2ss-9at7"));
        assert!(Rhex::is_valid_scope_name("swarm.0123abcd"));
        assert!(!Rhex::is_valid_scope_name("-root-"));
        assert!(!Rhex::is_valid_scope_name("-abc"));
        assert!(!Rhex::is_valid_scope_name("abc-"));
        assert!(!Rhex::is_valid_scope_name("a.-b"));
        assert!(!Rhex::is_valid_scope_name("a.b-"));
        assert!(!Rhex::is_valid_scope_name(".a"));
        assert!(!Rhex::is_valid_scope_name("a."));
        assert!(!Rhex::is_valid_scope_name("a..b"));
        assert!(!Rhex::is_valid_scope_name("swarm.luot1nq_"));
    }

    #[test]
    fn rejects_oversized_data_and_malformed_agile_key() {
        let mut r = Rhex::new();
        r.data = vec![0u8; Rhex::MAX_DATA + 1];
        assert!(matches!(r.check_data_size().unwrap(), CheckStatus::DataBloated(_)));

        let bad_sig = RhexSignature {
            pk: AgileKey {
                algo: RhexSigAlgo::Falcon512,
                key_bytes: vec![1, 2, 3], // not 32 bytes
            },
            sig: vec![0u8; 64],
            t: RhexSignatureType::Author,
        };
        assert_eq!(bad_sig.validate(&[0u8; 32]).unwrap(), false);
    }

    #[test]
    fn falcon512_sigil_and_inline_roundtrip() {
        use pqcrypto_falcon::falcon512;
        use pqcrypto_traits::sign::{DetachedSignature as _, PublicKey as _};

        let (pk, sk) = falcon512::keypair();
        let msg = [42u8; 32];
        let sig = falcon512::detached_sign(&msg, &sk);

        let inline = RhexSignature::from_agile_inline(
            true,
            pk.as_bytes().to_vec(),
            sig.as_bytes().to_vec(),
            RhexSignatureType::Author,
        );
        assert!(inline.validate(&msg).unwrap());

        let sigil = RhexSignature::from_agile_sigil(
            true,
            pk.as_bytes(),
            sig.as_bytes().to_vec(),
            RhexSignatureType::Author,
        );
        assert_eq!(sigil.pk.key_bytes.len(), 10);
        assert!(!sigil.validate(&msg).unwrap());
        assert!(sigil.validate_with_pq_bytes(&msg, pk.as_bytes()).unwrap());
    }
}
