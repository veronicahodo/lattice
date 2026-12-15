use anyhow::Result;

use crate::{
    Rhex,
    signature::{RhexSigAlgo, RhexSignature},
};

impl Rhex {
    /// Checks a single Falcon-512 signature against its expected hash.
    pub fn validate_sig(&self, pos: usize) -> Result<bool> {
        match self.sigs[pos].pk.algo {
            RhexSigAlgo::Falcon512 => self.validate_falcon(self.sigs[pos].clone()),
        }
    }

    pub fn data_size(&self) -> usize {
        self.data.len()
    }

    pub fn validate_falcon(&self, sig: RhexSignature) -> Result<bool> {
        let hash = self.get_hash(sig.t);
        sig.validate(&hash)
    }
}
