use anyhow::{Result, anyhow, bail};
use lattice::comms::chatter::{ChatterResponse, ChatterResponseType};
use iroh::PublicKey;
use key::enclave::Enclave;
use lattice::{
    Lattice, Rhex,
    rhex::{
        data::RhexData,
        rt_structs::scope::{RtScopeCreate, RtScopeGenesis},
    },
    usher::UsherMap,
    rhex::{
        check::CheckStatus,
        context::RhexContext,
        intent::RhexIntent,
        signature::RhexSignatureType,
    },
};
use transform::{descriptor::DescriptorAction, registry::TransformRegistry};

use crate::{
    access::KeyAccessList,
    append::store::append_disk,
    config::UsherIrohConfig,
    gossip::GossipService,
    log, query,
    server::appstate::DelayTracker,
    storage::StorageRuntime,
    swarm::SwarmRegistry,
    trans,
    usher::{check_delay, record_delay},
};

pub mod store;


pub async fn submit_query_rhex(
    remote_pk: PublicKey,
    config: &UsherIrohConfig,
    rhex: &Rhex,
    lattice: &Lattice,
    enclave: &Enclave,
    storage: &StorageRuntime,
    delay_tracker: &DelayTracker,
    access_list: &KeyAccessList,
    blob_store: &std::sync::Arc<tokio::sync::RwLock<lattice::blobstore::BlobStore>>,
) -> Result<ChatterResponse> {
    if !Rhex::is_valid_scope_name(&rhex.intent.scope) {
        return Ok(ChatterResponse {
            version: 0,
            response: ChatterResponseType::Rejected(vec![CheckStatus::InvalidScope(
                rhex.intent.scope.clone(),
            )]),
            payload: vec![],
        });
    }
    if !Rhex::is_valid_rt(&rhex.intent.rt) {
        return Ok(ChatterResponse {
            version: 0,
            response: ChatterResponseType::Rejected(vec![CheckStatus::InvalidRt(
                rhex.intent.rt.clone(),
            )]),
            payload: vec![],
        });
    }
    if !is_query(rhex) {
        return Ok(ChatterResponse {
            version: 0,
            response: ChatterResponseType::UnknownQuery(rhex.intent.rt.clone()),
            payload: vec![],
        });
    }
    if let Err(sig_err) = verify_request_author_sig(rhex, lattice.scopes.get(&rhex.intent.scope)) {
        return Ok(ChatterResponse {
            version: 0,
            response: ChatterResponseType::Rejected(vec![sig_err]),
            payload: vec![],
        });
    }
    let time = time::get_current_time();
    if access_list.is_blocked_sigil(&rhex.intent.author, time).is_some() {
        return Ok(ChatterResponse {
            version: 0,
            response: ChatterResponseType::Rejected(vec![CheckStatus::AccessDenied]),
            payload: vec![],
        });
    }
    if let Some(scope) = lattice.scopes.get(&rhex.intent.scope) {
        let access = scope.check_rt_access(rhex)?;
        if access != CheckStatus::Success {
            return Ok(ChatterResponse {
                version: 0,
                response: ChatterResponseType::Rejected(vec![access]),
                payload: vec![],
            });
        }
        if !access_list.is_whitelisted_sigil(&rhex.intent.author)
            && let Some(status) = check_delay(scope, &rhex.intent.author, &rhex.intent.rt, time, delay_tracker).await
        {
            return Ok(ChatterResponse {
                version: 0,
                response: ChatterResponseType::Rejected(vec![status]),
                payload: vec![],
            });
        }
    }
    let result = query::process_request(remote_pk, lattice, rhex, config, enclave, blob_store, storage).await?;
    record_delay(&rhex.intent.scope, &rhex.intent.author, &rhex.intent.rt, time, delay_tracker).await;
    Ok(ChatterResponse {
        version: 0,
        response: ChatterResponseType::Accepted(rhex.intent.get_hash()),
        payload: result,
    })
}

