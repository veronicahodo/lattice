use lattice::util::log;
use std::sync::Arc;

use anyhow::{Result, bail};

use iroh::{Endpoint, PublicKey};
use lattice::{
    Rhex,
    rhex::{
        check::CheckStatus,
        data::RhexData,
        rt_structs::scope::RtScopeCreate,
    },
};

use crate::{
    append::store::append_disk,
    config::UsherIrohConfig,
    gossip::{GossipService, peers::collect_bootstrap_peers, types::HeadAnnouncement},
    server::appstate::AppState,
};

const MAX_ANCESTOR_WALK: usize = 32;

pub use crate::gossip::sync_discover::{discover_and_sync_peer_scopes, repair_actor_blobs, scope_tier_for};
pub use crate::gossip::sync_fork::{emit_chain_merge_if_actor, fetch_rhex_by_hashes, resolve_fork, send_chatter_quiet};

/// Synchronizes local scope state up to `ann.curr_hash` from `peer` (falling back
/// to `ann.usher` if needed) by fetching missing `Rhex` records via `query:rhex`,
/// verifying each record under its own `context.at`, and applying them in chain order.
pub async fn sync_from_announcement(
    ann: &HeadAnnouncement,
    peer: PublicKey,
    endpoint: &Endpoint,
    appstate: &AppState,
    config: &Arc<UsherIrohConfig>,
    gossip: &GossipService,
) -> Result<()> {
    let local_head = {
        let lattice = appstate.lattice.read().await;
        match lattice.scopes.get(&ann.scope) {
            Some(scope) if scope.head == Some(ann.curr_hash) => return Ok(()),
            Some(scope) => scope.head,
            None => None,
        }
    };

    let now = time::get_current_time();
    if let Err(block) = appstate
        .scope_rate_limiter
        .write()
        .await
        .record_announcement_and_check(&ann.scope, ann.curr_hash, ann.at, now)
    {
        if block.newly_tripped {
            log::warn(
                "rate-limit",
                format!(
                    "halted sync for {}: {} (cooling down ~{} µm)",
                    log::scope_label(&ann.scope),
                    block.reason,
                    block.remaining_micromarks,
                ),
            );
        } else {
            log::debug(
                config.verbose,
                "rate-limit",
                format!(
                    "skipping sync for {}: {} (~{} µm remaining)",
                    log::scope_label(&ann.scope),
                    block.reason,
                    block.remaining_micromarks,
                ),
            );
        }
        return Ok(());
    }

    if !gossip.try_begin_sync(&ann.scope, ann.curr_hash).await {
        return Ok(());
    }

    let result = sync_inner(
        ann,
        peer,
        local_head,
        endpoint,
        appstate,
        config,
        gossip,
    )
    .await;

    gossip.finish_sync(&ann.scope, ann.curr_hash).await;
    result
}

