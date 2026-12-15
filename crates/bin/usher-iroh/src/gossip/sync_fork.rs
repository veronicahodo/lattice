use lattice::util::log;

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
        rt_structs::request::RtRequestRhex,
        signature::{RhexSignature, RhexSignatureType},
    },
};

use crate::{
    append::store::append_disk,
    config::UsherIrohConfig,
    gossip::{GossipService, sync_discover::scope_tier_for},
    server::appstate::AppState,
};

const MAX_CHATTER_SIZE: usize = 4 * 1024 * 1024;

use crate::gossip::sync::scope_dir_path;

pub async fn resolve_fork(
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

pub async fn emit_chain_merge_if_actor(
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

pub async fn fetch_rhex_by_hashes(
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

pub async fn send_chatter_quiet(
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


