use anyhow::Result;

use crate::{
    Rhex,
    signature::{RhexSigAlgo, RhexSignature},
};

impl Rhex {
    /// # validate_sig
    /// Checks a single signature against its expected hash
    ///
    pub fn validate_sig(&self, pos: usize) -> Result<bool> {
        match self.sigs[pos].pk.algo {
            RhexSigAlgo::Ed25519 | RhexSigAlgo::Falcon512 => {
                self.validate_ed25519(self.sigs[pos].clone())
            }
        }
    }

    pub fn data_size(&self) -> usize {
        self.data.len()
    }

    pub fn validate_ed25519(&self, sig: RhexSignature) -> Result<bool> {
        let hash = self.get_hash(sig.t);
        sig.validate(&hash)
    }
}