pub async fn submit_rhex(
    remote_pk: PublicKey,
    config: &UsherIrohConfig,
    rhex: &Rhex,
    lattice: &mut Lattice,
    trans_reg: &mut TransformRegistry,
    enclave: &Enclave,
    gossip: &GossipService,
    storage: &StorageRuntime,
    usher_map: &mut UsherMap,
    swarm: &SwarmRegistry,
    delay_tracker: &DelayTracker,
    access_list: &std::sync::Arc<tokio::sync::RwLock<KeyAccessList>>,
    blob_store: &std::sync::Arc<tokio::sync::RwLock<lattice::blobstore::BlobStore>>,
) -> Result<ChatterResponse> {
    if !Rhex::is_valid_scope_name(&rhex.intent.scope) {
        return Ok(ChatterResponse {
            version: 0,
            response: ChatterResponseType::Rejected(vec![CheckStatus::InvalidScope(
                rhex.intent.scope.clone(),
            )]),
            payload: vec![],
        });
    }
    if !Rhex::is_valid_rt(&rhex.intent.rt) {
        return Ok(ChatterResponse {
            version: 0,
            response: ChatterResponseType::Rejected(vec![CheckStatus::InvalidRt(
                rhex.intent.rt.clone(),
            )]),
            payload: vec![],
        });
    }
    let time = if rhex.intent.rt == "lattice:genesis" { 0 } else { time::get_current_time() };

    if is_access_request(rhex) {
        if let Err(sig_err) = verify_request_author_sig(rhex, lattice.scopes.get(&rhex.intent.scope)) {
            return Ok(ChatterResponse {
                version: 0,
                response: ChatterResponseType::Rejected(vec![sig_err]),
                payload: vec![],
            });
        }
        let self_pk = PublicKey::from_bytes(&config.usher_key)?;
        let self_sigil = enclave
            .sigil_for_iroh(&self_pk)
            .unwrap_or_else(|_| lattice::rhex::signature::sigil_bytes_for_pk(self_pk.as_bytes()));
        let mut al_guard = access_list.write().await;
        let result = crate::access::handle_access_request(
            &remote_pk,
            rhex,
            &mut al_guard,
            &config.access_list,
            &self_pk,
            &self_sigil,
        )?;
        return Ok(ChatterResponse {
            version: 0,
            response: ChatterResponseType::Accepted(rhex.intent.get_hash()),
            payload: result,
        });
    }

    if access_list.read().await.is_blocked_sigil(&rhex.intent.author, time).is_some() {
        return Ok(ChatterResponse {
            version: 0,
            response: ChatterResponseType::Rejected(vec![CheckStatus::AccessDenied]),
            payload: vec![],
        });
    }

    if is_transform_request(rhex) {
        if let Err(sig_err) = verify_request_author_sig(rhex, lattice.scopes.get(&rhex.intent.scope)) {
            return Ok(ChatterResponse {
                version: 0,
                response: ChatterResponseType::Rejected(vec![sig_err]),
                payload: vec![],
            });
        }
        let self_pk = PublicKey::from_bytes(&config.usher_key)?;
        let self_sigil = enclave
            .sigil_for_iroh(&self_pk)
            .unwrap_or_else(|_| lattice::rhex::signature::sigil_bytes_for_pk(self_pk.as_bytes()));
        let result = trans::handle_transform_request(
            rhex, config, lattice, trans_reg, blob_store, enclave, &self_sigil,
        )
        .await?;
        return Ok(ChatterResponse {
            version: 0,
            response: ChatterResponseType::Accepted(rhex.intent.get_hash()),
            payload: result,
        });
    }

    if is_swarm_request(rhex) {
        if let Err(sig_err) = verify_request_author_sig(rhex, lattice.scopes.get(&rhex.intent.scope)) {
            return Ok(ChatterResponse {
                version: 0,
                response: ChatterResponseType::Rejected(vec![sig_err]),
                payload: vec![],
            });
        }
        let self_pk = PublicKey::from_bytes(&config.usher_key)?;
        let result = crate::swarm::handle_swarm_request(
            remote_pk, rhex, config, lattice, usher_map, swarm, storage, &self_pk, enclave,
        )
        .await?;
        return Ok(ChatterResponse {
            version: 0,
            response: ChatterResponseType::Accepted(rhex.intent.get_hash()),
            payload: result,
        });
    }

    if rhex.intent.rt.starts_with("query:") || rhex.intent.rt == "swarm:node.status" {
        if !is_query(rhex) {
            return Ok(ChatterResponse {
                version: 0,
                response: ChatterResponseType::UnknownQuery(rhex.intent.rt.clone()),
                payload: vec![],
            });
        }
        if let Err(sig_err) = verify_request_author_sig(rhex, lattice.scopes.get(&rhex.intent.scope)) {
            return Ok(ChatterResponse {
                version: 0,
                response: ChatterResponseType::Rejected(vec![sig_err]),
                payload: vec![],
            });
        }
        if let Some(scope) = lattice.scopes.get(&rhex.intent.scope) {
            let access = scope.check_rt_access(rhex)?;
            if access != CheckStatus::Success {
                return Ok(ChatterResponse {
                    version: 0,
                    response: ChatterResponseType::Rejected(vec![access]),
                    payload: vec![],
                });
            }
            if let Some(status) = check_delay(scope, &rhex.intent.author, &rhex.intent.rt, time, delay_tracker).await {
                return Ok(ChatterResponse {
                    version: 0,
                    response: ChatterResponseType::Rejected(vec![status]),
                    payload: vec![],
                });
            }
        }
        let result = query::process_request(remote_pk, lattice, rhex, config, enclave, blob_store, storage).await?;
        if rhex.intent.rt == "lattice:genesis" {
        delay_tracker.write().await.clear();
    }
    record_delay(&rhex.intent.scope, &rhex.intent.author, &rhex.intent.rt, time, delay_tracker).await;

        return Ok(ChatterResponse {
            version: 0,
            response: ChatterResponseType::Accepted(rhex.intent.get_hash()),
            payload: result,
        });
    }

    let process_out = {
        let scope = lattice
            .scopes
            .get_mut(&rhex.intent.scope)
            .ok_or_else(|| anyhow!("Can't find scope."))?;

        if scope.is_mirror_only(&rhex.intent.usher, time) {
            log::warn(
                "append",
                format!(
                    "mirror usher rejected direct author submit {}:{}",
                    log::scope_label(&rhex.intent.scope),
                    rhex.intent.rt
                ),
            );
            return Ok(ChatterResponse {
                version: 0,
                response: ChatterResponseType::Rejected(vec![CheckStatus::NotUsherForThisScope]),
                payload: vec![],
            });
        }
        if !access_list.read().await.is_whitelisted_sigil(&rhex.intent.author)
            && let Some(delay_err) = check_delay(scope, &rhex.intent.author, &rhex.intent.rt, time, delay_tracker).await
        {
            log::warn(
                "append",
                format!(
                    "rejected {}:{} ({:?})",
                    log::scope_label(&rhex.intent.scope),
                    rhex.intent.rt,
                    delay_err
                ),
            );
            return Ok(ChatterResponse {
                version: 0,
                response: ChatterResponseType::Rejected(vec![delay_err]),
                payload: vec![],
            });
        }
        let is_join_claim = crate::swarm::is_swarm_join_claim_intent(&rhex.intent);
        let is_actor_usher = scope
            .ushers_at(time)
            .ok()
            .and_then(|u| u.get(&lattice::rhex::rt_structs::usher::UsherRole::Actor).map(|m| m.contains_key(&rhex.intent.usher)))
            .unwrap_or(false);
        let status = if is_join_claim {
            if !is_actor_usher {
                vec![CheckStatus::NotUsherForThisScope]
            } else if !crate::swarm::verify_inline_author_sig(rhex) {
                vec![CheckStatus::SignatureInvalid(0)]
            } else if scope.head != rhex.intent.prev {
                vec![CheckStatus::PrevHashMismatch { presented: rhex.intent.prev, expected: scope.head }]
            } else if rhex.check_curr_hash().ok() != Some(CheckStatus::Success) {
                vec![CheckStatus::Unknown]
            } else {
                vec![CheckStatus::Success]
            }
        } else {
            scope.final_check(rhex, &time)?
        };
        if (status.len() != 1) || (status[0] != CheckStatus::Success) {
            log::warn(
                "append",
                format!(
                    "rejected {}:{} ({:?})",
                    log::scope_label(&rhex.intent.scope),
                    rhex.intent.rt,
                    status
                ),
            );
            return Ok(ChatterResponse {
                version: 0,
                response: ChatterResponseType::Rejected(status),
                payload: vec![],
            });
        }
        let join_enroll = if is_join_claim {
            match crate::swarm::verify_join_claim_on_swarm(rhex, &config.scopes) {
                Ok(pair) => Some(pair),
                Err(e) => {
                    log::warn("swarm", format!("rejected join_claim: {e}"));
                    return Ok(ChatterResponse {
                        version: 0,
                        response: ChatterResponseType::Rejected(vec![CheckStatus::AccessDenied]),
                        payload: vec![],
                    });
                }
            }
        } else {
            None
        };
        scope.process_scope_changes(rhex)?;
        let mut out_follow = scope.process_scope_append(rhex)?;
        if let Some((claim, invite)) = join_enroll {
            use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
            if let Ok(pk_bytes) = URL_SAFE_NO_PAD.decode(claim.node_id.trim())
                && let Ok(arr32) = <[u8; 32]>::try_from(pk_bytes.as_slice())
                && let Ok(node_pk) = PublicKey::from_bytes(&arr32)
                && let Ok(pq_bytes) = URL_SAFE_NO_PAD.decode(claim.pq_pk_b64.trim())
            {
                let node_sigil = lattice::rhex::signature::sigil_bytes_for_pk(&pq_bytes);
                if !usher_map.contains_key(&node_pk) {
                    usher_map.insert(
                        node_pk,
                        lattice::usher::Usher::create(
                            None,
                            node_pk,
                            lattice::usher::location::UsherLocation::Unknown,
                            time,
                        ),
                    );
                    lattice::usher::map::disk_to(&config.usher_map, usher_map.clone());
                }
                let node_status = lattice::rhex::rt_structs::swarm::SwarmNodeStatus {
                    node_id: claim.node_id.clone(),
                    sigil: claim.sigil.clone(),
                    role: invite.role.clone(),
                    medium: lattice::rhex::rt_structs::swarm::StorageMedium::Disk,
                    diskless: false,
                    allocation: lattice::rhex::rt_structs::swarm::ShareAllocation::Percent { percent: 0.0 },
                    total_bytes: 0,
                    available_bytes: 0,
                    shared_quota_bytes: 0,
                    used_bytes: 0,
                    bootstrap_scope: Some(invite.swarm_scope.clone()),
                    scopes: invite.linked_scopes.clone(),
                    updated_at: time,
                };
                let _ = swarm.upsert_peer(node_pk, node_status, true).await;

                let self_pk = PublicKey::from_bytes(&config.usher_key)?;
                let mut target_scopes = vec![String::new(), invite.swarm_scope.clone()];
                for ls in invite.linked_scopes {
                    if !target_scopes.contains(&ls) {
                        target_scopes.push(ls);
                    }
                }
                for ts in target_scopes {
                    let grant_group = if ts == invite.swarm_scope {
                        "ushers".to_string()
                    } else {
                        "authors".to_string()
                    };
                    let kg = lattice::rhex::rt_structs::key::RtKeyGrant {
                        groups: vec![grant_group],
                        keys: vec![node_sigil],
                        pq_keys: vec![(node_sigil, pq_bytes.clone())],
                        eff: time,
                        exp: 1_000_000_000_000_000,
                    };
                    let kg_data = RhexData::Binary(kg.to_vec()?);
                    let mut kg_intent = RhexIntent::new();
                    kg_intent.scope = ts.clone();
                    kg_intent.usher = self_pk;
                    kg_intent.rt = "key:grant".to_string();
                    kg_intent.data_hash = Some(kg_data.get_data_hash());
                    out_follow.push(Rhex::build_with(&kg_intent, &None, &vec![], &Some(kg_data.to_vec()?)));

                    let ua = lattice::rhex::rt_structs::usher::RtUsherAssign {
                        roles: vec![
                            lattice::rhex::rt_structs::usher::UsherRole::Actor,
                            lattice::rhex::rt_structs::usher::UsherRole::Quorum,
                        ],
                        keys: vec![node_pk],
                        pq_keys: vec![(node_pk, pq_bytes.clone())],
                        eff: time,
                        exp: 1_000_000_000_000_000,
                    };
                    let ua_data = RhexData::Binary(ua.to_vec()?);
                    let mut ua_intent = RhexIntent::new();
                    ua_intent.scope = ts;
                    ua_intent.usher = self_pk;
                    ua_intent.rt = "usher:assign".to_string();
                    ua_intent.data_hash = Some(ua_data.get_data_hash());
                    out_follow.push(Rhex::build_with(&ua_intent, &None, &vec![], &Some(ua_data.to_vec()?)));
                }
                log::ok("swarm", format!("enrolled node {} via invite {}", log::short_key(&node_pk), &claim.invite_id_hex[..8]));
            }
        }
        out_follow
    };

    lattice.process_lattice_changes(rhex, &config.scopes, &config.verbose)?;

    let output: (CheckStatus, Vec<(RhexIntent, Vec<u8>)>) =
        trans::fire_transforms(rhex, trans_reg, DescriptorAction::Appending, config)?;
    if output.0 != CheckStatus::Success {
        bail!("Failed transform actions");
    }

    let encoded_len = cbor2::to_canonical_vec(rhex).map(|v| v.len() as u64).unwrap_or(0);
    if !storage.can_store(encoded_len).await {
        log::warn("storage", format!("quota exceeded on {} ({} B)", log::scope_label(&rhex.intent.scope), encoded_len));
        return Ok(ChatterResponse {
            version: 0,
            response: ChatterResponseType::Rejected(vec![CheckStatus::Unknown]),
            payload: vec![],
        });
    }
    if storage.config.medium == lattice::rhex::rt_structs::swarm::StorageMedium::Disk {
        append_disk(rhex, &config.scopes).await?;
    }
    let rec_key = rhex.curr.map(|h| format!("{}:{}", rhex.intent.scope, hex::encode(h)));
    let rec_bytes = cbor2::to_canonical_vec(rhex).unwrap_or_default();
    storage.record_write(rec_key, rec_bytes).await;
    let mut final_head = rhex.curr.unwrap();
    {
        let scope = lattice.scopes.get_mut(&rhex.intent.scope).unwrap();
        scope.head = Some(final_head);
    }
    if rhex.intent.rt == "lattice:genesis" {
        delay_tracker.write().await.clear();
    }
    record_delay(&rhex.intent.scope, &rhex.intent.author, &rhex.intent.rt, time, delay_tracker).await;
    log::ok(
        "append",
        format!(
            "{} {} -> {}",
            log::scope_label(&rhex.intent.scope),
            rhex.intent.rt,
            log::short_hash(&final_head)
        ),
    );

    let self_key = PublicKey::from_bytes(&config.usher_key)?;
    if let Err(e) = gossip.announce_head(rhex, self_key).await {
        log::warn(
            "gossip",
            format!("broadcast {} failed: {e}", log::scope_label(&rhex.intent.scope)),
        );
    }

    // Execute outbound records/intents emitted by `Appending` transforms (depth-1, no recursion).
    for (mut out_intent, out_data) in output.1 {
        let target_head = lattice
            .scopes
            .get(&out_intent.scope)
            .and_then(|sc| sc.head);
        if out_intent.prev.is_none() {
            out_intent.prev = target_head;
        }
        let self_sigil = enclave
            .sigil_for_iroh(&self_key)
            .unwrap_or_else(|_| lattice::rhex::signature::sigil_bytes_for_pk(self_key.as_bytes()));
        let author_sigil = if enclave.sigils.contains_key(&out_intent.author) {
            out_intent.author
        } else {
            self_sigil
        };
        out_intent.author = author_sigil;
        out_intent.usher = self_key;
        let data_opt = if out_data.is_empty() { None } else { Some(out_data) };
        let mut t_rhex = Rhex::build_with(&out_intent, &None, &vec![], &data_opt);
        let t_scope = lattice.scopes.get(&t_rhex.intent.scope);
        sign_and_finalize_as_usher_with_author(&mut t_rhex, t_scope, enclave, author_sigil, self_key, config)?;
        let t_time = time::get_current_time();
        let t_head = {
            let Some(sc) = lattice.scopes.get_mut(&t_rhex.intent.scope) else {
                continue;
            };
            let st = sc.final_check(&t_rhex, &t_time)?;
            if st.len() != 1 || st[0] != CheckStatus::Success {
                log::warn("transform", format!("outbound intent rejected: {:?}", st));
                continue;
            }
            sc.process_scope_changes(&t_rhex)?;
            let _ = sc.process_scope_append(&t_rhex)?;
            let h = t_rhex.curr.unwrap();
            sc.head = Some(h);
            if t_rhex.intent.scope == rhex.intent.scope {
                final_head = h;
            }
            h
        };
        lattice.process_lattice_changes(&t_rhex, &config.scopes, &config.verbose)?;
        let t_bytes = cbor2::to_canonical_vec(&t_rhex).unwrap_or_default();
        if !storage.can_store(t_bytes.len() as u64).await {
            log::warn("storage", format!("quota exceeded on transform outbound {}", log::scope_label(&t_rhex.intent.scope)));
            continue;
        }
        if storage.config.medium == lattice::rhex::rt_structs::swarm::StorageMedium::Disk {
            append_disk(&t_rhex, &config.scopes).await?;
        }
        storage.record_write(Some(format!("{}:{}", t_rhex.intent.scope, hex::encode(t_head))), t_bytes).await;
        let _ = gossip.announce_head(&t_rhex, self_key).await;
        log::ok(
            "transform",
            format!(
                "{} {} (transform) -> {}",
                log::scope_label(&t_rhex.intent.scope),
                t_rhex.intent.rt,
                log::short_hash(&t_head)
            ),
        );
    }

    // Handle follow-up records generated by `process_scope_append` (e.g. `scope:create`
    // birthed from a valid `scope:request`), signed by this usher acting as author/usher/quorum.
    for mut follow_rhex in process_out {
        follow_rhex.intent.prev = lattice
            .scopes
            .get(&follow_rhex.intent.scope)
            .and_then(|sc| sc.head)
            .or(Some(final_head));
        let f_scope = lattice.scopes.get(&follow_rhex.intent.scope);
        sign_and_finalize_as_usher(&mut follow_rhex, f_scope, enclave, config)?;

        let follow_time = time::get_current_time();
        {
            let scope = lattice
                .scopes
                .get_mut(&follow_rhex.intent.scope)
                .ok_or_else(|| anyhow!("Can't find parent scope for follow-up record."))?;
            let status = scope.final_check(&follow_rhex, &follow_time)?;
            if status.len() != 1 || status[0] != CheckStatus::Success {
                bail!("Follow-up record rejected: {:?}", status);
            }
            scope.process_scope_changes(&follow_rhex)?;
            let _ = scope.process_scope_append(&follow_rhex)?;
            final_head = follow_rhex.curr.unwrap();
            scope.head = Some(final_head);
        }

        lattice.process_lattice_changes(&follow_rhex, &config.scopes, &config.verbose)?;
        if storage.config.medium == lattice::rhex::rt_structs::swarm::StorageMedium::Disk {
            append_disk(&follow_rhex, &config.scopes).await?;
        }
        log::ok(
            "append",
            format!(
                "{} {} (auto) -> {}",
                log::scope_label(&follow_rhex.intent.scope),
                follow_rhex.intent.rt,
                log::short_hash(&final_head)
            ),
        );

        if let Err(e) = gossip.announce_head(&follow_rhex, self_key).await {
            log::warn(
                "gossip",
                format!(
                    "broadcast follow-up {} failed: {e}",
                    log::scope_label(&follow_rhex.intent.scope)
                ),
            );
        }

        // If `scope:create` just birthed a new sub-scope, initialize that sub-scope with
        // `scope:genesis` reiterating the creator and ushers from `scope:create`.
        if follow_rhex.intent.rt == "scope:create" {
            if let Ok(RhexData::Binary(bytes)) = RhexData::from_slice(&follow_rhex.data) {
                if let Ok(sc) = RtScopeCreate::from_slice(&bytes) {
                    let usher_list: Vec<String> = sc.ushers.iter().map(log::short_key).collect();
                    let genesis_payload = RtScopeGenesis {
                        desc: format!(
                            "scope={} creator={} ushers=[{}]",
                            sc.scope,
                            lattice::rhex::signature::format_sigil(&sc.creator),
                            usher_list.join(", ")
                        ),
                        parent_create_hash: follow_rhex.curr,
                        parent_at: follow_rhex.context.as_ref().map(|c| c.at),
                    };
                    let genesis_data = RhexData::Json(genesis_payload.to_vec()?);
                    let mut g_intent = RhexIntent::new();
                    g_intent.prev = None;
                    g_intent.scope = sc.scope.clone();
                    let self_sigil = enclave
                        .sigil_for_iroh(&self_key)
                        .unwrap_or_else(|_| lattice::rhex::signature::sigil_bytes_for_pk(self_key.as_bytes()));
                    g_intent.author = if enclave.sigils.contains_key(&sc.creator) {
                        sc.creator
                    } else {
                        self_sigil
                    };
                    g_intent.usher = self_key;
                    g_intent.rt = "scope:genesis".to_string();
                    g_intent.schema = Some("lattice://schema.scope.genesis/@0".to_string());
                    g_intent.data_hash = Some(genesis_data.get_data_hash());

                    let mut genesis_rhex = Rhex::build_with(
                        &g_intent,
                        &None,
                        &vec![],
                        &Some(genesis_data.to_vec()?),
                    );
                    let g_scope = lattice.scopes.get(&genesis_rhex.intent.scope);
                    sign_and_finalize_as_usher_with_author(&mut genesis_rhex, g_scope, enclave, g_intent.author, self_key, config)?;

                    if let Some(sub_scope) = lattice.scopes.get_mut(&sc.scope) {
                        sub_scope.process_scope_changes(&genesis_rhex)?;
                        let g_head = genesis_rhex.curr.unwrap();
                        sub_scope.head = Some(g_head);
                        if storage.config.medium == lattice::rhex::rt_structs::swarm::StorageMedium::Disk {
                            append_disk(&genesis_rhex, &config.scopes).await?;
                        }
                        log::ok(
                            "append",
                            format!(
                                "{} scope:genesis (auto) -> {}",
                                log::scope_label(&sc.scope),
                                log::short_hash(&g_head)
                            ),
                        );
                        if let Err(e) = gossip.announce_head(&genesis_rhex, self_key).await {
                            log::warn("gossip", format!("broadcast {} genesis failed: {e}", sc.scope));
                        }
                    }
                }
            }
        }

    }

    Ok(ChatterResponse {
        version: 0,
        response: ChatterResponseType::Appended {
            scope: rhex.intent.scope.clone(),
            final_hash: final_head,
        },
        payload: vec![],
    })
}