async fn sync_inner(
    ann: &HeadAnnouncement,
    peer: PublicKey,
    local_head: Option<[u8; 32]>,
    endpoint: &Endpoint,
    appstate: &AppState,
    config: &Arc<UsherIrohConfig>,
    gossip: &GossipService,
) -> Result<()> {
    let fetch_outcome = match fetch_missing_rhex(
        ann,
        peer,
        local_head,
        endpoint,
        appstate,
        config,
    )
    .await
    {
        Ok(out) => out,
        Err(e) if ann.usher != peer => {
            log::debug(
                config.verbose,
                "gossip",
                format!(
                    "peer {} fetch failed ({e}); retrying via usher {}",
                    log::short_key(&peer),
                    log::short_key(&ann.usher)
                ),
            );
            fetch_missing_rhex(ann, ann.usher, local_head, endpoint, appstate, config).await?
        }
        Err(e) => return Err(e),
    };

    let (to_apply, mut pending_merge) = match fetch_outcome {
        FetchOutcome::Delta(list) => (list, None),
        FetchOutcome::Fork {
            local_chain,
            remote_chain,
            fork_idx,
        } => resolve_fork(
            &ann.scope,
            local_chain,
            remote_chain,
            fork_idx,
            appstate,
            config,
        )
        .await?,
    };

    if to_apply.is_empty() && pending_merge.is_none() {
        return Ok(());
    }

    let prev_at = {
        let lattice = appstate.lattice.read().await;
        lattice.scopes.get(&ann.scope).map(|s| s.updated)
    };
    let batch_now = time::get_current_time();
    if let Err(block) = appstate
        .scope_rate_limiter
        .write()
        .await
        .evaluate_batch_and_check(&ann.scope, &to_apply, prev_at, batch_now)
    {
        log::warn(
            "rate-limit",
            format!(
                "halted sync for {}: {} (cooling down ~{} µm)",
                log::scope_label(&ann.scope),
                block.reason,
                block.remaining_micromarks,
            ),
        );
        return Ok(());
    }

    let self_key = PublicKey::from_bytes(&config.usher_key)?;
    let mut newly_created_scopes = Vec::new();
    let mut applied_count: usize = 0;
    let mut final_head = local_head;

    for rhex in &to_apply {
        let check_time = rhex
            .context
            .as_ref()
            .map(|c| c.at)
            .unwrap_or_else(time::get_current_time);

        let mut lattice = appstate.lattice.write().await;

        if rhex.intent.rt == "lattice:genesis" {
            // Only apply `lattice:genesis` if the root scope has no head yet.
            if let Some(root) = lattice.scopes.get("") {
                if root.head == rhex.curr && rhex.curr.is_some() {
                    continue;
                }
                if root.head.is_some() {
                    continue;
                }
                let status = root.final_check(rhex, &check_time)?;
                if status.len() != 1 || status[0] != CheckStatus::Success {
                    bail!("Gossip sync rejected `lattice:genesis`: {:?}", status);
                }
            }

            // `walk_lattice_genesis` resets `lattice.scopes` and sets `GLOBAL_ZERO_MS`.
            lattice.process_lattice_changes(rhex, &config.scopes, &config.verbose)?;
            if let Some(root) = lattice.scopes.get_mut("") {
                root.head = rhex.curr;
                root.updated = check_time;
                final_head = root.head;
            }
            drop(lattice);

            append_disk(rhex, &config.scopes).await?;
            applied_count += 1;
            continue;
        }

        let Some(scope) = lattice.scopes.get_mut(&rhex.intent.scope) else {
            continue;
        };

        if rhex.curr.is_some() && scope.head == rhex.curr {
            continue;
        }
        if rhex.intent.prev != scope.head {
            continue;
        }

        let status = scope.final_check(rhex, &check_time)?;
        if status.len() != 1 || status[0] != CheckStatus::Success {
            bail!(
                "Gossip sync rejected `{}` on `{}`: {:?}",
                rhex.intent.rt,
                log::scope_label(&rhex.intent.scope),
                status
            );
        }

        scope.process_scope_changes(rhex)?;
        if let Some(curr) = rhex.curr {
            scope.head = Some(curr);
            final_head = Some(curr);
        }
        scope.updated = check_time;
        let tier = scope_tier_for(scope, &self_key, check_time);

        lattice.process_lattice_changes(rhex, &config.scopes, &config.verbose)?;

        if rhex.intent.rt == "scope:create"
            && let Ok(RhexData::Binary(bin)) = RhexData::from_slice(&rhex.data)
            && let Ok(created) = RtScopeCreate::from_slice(&bin)
        {
            newly_created_scopes.push(created.scope);
        }

        let blob_job = {
            if tier != lattice::blobstore::ScopeTier::Cache {
                match RhexData::from_slice(&rhex.data) {
                    Ok(RhexData::BlobRef { hash, size, mime }) => Some(crate::gossip::blob_sync::BlobSyncJob {
                        scope: rhex.intent.scope.clone(),
                        hash,
                        size,
                        mime: if mime.is_empty() { None } else { Some(mime) },
                    }),
                    Ok(RhexData::Binary(bin)) if rhex.intent.rt == "record:video" => {
                        cbor2::from_slice::<lattice::rhex::rt_structs::video::RtRecordVideo>(&bin)
                            .ok()
                            .and_then(|v| {
                                let hash = v.blob_hash()?;
                                Some(crate::gossip::blob_sync::BlobSyncJob {
                                    scope: rhex.intent.scope.clone(),
                                    hash,
                                    size: v.size,
                                    mime: if v.mime.is_empty() { None } else { Some(v.mime) },
                                })
                            })
                    }
                    Ok(RhexData::Binary(bin)) if rhex.intent.rt == "record:image" => {
                        use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
                        cbor2::from_slice::<lattice::rhex::rt_structs::image::RtRecordImage>(&bin)
                            .ok()
                            .and_then(|img| {
                                let bytes = URL_SAFE_NO_PAD.decode(img.data.trim()).ok()?;
                                let hash: [u8; 32] = bytes.try_into().ok()?;
                                Some(crate::gossip::blob_sync::BlobSyncJob {
                                    scope: rhex.intent.scope.clone(),
                                    hash,
                                    size: 0,
                                    mime: if img.mime.is_empty() { None } else { Some(img.mime) },
                                })
                            })
                    }
                    _ => None,
                }
            } else {
                None
            }
        };

        drop(lattice);
        append_disk(rhex, &config.scopes).await?;
        if let Some(job) = blob_job {
            appstate.blob_sync.enqueue(job).await;
        }
        applied_count += 1;
    }

    if applied_count > 0 {
        log::ok(
            "gossip",
            format!(
                "synced {} (+{} rhex) -> {}",
                log::scope_label(&ann.scope),
                applied_count,
                log::short_opt_hash(final_head)
            ),
        );
    }

    if let Some((fork_prev, losing_tip, losing_blob_hash, losing_blob_size)) = pending_merge.take() {
        let _ = emit_chain_merge_if_actor(
            &ann.scope,
            fork_prev,
            losing_tip,
            losing_blob_hash,
            losing_blob_size,
            &self_key,
            appstate,
            config,
            gossip,
        )
        .await;
    }

    for new_scope_name in newly_created_scopes {
        let bootstrap_peers = {
            let lattice = appstate.lattice.read().await;
            let usher_map = appstate.usher_map.read().await;
            lattice
                .scopes
                .get(&new_scope_name)
                .map(|s| collect_bootstrap_peers(s, &usher_map, &self_key))
                .unwrap_or_default()
        };
        if let Err(e) = gossip
            .join_scope(
                new_scope_name.clone(),
                bootstrap_peers,
                appstate.clone(),
                Arc::clone(config),
            )
            .await
        {
            log::warn(
                "gossip",
                format!("failed to join new scope `{new_scope_name}`: {e}"),
            );
        }
    }

    Ok(())
}

