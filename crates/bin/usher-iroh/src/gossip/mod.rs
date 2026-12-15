//! `usher-iroh/src/gossip/mod.rs`
//!
//! Scope-scoped epidemic broadcast using `iroh-gossip` (HyParView + PlumTree)
//! paired with Iroh's `Router` so `rhex-exchange/v1` and `iroh-gossip` share
//! the same `iroh::Endpoint`.

use std::{collections::HashMap, future::Future, pin::Pin, sync::Arc};

use anyhow::Result;
use futures_lite::StreamExt;
use iroh::{Endpoint, PublicKey};
use iroh_gossip::{Event, Gossip, GossipReceiver, GossipSender};
use lattice::Rhex;
use tokio::sync::{Mutex, RwLock};

use lattice::util::log;
use crate::{
    config::UsherIrohConfig,
    gossip::{
        peers::collect_bootstrap_peers,
        sync::sync_from_announcement,
        types::{HeadAnnouncement, SyncState, topic_id_for_scope},
    },
    server::appstate::AppState,
};

pub mod blob_sync;
pub mod peers;
pub mod rate_limit;
pub mod sync;
pub mod sync_discover;
pub mod sync_fork;
pub mod types;

#[derive(Clone)]
pub struct GossipService {
    pub gossip: Gossip,
    endpoint: Endpoint,
    senders: Arc<RwLock<HashMap<String, GossipSender>>>,
    sync_state: Arc<Mutex<SyncState>>,
}

impl GossipService {
    /// Spawns the `iroh-gossip` actor bound to the existing `Endpoint`.
    pub fn spawn(endpoint: Endpoint) -> Self {
        let gossip = Gossip::builder().spawn(endpoint.clone());
        Self {
            gossip,
            endpoint,
            senders: Arc::new(RwLock::new(HashMap::new())),
            sync_state: Arc::new(Mutex::new(SyncState::default())),
        }
    }

    /// Joins the gossip swarm for `scope` with `bootstrap_peers` and spawns a
    /// background task that processes incoming head announcements.
    /// No-ops if `scope` is already subscribed.
    pub fn join_scope<'a>(
        &'a self,
        scope: String,
        bootstrap_peers: Vec<PublicKey>,
        appstate: AppState,
        config: Arc<UsherIrohConfig>,
    ) -> Pin<Box<dyn Future<Output = Result<()>> + Send + 'a>> {
        Box::pin(async move {
            {
                let guard = self.senders.read().await;
                if guard.contains_key(&scope) {
                    return Ok(());
                }
            }

            let peer_count = bootstrap_peers.len();
            let topic_id = topic_id_for_scope(&scope);
            let topic = self.gossip.subscribe(topic_id, bootstrap_peers).await?;
            let (sender, receiver) = topic.split();

            self.senders.write().await.insert(scope.clone(), sender);
            log::debug(
                config.verbose,
                "gossip",
                format!("joined {} ({} peer(s))", log::scope_label(&scope), peer_count),
            );

            let gossip_handle = self.clone();
            let endpoint = self.endpoint.clone();
            let verbose = config.verbose;
            tokio::spawn(async move {
                if let Err(e) = run_scope_gossip_loop(
                    scope,
                    receiver,
                    endpoint,
                    appstate,
                    config,
                    gossip_handle,
                )
                .await
                {
                    log::warn("gossip", format!("loop exited: {e}"));
                } else {
                    log::debug(verbose, "gossip", "scope loop closed");
                }
            });

            Ok(())
        })
    }

    /// Subscribes to gossip topics for all scopes currently loaded in `appstate.lattice`.
    pub async fn join_all_scopes(
        &self,
        appstate: &AppState,
        config: &Arc<UsherIrohConfig>,
        self_key: &PublicKey,
    ) -> Result<()> {
        let scope_peers: Vec<(String, Vec<PublicKey>)> = {
            let lattice = appstate.lattice.read().await;
            let usher_map = appstate.usher_map.read().await;
            lattice
                .scopes
                .iter()
                .map(|(name, scope)| {
                    let peers = collect_bootstrap_peers(scope, &usher_map, self_key);
                    (name.clone(), peers)
                })
                .collect()
        };

        let count = scope_peers.len();
        for (scope_name, peers) in scope_peers {
            self.join_scope(scope_name, peers, appstate.clone(), Arc::clone(config))
                .await?;
        }
        log::info("gossip", format!("subscribed to {count} scope(s)"));

        Ok(())
    }

    /// Broadcasts the new scope head from a locally appended `Rhex` to peers in `scope`.
    pub async fn announce_head(&self, rhex: &Rhex, usher: PublicKey) -> Result<()> {
        let Some(curr_hash) = rhex.curr else {
            return Ok(());
        };
        let announcement = HeadAnnouncement {
            scope: rhex.intent.scope.clone(),
            curr_hash,
            prev_hash: rhex.intent.prev,
            at: rhex.context.as_ref().map(|c| c.at).unwrap_or(0),
            usher,
        };
        let bytes = announcement.to_vec()?;

        let guard = self.senders.read().await;
        if let Some(sender) = guard.get(&rhex.intent.scope) {
            sender.broadcast(bytes.into()).await?;
        }
        Ok(())
    }

    pub(crate) async fn try_begin_sync(&self, scope: &str, curr_hash: [u8; 32]) -> bool {
        self.sync_state.lock().await.try_begin(scope, curr_hash)
    }

    pub(crate) async fn finish_sync(&self, scope: &str, curr_hash: [u8; 32]) {
        self.sync_state.lock().await.finish(scope, curr_hash);
    }
}

async fn run_scope_gossip_loop(
    scope: String,
    mut receiver: GossipReceiver,
    endpoint: Endpoint,
    appstate: AppState,
    config: Arc<UsherIrohConfig>,
    gossip: GossipService,
) -> Result<()> {
    while let Some(event) = receiver.try_next().await? {
        let Event::Received(msg) = event else {
            continue;
        };

        let Ok(ann) = HeadAnnouncement::from_slice(&msg.content) else {
            continue;
        };
        if ann.scope != scope {
            continue;
        }

        if let Err(e) = sync_from_announcement(
            &ann,
            msg.delivered_from,
            &endpoint,
            &appstate,
            &config,
            &gossip,
        )
        .await
        {
            log::warn(
                "gossip",
                format!(
                    "sync {} from {} failed: {e}",
                    log::scope_label(&ann.scope),
                    log::short_key(&msg.delivered_from)
                ),
            );
        }
    }
    Ok(())
}
