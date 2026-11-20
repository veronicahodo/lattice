//! `usher-iroh/src/gossip/mod.rs`
//!
//! Scope-scoped epidemic broadcast using `iroh-gossip` (HyParView + PlumTree)
//! paired with Iroh's `Router` so `rhex-exchange/v1` and `iroh-gossip` share
//! the same `iroh::Endpoint`.
//!
//! Add to `Cargo.toml`:
//! ```toml
//! iroh-gossip = "0.102"
//! futures-lite = "2"
//! ```

use std::{collections::HashMap, sync::Arc};

use anyhow::Result;
use comms::chatter::{ChatterRequest, ChatterRequestType, ChatterResponseType};
use futures_lite::StreamExt;
use iroh::{Endpoint, PublicKey};
use iroh_gossip::{Event, Gossip, GossipReceiver, GossipSender, TopicId};
use lattice::{
    Rhex,
    rhex::{
        check::CheckStatus,
        data::RhexData,
        intent::RhexIntent,
        signature::{AgileKey, RhexSigAlgo, RhexSignature, RhexSignatureType},
    },
};
use serde::{Deserialize, Serialize};
use tokio::sync::RwLock;

use crate::{append::store::append_disk, config::UsherIrohConfig, server::appstate::AppState};

/// Lightweight announcement broadcast over gossip; peers pull full `Rhex` bodies
/// via `request:rhex` only if they don't already have `curr_hash`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GossipAnnouncement {
    pub scope: String,
    pub curr_hash: [u8; 32],
    pub prev_hash: Option<[u8; 32]>,
    pub at: u64,
}

/// Deterministic `TopicId` per scope name.
pub fn topic_id_for_scope(scope: &str) -> TopicId {
    let hash = blake3::hash(format!("lattice-scope:{scope}").as_bytes());
    TopicId::from_bytes(*hash.as_bytes())
}

#[derive(Clone)]
pub struct GossipService {
    pub gossip: Gossip,
    senders: Arc<RwLock<HashMap<String, GossipSender>>>,
}

impl GossipService {
    /// Spawns the `iroh-gossip` actor bound to your existing `Endpoint`.
    /// Register `gossip.gossip.clone()` on `iroh::protocol::Router::builder(endpoint)`
    /// alongside your `rhex-exchange/v1` protocol handler.
    pub fn spawn(endpoint: Endpoint) -> Self {
        let gossip = Gossip::builder().spawn(endpoint);
        Self {
            gossip,
            senders: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    /// Joins the gossip swarm for `scope` with `bootstrap_peers` and spawns a
    /// background task that processes incoming announcements.
    pub async fn join_scope(
        &self,
        scope: String,
        bootstrap_peers: Vec<PublicKey>,
        appstate: AppState,
        config: Arc<UsherIrohConfig>,
    ) -> Result<()> {
        let topic_id = topic_id_for_scope(&scope);
        let topic = self.gossip.subscribe(topic_id, bootstrap_peers).await?;
        let (sender, receiver) = topic.split();

        self.senders.write().await.insert(scope.clone(), sender);

        tokio::spawn(async move {
            if let Err(e) = run_scope_gossip_loop(scope, receiver, appstate, config).await {
                eprintln!("Gossip loop exited with error: {e}");
            }
        });

        Ok(())
    }

    /// Broadcasts a newly appended `Rhex` announcement to peers in `scope`.
    pub async fn announce(&self, rhex: &Rhex) -> Result<()> {
        let Some(curr_hash) = rhex.curr else {
            return Ok(());
        };
        let announcement = GossipAnnouncement {
            scope: rhex.intent.scope.clone(),
            curr_hash,
            prev_hash: rhex.intent.prev,
            at: rhex.context.as_ref().map(|c| c.at).unwrap_or(0),
        };
        let bytes = cbor2::to_canonical_vec(&announcement)?;

        let guard = self.senders.read().await;
        if let Some(sender) = guard.get(&rhex.intent.scope) {
            sender.broadcast(bytes.into()).await?;
        }
        Ok(())
    }
}

async fn run_scope_gossip_loop(
    scope: String,
    mut receiver: GossipReceiver,
    appstate: AppState,
    config: Arc<UsherIrohConfig>,
) -> Result<()> {
    while let Some(event) = receiver.try_next().await? {
        let Event::Received(msg) = event else {
            continue;
        };

        let Ok(ann) = cbor2::from_slice::<GossipAnnouncement>(&msg.content) else {
            continue;
        };
        if ann.scope != scope {
            continue;
        }

        // 1. Check if we already have `ann.curr_hash` (or if our head already matches).
        let already_known = {
            let lattice = appstate.lattice.read().await;
            lattice
                .scopes
                .get(&scope)
                .and_then(|s| s.head)
                .is_some_and(|h| h == ann.curr_hash)
        };
        if already_known {
            continue;
        }

        // 2. Fetch the missing R⬢ (and any missing ancestors) from the announcing peer.
        if let Err(e) =
            fetch_and_apply_from_peer(&ann, msg.delivered_from, &appstate, &config).await
        {
            eprintln!("Failed to sync R⬢ from peer {}: {e}", msg.delivered_from);
        }
    }
    Ok(())
}

async fn fetch_and_apply_from_peer(
    ann: &GossipAnnouncement,
    peer: PublicKey,
    appstate: &AppState,
    config: &UsherIrohConfig,
) -> Result<()> {
    // Build a signed `request:rhex` asking `peer` for `ann.curr_hash`.
    let identifiers = vec![hex::encode(ann.curr_hash)];
    let data = RhexData::Binary(cbor2::to_canonical_vec(&identifiers)?);
    let usher_key = PublicKey::from_bytes(&config.usher_key)?;

    let mut intent = RhexIntent::new();
    intent.scope = ann.scope.clone();
    intent.author = usher_key.clone();
    intent.usher = PublicKey::from_bytes(peer.as_bytes())?;
    intent.rt = "request:rhex".to_string();
    intent.data_hash = Some(data.get_data_hash());

    let mut req_rhex = Rhex::build_with(&intent, &None, &vec![], &Some(data.to_vec()?));
    {
        let enclave = appstate.enclave.read().await;
        let hash = req_rhex.get_hash(RhexSignatureType::Author);
        let sig = enclave.sign(&usher_key, &hash)?;
        req_rhex.sigs.push(RhexSignature {
            pk: AgileKey {
                algo: RhexSigAlgo::Ed25519,
                key_bytes: config.usher_key.to_vec(),
            },
            sig: sig.to_vec(),
            t: RhexSignatureType::Author,
        });
    }

    let req = ChatterRequest {
        version: 0,
        address: peer,
        request: ChatterRequestType::Submit(req_rhex),
    };
    let responses = comms::submit::submit(vec![req]).await?;
    let Some(first) = responses.first() else {
        return Ok(());
    };
    if !matches!(first.response, ChatterResponseType::Accepted(_)) {
        return Ok(());
    }

    // Verify each returned R⬢ before mutating local Lattice state.
    let time = time::get_current_time();
    for rhex in &first.payload {
        let mut lattice = appstate.lattice.write().await;
        let Some(scope) = lattice.scopes.get_mut(&rhex.intent.scope) else {
            continue;
        };

        let status = scope.final_check(rhex, &time)?;
        if status != [CheckStatus::Success] {
            continue;
        }

        scope.process_scope_changes(rhex)?;
        let _ = scope.process_scope_append(rhex)?;
        if let Some(curr) = rhex.curr {
            scope.head = Some(curr);
        }
        drop(lattice);

        append_disk(rhex, &config.scopes).await?;
    }

    Ok(())
}