pub enum FetchOutcome {
    Delta(Vec<Rhex>),
    Fork {
        local_chain: Vec<Rhex>,
        remote_chain: Vec<Rhex>,
        fork_idx: usize,
    },
}

pub fn scope_dir_path(scopes_root: &str, scope_name: &str) -> String {
    let dir_name = if scope_name.is_empty() { "-root-" } else { scope_name };
    format!("{scopes_root}{dir_name}/")
}

async fn fetch_missing_rhex(
    ann: &HeadAnnouncement,
    peer: PublicKey,
    local_head: Option<[u8; 32]>,
    endpoint: &Endpoint,
    appstate: &AppState,
    config: &UsherIrohConfig,
) -> Result<FetchOutcome> {
    if local_head.is_some() && ann.prev_hash == local_head {
        Ok(FetchOutcome::Delta(
            fetch_rhex_by_hashes(
                &ann.scope,
                vec![format!("hex:{}", hex::encode(ann.curr_hash))],
                peer,
                endpoint,
                appstate,
                config,
            )
            .await?,
        ))
    } else if local_head.is_some() {
        walk_missing_ancestors(
            &ann.scope,
            ann.curr_hash,
            local_head,
            peer,
            endpoint,
            appstate,
            config,
        )
        .await
    } else {
        Ok(FetchOutcome::Delta(
            fetch_rhex_by_hashes(&ann.scope, vec![], peer, endpoint, appstate, config).await?,
        ))
    }
}

pub async fn walk_missing_ancestors(
    scope_name: &str,
    target_hash: [u8; 32],
    local_head: Option<[u8; 32]>,
    peer: PublicKey,
    endpoint: &Endpoint,
    appstate: &AppState,
    config: &UsherIrohConfig,
) -> Result<FetchOutcome> {
    let mut collected_rev = Vec::new();
    let mut cursor = Some(target_hash);

    for _ in 0..MAX_ANCESTOR_WALK {
        let Some(hash) = cursor else {
            break;
        };
        if Some(hash) == local_head {
            break;
        }

        let batch = fetch_rhex_by_hashes(
            scope_name,
            vec![format!("hex:{}", hex::encode(hash))],
            peer,
            endpoint,
            appstate,
            config,
        )
        .await?;

        let Some(rhex) = batch.into_iter().next() else {
            break;
        };
        cursor = rhex.intent.prev;
        collected_rev.push(rhex);

        if cursor == local_head {
            break;
        }
    }

    if cursor != local_head && local_head.is_some() {
        let full_chain =
            fetch_rhex_by_hashes(scope_name, vec![], peer, endpoint, appstate, config).await?;
        if let Some(pos) = full_chain.iter().position(|r| r.curr == local_head) {
            return Ok(FetchOutcome::Delta(full_chain[pos + 1..].to_vec()));
        }

        let scope_dir = scope_dir_path(&config.scopes, scope_name);
        let local_chain = Rhex::chain_from_disk(&scope_dir).unwrap_or_default();
        if !local_chain.is_empty() && !full_chain.is_empty() {
            let mut fork_idx = 0usize;
            while fork_idx < local_chain.len()
                && fork_idx < full_chain.len()
                && local_chain[fork_idx].curr == full_chain[fork_idx].curr
            {
                fork_idx += 1;
            }
            if fork_idx < local_chain.len() && fork_idx < full_chain.len() {
                return Ok(FetchOutcome::Fork {
                    local_chain,
                    remote_chain: full_chain,
                    fork_idx,
                });
            }
        }
        return Ok(FetchOutcome::Delta(vec![]));
    }

    collected_rev.reverse();
    Ok(FetchOutcome::Delta(collected_rev))
}

