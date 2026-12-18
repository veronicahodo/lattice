use std::collections::HashSet;

use anyhow::Result;
use iroh::{PublicKey, SecretKey, Signature};
use iroh_gossip::TopicId;
use serde::{Deserialize, Serialize};

/// Lightweight signed head announcement broadcast over `iroh-gossip`.
/// Peers verify `sig` against `usher` and check scope usher authorization
/// before touching rate limiters or pulling missing `Rhex` records via `query:rhex`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HeadAnnouncement {
    pub scope: String,
    pub curr_hash: [u8; 32],
    pub prev_hash: Option<[u8; 32]>,
    pub at: u64,
    pub usher: PublicKey,
    #[serde(default)]
    pub sig: Vec<u8>,
}

impl HeadAnnouncement {
    pub fn to_vec(&self) -> Result<Vec<u8>> {
        Ok(cbor2::to_canonical_vec(self)?)
    }

    pub fn from_slice(slice: &[u8]) -> Result<Self> {
        Ok(cbor2::from_slice(slice)?)
    }

    /// Canonical domain-separated bytes signed by the announcing usher's iroh key.
    pub fn signing_bytes(&self, genesis_hash: Option<[u8; 32]>) -> Vec<u8> {
        let mut h = blake3::Hasher::new();
        h.update(b"lattice-head-announcement-v1");
        match genesis_hash {
            Some(gh) => {
                h.update(&[1]);
                h.update(&gh);
            }
            None => {
                h.update(&[0]);
            }
        }
        let scope_bytes = self.scope.as_bytes();
        h.update(&(scope_bytes.len() as u32).to_be_bytes());
        h.update(scope_bytes);
        h.update(&self.curr_hash);
        match self.prev_hash {
            Some(ph) => {
                h.update(&[1]);
                h.update(&ph);
            }
            None => {
                h.update(&[0]);
            }
        }
        h.update(&self.at.to_be_bytes());
        h.update(self.usher.as_bytes());
        h.finalize().as_bytes().to_vec()
    }

    pub fn sign(&mut self, secret: &SecretKey, genesis_hash: Option<[u8; 32]>) {
        let msg = self.signing_bytes(genesis_hash);
        let sig = secret.sign(&msg);
        self.sig = sig.to_bytes().to_vec();
    }

    pub fn verify(&self, genesis_hash: Option<[u8; 32]>) -> bool {
        let Ok(arr): std::result::Result<[u8; 64], _> = self.sig.as_slice().try_into() else {
            return false;
        };
        let sig = Signature::from_bytes(&arr);
        let msg = self.signing_bytes(genesis_hash);
        self.usher.verify(&msg, &sig).is_ok()
    }
}

/// Deterministic `TopicId` namespaced by the lattice's immutable root `genesis_hash`
/// so unrelated lattices never collide on the same gossip topic (even for root `""`).
pub fn topic_id_for_scope(genesis_hash: Option<[u8; 32]>, scope: &str) -> TopicId {
    let prefix = match genesis_hash {
        Some(gh) => format!("lattice:{}:scope:{scope}", hex::encode(gh)),
        None => format!("lattice-scope:{scope}"),
    };
    let hash = blake3::hash(prefix.as_bytes());
    TopicId::from_bytes(*hash.as_bytes())
}

/// Tracks in-flight head syncs to avoid duplicate `query:rhex` fetches
/// when multiple gossip peers relay the same announcement.
#[derive(Default)]
pub struct SyncState {
    in_flight: HashSet<(String, [u8; 32])>,
}

impl SyncState {
    pub fn try_begin(&mut self, scope: &str, curr_hash: [u8; 32]) -> bool {
        self.in_flight.insert((scope.to_string(), curr_hash))
    }

    pub fn finish(&mut self, scope: &str, curr_hash: [u8; 32]) {
        self.in_flight.remove(&(scope.to_string(), curr_hash));
    }
}
