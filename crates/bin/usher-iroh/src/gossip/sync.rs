use base64::Engine;
use std::sync::Arc;

use anyhow::{Result, bail};
use lattice::comms::{
    COMM_PROTOCOL,
    chatter::{ChatterRequest, ChatterRequestType, ChatterResponse, ChatterResponseType},
};
use iroh::{Endpoint, PublicKey};
use lattice::{
    Rhex,
    rhex::{
        check::CheckStatus,
        data::RhexData,
        intent::RhexIntent,
        rt_structs::{request::RtRequestRhex, scope::RtScopeCreate},
        signature::{RhexSignature, RhexSignatureType},
    },
};

use crate::{
    append::store::append_disk,
    config::UsherIrohConfig,
    gossip::{GossipService, peers::collect_bootstrap_peers, types::HeadAnnouncement},
    log,
    server::appstate::AppState,
};

const MAX_ANCESTOR_WALK: usize = 32;
const MAX_CHATTER_SIZE: usize = 4 * 1024 * 1024;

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

enum FetchOutcome {
    Delta(Vec<Rhex>),
    Fork {
        local_chain: Vec<Rhex>,
        remote_chain: Vec<Rhex>,
        fork_idx: usize,
    },
}

fn scope_dir_path(scopes_root: &str, scope_name: &str) -> String {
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

async fn walk_missing_ancestors(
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

async fn resolve_fork(
    scope_name: &str,
    local_chain: Vec<Rhex>,
    remote_chain: Vec<Rhex>,
    fork_idx: usize,
    appstate: &AppState,
    config: &UsherIrohConfig,
) -> Result<(Vec<Rhex>, Option<(Option<[u8; 32]>, [u8; 32], [u8; 32], u64)>)> {
    let remote_wins = Rhex::branch_wins(&remote_chain[fork_idx], &local_chain[fork_idx]);
    let fork_prev = if fork_idx == 0 {
        None
    } else {
        local_chain[fork_idx - 1].curr
    };
    let losing_branch = if remote_wins {
        &local_chain[fork_idx..]
    } else {
        &remote_chain[fork_idx..]
    };
    let Some(losing_tip) = losing_branch.last().and_then(|r| r.curr) else {
        return Ok((vec![], None));
    };

    let (blob_bytes, blob_hash) = Rhex::canonical_branch_bytes(losing_branch)?;
    let blob_size = blob_bytes.len() as u64;
    let self_pk = PublicKey::from_bytes(&config.usher_key)?;
    let now_gt = time::get_current_time();
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);

    {
        let lat = appstate.lattice.read().await;
        let tiers: std::collections::HashMap<String, lattice::blobstore::ScopeTier> = lat
            .scopes
            .iter()
            .map(|(n, s)| (n.clone(), scope_tier_for(s, &self_pk, now_gt)))
            .collect();
        let tier = tiers.get(scope_name).copied().unwrap_or(lattice::blobstore::ScopeTier::Cache);
        let _ = appstate
            .blob_store
            .write()
            .await
            .put_blob(scope_name, &blob_bytes, tier, &tiers, now_ms);
    }

    if remote_wins {
        // Validate the entire remote fork against a temporary Scope BEFORE
        // deleting any local `.rhex` files or mutating `appstate.lattice`.
        let creator_sigil = local_chain
            .first()
            .map(|r| r.intent.author)
            .unwrap_or_else(|| lattice::rhex::signature::sigil_bytes_for_pk(self_pk.as_bytes()));
        let creator_usher = local_chain
            .first()
            .map(|r| r.intent.usher)
            .unwrap_or(self_pk);
        let mut rebuilt = lattice::scope::Scope::new_with_sigil(&scope_name.to_string(), creator_sigil, &creator_usher)?;
        for r in &local_chain[..fork_idx] {
            let _ = rebuilt.process_scope_changes(r);
            rebuilt.head = r.curr;
            rebuilt.updated = r.context.as_ref().map(|c| c.at).unwrap_or(0);
        }
        let mut verify_scope = rebuilt.clone();
        for r in &remote_chain[fork_idx..] {
            let r_at = r.context.as_ref().map(|c| c.at).unwrap_or(0);
            let st = verify_scope.final_check(r, &r_at)?;
            if st.len() != 1 || st[0] != CheckStatus::Success {
                bail!("Rejected invalid remote fork record: {:?}", st);
            }
            verify_scope.process_scope_changes(r)?;
            if let Some(c) = r.curr {
                verify_scope.head = Some(c);
            }
            verify_scope.updated = r_at;
        }

        let scope_dir = scope_dir_path(&config.scopes, scope_name);
        for stale in &local_chain[fork_idx..] {
            let fname = match stale.intent.prev {
                None => format!("{scope_dir}genesis.rhex"),
                Some(p) => format!("{scope_dir}{}.rhex", hex::encode(p)),
            };
            let _ = std::fs::remove_file(fname);
        }

        appstate
            .lattice
            .write()
            .await
            .scopes
            .insert(scope_name.to_string(), rebuilt);
        log::warn(
            "fork",
            format!(
                "{} rolled back {} losing record(s) -> archived blob {}",
                log::scope_label(scope_name),
                local_chain.len() - fork_idx,
                hex::encode(&blob_hash[..6])
            ),
        );
        Ok((
            remote_chain[fork_idx..].to_vec(),
            Some((fork_prev, losing_tip, blob_hash, blob_size)),
        ))
    } else {
        log::info(
            "fork",
            format!(
                "{} local branch won; archived remote losing blob {}",
                log::scope_label(scope_name),
                hex::encode(&blob_hash[..6])
            ),
        );
        Ok((
            vec![],
            Some((fork_prev, losing_tip, blob_hash, blob_size)),
        ))
    }
}

async fn emit_chain_merge_if_actor(
    scope_name: &str,
    fork_prev: Option<[u8; 32]>,
    losing_tip: [u8; 32],
    losing_blob_hash: [u8; 32],
    losing_blob_size: u64,
    self_pk: &PublicKey,
    appstate: &AppState,
    config: &UsherIrohConfig,
    gossip: &GossipService,
) -> Result<()> {
    let now_gt = time::get_current_time();
    let (winning_tip, is_actor, already_archived) = {
        let lat = appstate.lattice.read().await;
        let Some(sc) = lat.scopes.get(scope_name) else {
            return Ok(());
        };
        let Some(head) = sc.head else {
            return Ok(());
        };
        let actor = scope_tier_for(sc, self_pk, now_gt) == lattice::blobstore::ScopeTier::Actor;
        (head, actor, sc.archived_forks.contains(&losing_tip))
    };
    if !is_actor || already_archived {
        return Ok(());
    }

    let merge_payload = lattice::rhex::rt_structs::scope::RtChainMerge {
        fork_prev,
        winning_tip,
        losing_tip,
        losing_blob_hash,
        losing_blob_size,
    };
    let data = RhexData::Binary(merge_payload.to_vec()?);
    let mut intent = RhexIntent::new();
    intent.prev = Some(winning_tip);
    intent.scope = scope_name.to_string();
    let enclave_r = appstate.enclave.read().await;
    let self_sigil = enclave_r
        .sigil_for_iroh(self_pk)
        .unwrap_or_else(|_| lattice::rhex::signature::sigil_bytes_for_pk(self_pk.as_bytes()));
    drop(enclave_r);
    intent.author = self_sigil;
    intent.usher = *self_pk;
    intent.rt = "chain:merge".to_string();
    intent.data_hash = Some(data.get_data_hash());

    let mut rhex = Rhex::build_with(&intent, &None, &vec![], &Some(data.to_vec()?));
    let enclave = appstate.enclave.read().await;
    if !enclave.keys.contains(self_pk.as_bytes()) {
        return Ok(());
    }
    let scope_snap = appstate.lattice.read().await.scopes.get(scope_name).cloned();
    let (a_pq, a_pk, a_sig) = enclave.sign_agile(self_pk, &rhex.get_hash(RhexSignatureType::Author))?;
    rhex.sigs.push(crate::usher::sign::make_agile_sig(
        scope_snap.as_ref(),
        &rhex.intent.rt,
        a_pq,
        a_pk,
        a_sig,
        RhexSignatureType::Author,
    ));
    let at = time::get_current_time();
    rhex.context = Some(lattice::rhex::context::RhexContext {
        at,
        s: config.build_context_spatial(),
    });
    let (u_pq, u_pk, u_sig) = enclave.sign_agile(self_pk, &rhex.get_hash(RhexSignatureType::Usher))?;
    rhex.sigs.push(crate::usher::sign::make_agile_sig(
        scope_snap.as_ref(),
        &rhex.intent.rt,
        u_pq,
        u_pk,
        u_sig,
        RhexSignatureType::Usher,
    ));
    let (q_pq, q_pk, q_sig) = enclave.sign_agile(self_pk, &rhex.get_hash(RhexSignatureType::Quorum(at)))?;
    rhex.sigs.push(crate::usher::sign::make_agile_sig(
        scope_snap.as_ref(),
        &rhex.intent.rt,
        q_pq,
        q_pk,
        q_sig,
        RhexSignatureType::Quorum(at),
    ));
    drop(enclave);
    rhex.finalize()?;

    {
        let mut lat = appstate.lattice.write().await;
        let Some(sc) = lat.scopes.get_mut(scope_name) else {
            return Ok(());
        };
        let status = sc.final_check(&rhex, &at)?;
        if status.len() != 1 || status[0] != CheckStatus::Success {
            return Ok(());
        }
        sc.process_scope_changes(&rhex)?;
        sc.head = rhex.curr;
        sc.updated = at;
        lat.dedupe_scope_keys(scope_name);
    }
    append_disk(&rhex, &config.scopes).await?;
    let _ = gossip.announce_head(&rhex, *self_pk).await;
    log::ok(
        "fork",
        format!(
            "{} archived losing tip {} -> chain:merge {}",
            log::scope_label(scope_name),
            log::short_hash(&losing_tip),
            log::short_opt_hash(rhex.curr)
        ),
    );
    Ok(())
}

async fn fetch_rhex_by_hashes(
    scope_name: &str,
    identifiers: Vec<String>,
    peer: PublicKey,
    endpoint: &Endpoint,
    appstate: &AppState,
    config: &UsherIrohConfig,
) -> Result<Vec<Rhex>> {
    let req_struct = RtRequestRhex {
        identifiers,
        include_data: Some(true),
        max_inline_bytes: None,
    };
    let data = RhexData::Binary(req_struct.to_vec()?);
    let usher_key = PublicKey::from_bytes(&config.usher_key)?;

    let mut intent = RhexIntent::new();
    intent.scope = scope_name.to_string();
    let self_sigil = {
        let enclave = appstate.enclave.read().await;
        enclave
            .sigil_for_iroh(&usher_key)
            .unwrap_or_else(|_| lattice::rhex::signature::sigil_bytes_for_pk(usher_key.as_bytes()))
    };
    intent.author = self_sigil;
    intent.usher = peer;
    intent.rt = "query:rhex".to_string();
    intent.data_hash = Some(data.get_data_hash());

    let mut req_rhex = Rhex::build_with(&intent, &None, &vec![], &Some(data.to_vec()?));
    {
        let enclave = appstate.enclave.read().await;
        let hash = req_rhex.get_hash(RhexSignatureType::Author);
        let (is_pq, pk_bytes, sig) = enclave.sign_agile(&usher_key, &hash)?;
        req_rhex.sigs.push(RhexSignature::from_agile_inline(
            is_pq,
            pk_bytes,
            sig,
            RhexSignatureType::Author,
        ));
    }

    let req = ChatterRequest {
        version: 0,
        address: peer,
        request: ChatterRequestType::Submit(req_rhex),
    };

    let responses = send_chatter_quiet(endpoint, req).await?;
    let Some(first) = responses.into_iter().next() else {
        return Ok(vec![]);
    };
    if !matches!(first.response, ChatterResponseType::Accepted(_)) {
        return Ok(vec![]);
    }

    Ok(first.payload)
}

async fn send_chatter_quiet(
    endpoint: &Endpoint,
    req: ChatterRequest,
) -> Result<Vec<ChatterResponse>> {
    let connection = endpoint.connect(req.address, COMM_PROTOCOL).await?;
    let (mut send_stream, mut recv_stream) = connection.open_bi().await?;
    let data = cbor2::to_canonical_vec(&vec![req])?;
    send_stream.write_all(&data).await?;
    send_stream.finish()?;

    let response_bytes = tokio::time::timeout(
        std::time::Duration::from_secs(15),
        recv_stream.read_to_end(MAX_CHATTER_SIZE),
    )
    .await
    .map_err(|_| anyhow::anyhow!("Chatter sync stream read timed out"))??;
    let responses: Vec<ChatterResponse> = cbor2::from_slice(&response_bytes)?;
    Ok(responses)
}


pub fn scope_tier_for(scope: &lattice::scope::Scope, self_pk: &PublicKey, now: u64) -> lattice::blobstore::ScopeTier {
    if scope.is_mirror_only(self_pk, now) {
        lattice::blobstore::ScopeTier::Mirror
    } else if scope
        .ushers_at(now)
        .ok()
        .and_then(|m| m.get(&lattice::rhex::rt_structs::usher::UsherRole::Actor).map(|um| um.contains_key(self_pk)))
        .unwrap_or(false)
    {
        lattice::blobstore::ScopeTier::Actor
    } else {
        lattice::blobstore::ScopeTier::Cache
    }
}

/// Verifies all `BlobRef` hashes in an `Actor` scope and fetches any missing
/// or corrupt blobs from peer ushers/mirrors via `query:blob`.
pub async fn repair_actor_blobs(
    appstate: &AppState,
    _endpoint: &Endpoint,
    scope_name: &str,
    scope_dir: &str,
    self_pk: &PublicKey,
) -> anyhow::Result<usize> {
    let now = time::get_current_time();
    let tier = {
        let lattice = appstate.lattice.read().await;
        let Some(scope) = lattice.scopes.get(scope_name) else {
            return Ok(0);
        };
        scope_tier_for(scope, self_pk, now)
    };
    if tier != lattice::blobstore::ScopeTier::Actor {
        return Ok(0);
    }
    let chain = Rhex::chain_from_disk(&scope_dir.to_string()).unwrap_or_default();
    let mut expected_hashes = Vec::new();
    let mut meta_map = std::collections::HashMap::new();
    for r in &chain {
        match lattice::rhex::data::RhexData::from_slice(&r.data) {
            Ok(lattice::rhex::data::RhexData::BlobRef { hash, size, mime }) => {
                expected_hashes.push(hash);
                meta_map.insert(hash, (size, if mime.is_empty() { None } else { Some(mime) }));
            }
            Ok(lattice::rhex::data::RhexData::Binary(bin)) if r.intent.rt == "record:video" => {
                if let Ok(v) = cbor2::from_slice::<lattice::rhex::rt_structs::video::RtRecordVideo>(&bin) {
                    if let Some(hash) = v.blob_hash() {
                        expected_hashes.push(hash);
                        meta_map.insert(hash, (v.size, if v.mime.is_empty() { None } else { Some(v.mime) }));
                    }
                }
            }
            Ok(lattice::rhex::data::RhexData::Binary(bin)) if r.intent.rt == "record:image" => {
                use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
                if let Ok(img) = cbor2::from_slice::<lattice::rhex::rt_structs::image::RtRecordImage>(&bin) {
                    if let Ok(bytes) = URL_SAFE_NO_PAD.decode(img.data.trim()) {
                        if let Ok(hash) = <[u8; 32]>::try_from(bytes.as_slice()) {
                            expected_hashes.push(hash);
                            meta_map.insert(hash, (0, if img.mime.is_empty() { None } else { Some(img.mime) }));
                        }
                    }
                }
            }
            _ => {}
        }
    }
    if expected_hashes.is_empty() {
        return Ok(0);
    }
    let missing = appstate.blob_store.write().await.verify_actor_scope(&expected_hashes);
    let count = missing.len();
    for hash in missing {
        let (size, mime) = meta_map.get(&hash).cloned().unwrap_or((0, None));
        appstate.blob_sync.enqueue(crate::gossip::blob_sync::BlobSyncJob {
            scope: scope_name.to_string(),
            hash,
            size,
            mime,
        }).await;
    }
    Ok(count)
}

/// Queries enrolled swarm peers via `query:node_status`, inspects the scopes they act on or
/// mirror, and syncs any missing/updated scopes where this node is assigned or enrolled,
/// updating local `Scope` roles and queuing missing blobs for background sync.
pub async fn discover_and_sync_peer_scopes(
    appstate: &AppState,
    endpoint: &Endpoint,
    config: &Arc<UsherIrohConfig>,
    self_pk: &PublicKey,
) {
    let self_sigil = {
        let enc = appstate.enclave.read().await;
        enc.sigil_for_iroh(self_pk)
            .unwrap_or_else(|_| lattice::rhex::signature::sigil_bytes_for_pk(self_pk.as_bytes()))
    };

    let mut peers: Vec<PublicKey> = Vec::new();
    let now_gt = time::get_current_time();
    let mut query_scope = String::new();
    {
        let lat = appstate.lattice.read().await;
        if lat.scopes.contains_key(&config.swarm_scope) {
            query_scope = config.swarm_scope.clone();
        }
        for sc_key in [config.swarm_scope.as_str(), ""] {
            if let Some(sc) = lat.scopes.get(sc_key) {
                for pk in sc.sigil_to_endpoint.values() {
                    if pk != self_pk && !peers.contains(pk) {
                        peers.push(*pk);
                    }
                }
                if let Ok(ushers) = sc.ushers_at(now_gt) {
                    for role_map in ushers.values() {
                        for pk in role_map.keys() {
                            if pk != self_pk && !peers.contains(pk) {
                                peers.push(*pk);
                            }
                        }
                    }
                }
            }
        }
        if let Some(bu_str) = config.bootstrap_usher.as_deref()
            && let Ok(raw) = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(bu_str.trim())
            && let Ok(arr) = <[u8; 32]>::try_from(raw)
            && let Ok(bu_pk) = PublicKey::from_bytes(&arr)
            && bu_pk != *self_pk
            && !peers.contains(&bu_pk)
        {
            peers.push(bu_pk);
        }
        let um = appstate.usher_map.read().await;
        for pk in um.keys() {
            if pk != self_pk && !peers.contains(pk) {
                peers.push(*pk);
            }
        }
    }
    let self_status = appstate
        .storage
        .status(self_pk, "node", config.bootstrap_scope.clone(), vec![])
        .await;
    for st in appstate.swarm.list_all(self_status).await {
        if let Ok(raw) = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(st.status.node_id.trim())
            && let Ok(arr) = <[u8; 32]>::try_from(raw)
            && let Ok(sp_pk) = PublicKey::from_bytes(&arr)
            && sp_pk != *self_pk
            && !peers.contains(&sp_pk)
        {
            peers.push(sp_pk);
        }
    }

    for peer in peers {
        let mut q_int = RhexIntent::new();
        q_int.scope = query_scope.clone();
        q_int.author = self_sigil;
        q_int.usher = peer;
        q_int.rt = "swarm:node.status".to_string();
        let mut q_rhex = Rhex::build_with(&q_int, &None, &vec![], &None);
        {
            let enc = appstate.enclave.read().await;
            let h = q_rhex.get_hash(RhexSignatureType::Author);
            let Ok((is_pq, pk_bytes, sig)) = enc.sign_agile_sigil(&self_sigil, &h) else {
                continue;
            };
            q_rhex.sigs.push(RhexSignature::from_agile_inline(
                is_pq,
                pk_bytes,
                sig,
                RhexSignatureType::Author,
            ));
        }

        let Ok(resps) = send_chatter_quiet(
            endpoint,
            ChatterRequest {
                version: 0,
                address: peer,
                request: ChatterRequestType::Submit(q_rhex),
            },
        )
        .await
        else {
            continue;
        };
        let Some(reply) = resps.first().and_then(|r| r.payload.first()) else {
            continue;
        };
        let Ok(lattice::rhex::data::RhexData::Json(jbytes)) =
            lattice::rhex::data::RhexData::from_slice(&reply.data)
        else {
            continue;
        };
        let Ok(report) =
            serde_json::from_slice::<lattice::rhex::rt_structs::swarm::NodeStatusReport>(&jbytes)
        else {
            continue;
        };

        let mut scope_list: Vec<String> = report.scopes.into_iter().map(|s| s.scope).collect();
        for req_sc in [String::new(), config.swarm_scope.clone()] {
            if !scope_list.contains(&req_sc) {
                scope_list.push(req_sc);
            }
        }
        if let Some(bs) = config.bootstrap_scope.as_ref()
            && !scope_list.contains(bs)
        {
            scope_list.push(bs.clone());
        }
        let heads_data = RhexData::Binary(cbor2::to_canonical_vec(&scope_list).unwrap_or_default());
        let mut h_int = RhexIntent::new();
        h_int.scope = query_scope.clone();
        h_int.author = self_sigil;
        h_int.usher = peer;
        h_int.rt = "query:heads".to_string();
        h_int.data_hash = Some(heads_data.get_data_hash());
        let mut h_rhex = Rhex::build_with(&h_int, &None, &vec![], &Some(heads_data.to_vec().unwrap_or_default()));
        {
            let enc = appstate.enclave.read().await;
            let h = h_rhex.get_hash(RhexSignatureType::Author);
            let Ok((is_pq, pk_bytes, sig)) = enc.sign_agile_sigil(&self_sigil, &h) else {
                continue;
            };
            h_rhex.sigs.push(RhexSignature::from_agile_inline(
                is_pq,
                pk_bytes,
                sig,
                RhexSignatureType::Author,
            ));
        }
        let Ok(h_resps) = send_chatter_quiet(
            endpoint,
            ChatterRequest {
                version: 0,
                address: peer,
                request: ChatterRequestType::Submit(h_rhex),
            },
        )
        .await
        else {
            continue;
        };
        let Some(heads_map) = h_resps
            .first()
            .and_then(|r| r.payload.first())
            .and_then(|p| lattice::rhex::data::RhexData::from_slice(&p.data).ok())
            .and_then(|rd| match rd {
                lattice::rhex::data::RhexData::Binary(b) => {
                    cbor2::from_slice::<std::collections::BTreeMap<String, Option<[u8; 32]>>>(&b).ok()
                }
                _ => None,
            })
        else {
            continue;
        };

        for (sc_name, head_opt) in heads_map {
            let Some(head_hash) = head_opt else {
                continue;
            };
            let ann = HeadAnnouncement {
                scope: sc_name.clone(),
                curr_hash: head_hash,
                prev_hash: None,
                usher: peer,
                at: 0,
            };
            if let Err(e) =
                sync_from_announcement(&ann, peer, endpoint, appstate, config, &appstate.gossip)
                    .await
            {
                log::debug(
                    config.verbose,
                    "sync",
                    format!("peer scope '{}' sync skipped: {e}", sc_name),
                );
            }
        }
    }
}