fn sign_and_finalize_as_usher(
    rhex: &mut Rhex,
    scope: Option<&lattice::scope::Scope>,
    enclave: &Enclave,
    config: &UsherIrohConfig,
) -> Result<()> {
    let usher_key = rhex.intent.usher;
    if let Ok(sigil) = enclave.sigil_for_iroh(&usher_key) {
        rhex.intent.author = sigil;
    }

    let author_hash = rhex.get_hash(RhexSignatureType::Author);
    let (is_pq, pk_bytes, author_sig) = enclave.sign_agile(&usher_key, &author_hash)?;
    rhex.sigs.push(crate::usher::sign::make_agile_sig(
        scope,
        &rhex.intent.rt,
        is_pq,
        pk_bytes,
        author_sig,
        RhexSignatureType::Author,
    ));

    let at = time::get_current_time();
    rhex.context = Some(RhexContext { at, s: config.build_context_spatial() });

    let usher_hash = rhex.get_hash(RhexSignatureType::Usher);
    let (is_pq, pk_bytes, usher_sig) = enclave.sign_agile(&usher_key, &usher_hash)?;
    rhex.sigs.push(crate::usher::sign::make_agile_sig(
        scope,
        &rhex.intent.rt,
        is_pq,
        pk_bytes,
        usher_sig,
        RhexSignatureType::Usher,
    ));

    let quorum_hash = rhex.get_hash(RhexSignatureType::Quorum(at));
    let (is_pq, pk_bytes, quorum_sig) = enclave.sign_agile(&usher_key, &quorum_hash)?;
    rhex.sigs.push(crate::usher::sign::make_agile_sig(
        scope,
        &rhex.intent.rt,
        is_pq,
        pk_bytes,
        quorum_sig,
        RhexSignatureType::Quorum(at),
    ));

    rhex.finalize()?;
    Ok(())
}

