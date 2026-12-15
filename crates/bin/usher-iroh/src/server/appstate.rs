use std::{collections::HashMap, sync::Arc};
use tokio::sync::RwLock;

use lattice::iam::IAm;
use key::enclave::Enclave;
use lattice::{Lattice, usher::UsherMap};
use transform::registry::TransformRegistry;

use lattice::blobstore::BlobStore;
use crate::{access::KeyAccessList, gossip::{GossipService, blob_sync::BlobSyncQueue, rate_limit::ScopeRateLimiter}, storage::StorageRuntime, swarm::SwarmRegistry};

pub type DelayTracker = Arc<RwLock<HashMap<(String, [u8; 10], String), u64>>>;

#[derive(Clone)]
pub struct AppState {
    pub lattice: Arc<RwLock<Lattice>>,
    pub trans_registry: Arc<RwLock<TransformRegistry>>,
    pub iam: Arc<RwLock<IAm>>,
    pub enclave: Arc<RwLock<Enclave>>,
    pub usher_map: Arc<RwLock<UsherMap>>,
    pub gossip: GossipService,
    pub storage: StorageRuntime,
    pub swarm: SwarmRegistry,
    pub delay_tracker: DelayTracker,
    pub blob_store: Arc<RwLock<BlobStore>>,
    pub blob_sync: BlobSyncQueue,
    pub access_list: Arc<RwLock<KeyAccessList>>,
    pub scope_rate_limiter: Arc<RwLock<ScopeRateLimiter>>,
}
