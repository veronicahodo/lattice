use anyhow::Result;
use iroh_blobs::Hash;
use serde::{Deserialize, Serialize};
/*
    Structure: Rhex

    This is the heart of the whole lattice. This is what each record
    is composed of.

    magic: unique "version" number of the record. We've made a few
        revisions over time, and this is the current implementation.
        As no ushers for earlier versions were completed this is
        techically the first implemented version @ ver 2
    intent: This is what the author signs over and submits to the
        indicated usher. See intent.rs for more details.
    context: Applied by the receiving usher and used as the telemetry
        metric used in quorum. See context.rs for more details.
    sigs: An ordered array of RhexSignature. Author = 0, usher = 1,
        quorum and observers = 2..n
    curr: The final current hash after the author has assembled the
        quorum responses and seals it for final approval to the usher.
*/
use crate::{
    context::RhexContext,
    intent::RhexIntent,
    iroh::IrohRhex,
    signature::{RhexSignature, RhexSignatureType},
};

pub mod build;
pub mod chain;
pub mod check;
pub mod context;
pub mod data;
pub mod intent;
pub mod iroh;
pub mod print;
pub mod respond;
pub mod rt_structs;
pub mod signature;
pub mod validate;
pub mod web;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Rhex {
    pub magic: [u8; 6],
    pub intent: RhexIntent,
    #[serde(with = "serde_bytes")]
    pub data: Vec<u8>,
    pub context: Option<RhexContext>,
    pub sigs: Vec<RhexSignature>,
    pub curr: Option<[u8; 32]>,
}

impl Rhex {
    pub const MAGIC: [u8; 6] = *b"RHEX\x00\x03";
    pub const MAX_DATA: usize = 2_048;
    pub const MAX_OVERALL: usize = 10_240;

    pub fn new() -> Self {
        Self {
            magic: Rhex::MAGIC,
            intent: RhexIntent::new(),
            data: vec![],
            context: None,
            sigs: Vec::new(),
            curr: None,
        }
    }

    /// Blind 32-byte digest of `(author_sigs || usher_sigs)` sent to Quorum / Observer nodes
    /// without revealing record content or scope policy.
    pub fn observer_digest(&self) -> [u8; 32] {
        let mut hasher = blake3::Hasher::new();
        let author_hash = self.get_sig_group_hash(&RhexSignatureType::Author);
        let usher_hash = self.get_sig_group_hash(&RhexSignatureType::Usher);
        hasher.update(b"RHEX_OBSERVED_SIG_0");
        hasher.update(&author_hash);
        hasher.update(&usher_hash);
        hasher.finalize().into()
    }

    /// Time-bound digest signed by a blind-hash Micromark Observer:
    /// `BLAKE3("RHEX_OBSERVER_TIME_0" || blind_digest || time_micromarks_le)`.
    pub fn observer_time_hash(blind_digest: &[u8; 32], time_micromarks: u64) -> [u8; 32] {
        let mut hasher = blake3::Hasher::new();
        hasher.update(b"RHEX_OBSERVER_TIME_0");
        hasher.update(blind_digest);
        hasher.update(&time_micromarks.to_le_bytes());
        hasher.finalize().into()
    }

    pub fn get_hash(&self, sig_type: RhexSignatureType) -> [u8; 32] {
        match sig_type {
            RhexSignatureType::Author => self.intent.get_sig_hash(),
            RhexSignatureType::Usher => {
                let mut hasher = blake3::Hasher::new();
                let author_hash = self.get_sig_group_hash(&RhexSignatureType::Author);

                hasher.update(b"RHEX_USHER_SIG_0");
                hasher.update(&author_hash);
                let ctx_hash = self.context.as_ref().map(|c| c.get_hash()).unwrap_or([0u8; 32]);
                hasher.update(&ctx_hash);
                hasher.finalize().into()
            }
            RhexSignatureType::Quorum(_) => self.observer_digest(),
            RhexSignatureType::Observer(time_micromarks) => {
                Self::observer_time_hash(&self.observer_digest(), time_micromarks)
            }
            RhexSignatureType::Other => [0u8; 32],
        }
    }

    /// Sorts signatures by ranking (signing order, really), first by
    /// key type and then by key bytes itself.
    pub fn sort_sigs(&mut self) {
        self.sigs.sort_by(|a, b| {
            a.t.sort_rank()
                .cmp(&b.t.sort_rank())
                .then_with(|| a.pk.key_bytes.cmp(&b.pk.key_bytes))
        });
    }

    pub fn to_sorted(input: &Vec<RhexSignature>) -> Vec<RhexSignature> {
        let mut sigs = input.clone();
        sigs.sort_by(|a, b| {
            a.t.sort_rank()
                .cmp(&b.t.sort_rank())
                .then_with(|| a.pk.key_bytes.cmp(&b.pk.key_bytes))
        });
        sigs
    }

    pub fn get_sig_group_hash(&self, sig_type: &RhexSignatureType) -> [u8; 32] {
        let group = self.clone().get_sigs(sig_type).unwrap_or(vec![]);
        let mut hasher = blake3::Hasher::new();
        for g in group {
            hasher.update(&g.sig);
        }
        hasher.finalize().into()
    }

    pub fn to_vec(&self) -> Vec<u8> {
        let bin = cbor2::to_canonical_vec(&self);
        bin.unwrap()
    }

    pub fn from_vec(data: &[u8]) -> Self {
        let restored_rhex: Rhex = cbor2::from_slice(&data).unwrap();
        restored_rhex
    }

    /// Calculates the current hash of the record
    /// H(label | intent | context | sigs)
    pub fn calc_curr(&self) -> [u8; 32] {
        let Ok(iroh) = self.to_iroh() else {
            return [0u8; 32];
        };
        let Ok(bytes) = iroh.to_vec() else {
            return [0u8; 32];
        };
        blake3::hash(&bytes).into()
    }

    pub fn calc_iroh_final(&self) -> Result<Hash> {
        let mut hasher = blake3::Hasher::new();
        let rhex_iroh = self.to_iroh()?;
        hasher.update(&rhex_iroh.to_vec()?);
        let final_hash = hasher.finalize().into();
        Ok(Hash::from_bytes(final_hash))
    }

    pub fn to_iroh(&self) -> Result<IrohRhex> {
        let sigs = Self::to_sorted(&self.sigs);
        let context = match &self.context {
            None => RhexContext { at: 0, s: None },
            Some(ctx) => ctx.clone(),
        };
        Ok(IrohRhex {
            intent: self.intent.clone(),
            context,
            sigs,
        })
    }

    pub fn single_disk_get(path: &str) -> Self {
        let data = std::fs::read(path).unwrap();
        Self::from_vec(&data)
    }

    pub fn single_disk_put(&self, path: &str) -> Result<()> {
        let tmp = format!("{path}.tmp");
        std::fs::write(&tmp, &self.to_vec())?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    }

    pub fn validate_curr(&self) -> bool {
        let Some(expected) = self.curr else {
            return false;
        };
        self.calc_curr() == expected
    }

    pub fn validate(&self) -> Result<bool> {
        let mut valid = true;
        for sig in &self.sigs {
            let sig_ok = sig.validate(&self.get_hash(sig.t))?;
            valid = valid && sig_ok;
        }
        valid = valid && self.validate_curr();
        Ok(valid)
    }
}