fn is_transform_request(rhex: &Rhex) -> bool {
    matches!(
        rhex.intent.rt.as_str(),
        "request:transform.install" | "request:transform.unload" | "request:transform.list"
    )
}

fn is_access_request(rhex: &Rhex) -> bool {
    matches!(
        rhex.intent.rt.as_str(),
        "request:access.block"
            | "request:access.unblock"
            | "request:access.whitelist"
            | "request:access.unwhitelist"
            | "request:access.list"
    )
}

fn is_swarm_request(rhex: &Rhex) -> bool {
    matches!(
        rhex.intent.rt.as_str(),
        "request:swarm.join" | "request:swarm.nodes" | "request:swarm.approve" | "request:swarm.kick"
    )
}

fn is_query(rhex: &Rhex) -> bool {
    let query_types = [
        "query:rhex",
        "query:data",
        "query:policy",
        "query:head",
        "query:heads",
        "query:lineage",
        "query:blob.token",
        "query:blob",
        "swarm:node.status",
    ];
    query_types.contains(&rhex.intent.rt.as_str())
}

fn sign_and_finalize_as_usher_with_author(
    rhex: &mut Rhex,
    scope: Option<&lattice::scope::Scope>,
    enclave: &Enclave,
    author_sigil: [u8; 10],
    usher_key: PublicKey,
    config: &UsherIrohConfig,
) -> Result<()> {
    let author_hash = rhex.get_hash(RhexSignatureType::Author);
    let (a_pq, a_pk, author_sig) = enclave.sign_agile_sigil(&author_sigil, &author_hash)?;
    rhex.sigs.push(crate::usher::sign::make_agile_sig(
        scope,
        &rhex.intent.rt,
        a_pq,
        a_pk,
        author_sig,
        RhexSignatureType::Author,
    ));

    let at = time::get_current_time();
    rhex.context = Some(RhexContext { at, s: config.build_context_spatial() });

    let usher_hash = rhex.get_hash(RhexSignatureType::Usher);
    let (u_pq, u_pk, usher_sig) = enclave.sign_agile(&usher_key, &usher_hash)?;
    rhex.sigs.push(crate::usher::sign::make_agile_sig(
        scope,
        &rhex.intent.rt,
        u_pq,
        u_pk,
        usher_sig,
        RhexSignatureType::Usher,
    ));

    let quorum_hash = rhex.get_hash(RhexSignatureType::Quorum(at));
    let (q_pq, q_pk, quorum_sig) = enclave.sign_agile(&usher_key, &quorum_hash)?;
    rhex.sigs.push(crate::usher::sign::make_agile_sig(
        scope,
        &rhex.intent.rt,
        q_pq,
        q_pk,
        quorum_sig,
        RhexSignatureType::Quorum(at),
    ));

    rhex.finalize()?;
    Ok(())
}

fn verify_request_author_sig(
    rhex: &Rhex,
    scope: Option<&lattice::scope::Scope>,
) -> std::result::Result<(), CheckStatus> {
    let author_sigs = rhex
        .get_sigs(&RhexSignatureType::Author)
        .unwrap_or_default();
    if author_sigs.is_empty() {
        return Err(CheckStatus::SignatureInvalid(0));
    }
    let sig_hash = rhex.get_hash(RhexSignatureType::Author);
    for (idx, sig) in author_sigs.iter().enumerate() {
        let valid = if let Some(sc) = scope {
            sc.resolve_sig_pk_and_bytes(sig, rhex).is_some_and(|(sigil, _, pk_bytes)| {
                sigil == rhex.intent.author
                    && sig.validate_with_pq_bytes(&sig_hash, &pk_bytes).unwrap_or(false)
            })
        } else {
            sig.pk.sigil_id_bytes() == Some(rhex.intent.author)
                && sig.validate(&sig_hash).unwrap_or(false)
        };
        if valid {
            return Ok(());
        }
        if idx == 0 {
            return Err(CheckStatus::SignatureInvalid(0));
        }
    }
    Err(CheckStatus::SignatureInvalid(0))
}
