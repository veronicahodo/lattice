use std::collections::HashSet;

use anyhow::Result;
use iroh::PublicKey;
use iroh_gossip::TopicId;
use serde::{Deserialize, Serialize};

/// Lightweight head announcement broadcast over `iroh-gossip`.
/// Peers compare `curr_hash` against their local scope head and pull
/// missing `Rhex` records via `query:rhex` only when behind.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HeadAnnouncement {
    pub scope: String,
    pub curr_hash: [u8; 32],
    pub prev_hash: Option<[u8; 32]>,
    pub at: u64,
    pub usher: PublicKey,
}

impl HeadAnnouncement {
    pub fn to_vec(&self) -> Result<Vec<u8>> {
        Ok(cbor2::to_canonical_vec(self)?)
    }

    pub fn from_slice(slice: &[u8]) -> Result<Self> {
        Ok(cbor2::from_slice(slice)?)
    }
}

/// Deterministic `TopicId` per scope name.
pub fn topic_id_for_scope(scope: &str) -> TopicId {
    let hash = blake3::hash(format!("lattice-scope:{scope}").as_bytes());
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
