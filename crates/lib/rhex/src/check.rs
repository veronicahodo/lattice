use std::fmt::{self};

use anyhow::Result;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};

use crate::{Rhex, signature::RhexSigAlgo::Ed25519};

impl Rhex {
    /// # check_curr_hash
    /// Checks if the Rhex's proposed `curr` matches the calculated
    /// final hash of the object
    ///
    pub fn check_curr_hash(&self) -> Result<CheckStatus> {
        let calc_curr = self.calc_curr();
        if self.curr.is_none() || (calc_curr != self.curr.unwrap()) {
            return Ok(CheckStatus::CurrentHashMismatch {
                presented: self.curr.unwrap(),
                calculated: calc_curr,
            });
        };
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
    /// This is supposed to check the `intent.schema` and validate
    /// against it. It currently does none of this lol.
    ///
    pub fn check_schema(&self) -> Result<CheckStatus> {
        // TODO: actually do this? lol
        Ok(CheckStatus::Success)
    }

    /// # check_sig
    /// Checks a singular signature by position in rhex.sigs
    ///
    pub fn check_sig(&self, pos: usize) -> Result<CheckStatus> {
        let sig_status = match self.sigs[pos].pk.algo {
            Ed25519 => self.validate_sig(pos)?,
        };
        if sig_status == false {
            return Ok(CheckStatus::SignatureInvalid(pos.try_into().unwrap()));
        }
        Ok(CheckStatus::Success)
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
    NonceReused,
    AccessDenied,
    InvalidUsher,
    NotMe,
    RtNotAllowed,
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

    // **** FINAL RELATED ****
    CurrentHashMismatch {
        presented: [u8; 32],
        calculated: [u8; 32],
    },
    CurrentHashNotSet,
    RhexBloated(usize),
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
