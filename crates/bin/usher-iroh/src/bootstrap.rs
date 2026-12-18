use lattice::util::log;
use anyhow::{Result, bail};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use lattice::comms::chatter::{ChatterRequest, ChatterRequestType, ChatterResponseType};
use iroh::{Endpoint, PublicKey};
use key::enclave::Enclave;
use lattice::{
    Rhex,
    rhex::{
        data::RhexData,
        intent::RhexIntent,
        rt_structs::{
            data::RtRecordData,
            swarm::SwarmBootstrapConfig,
        },
        signature::{RhexSignature, RhexSignatureType},
    },
    usher::UsherMap,
};

use crate::{config::UsherIrohConfig};

/// Pulls trusted (and optionally encrypted `record:data`) configuration records
/// from `config.bootstrap_scope` via `config.bootstrap_usher` or known `usher_map` peers.
pub async fn pull_bootstrap_config(
    config: &UsherIrohConfig,
    endpoint: &Endpoint,
    enclave: &Enclave,
    usher_map: &UsherMap,
    self_pk: &PublicKey,
) -> Result<Option<SwarmBootstrapConfig>> {
    let Some(scope_name) = config
        .bootstrap_scope
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return Ok(None);
    };

    let target_usher = resolve_bootstrap_usher(config, usher_map, self_pk)?;
    log::info(
        "bootcfg",
        format!(
            "pulling trusted config from scope '{}' via {}",
            scope_name,
            log::short_key(&target_usher)
        ),
    );

    let mut intent = RhexIntent::new();
    intent.scope = scope_name.to_string();
    let self_sigil = enclave
        .sigil_for_iroh(self_pk)
        .unwrap_or_else(|_| lattice::rhex::signature::sigil_bytes_for_pk(self_pk.as_bytes()));
    intent.author = self_sigil;
    intent.usher = target_usher;
    intent.rt = "query:rhex".to_string();

    let mut req_rhex = Rhex::build_with(&intent, &None, &vec![], &None);
    let sig_hash = req_rhex.get_hash(RhexSignatureType::Author);
    let (is_pq, pk_bytes, sig) = enclave.sign_agile(self_pk, &sig_hash)?;
    req_rhex.sigs.push(RhexSignature::from_agile_inline(
        is_pq,
        pk_bytes,
        sig,
        RhexSignatureType::Author,
    ));

    let req = ChatterRequest {
        version: 0,
        address: target_usher,
        request: ChatterRequestType::Submit(req_rhex),
    };

    let responses = lattice::comms::submit::submit_with_endpoint(endpoint, vec![req]).await?;
    let Some(first) = responses.first() else {
        log::warn("bootcfg", "empty response from bootstrap usher");
        return Ok(None);
    };

    if let ChatterResponseType::Rejected(status) = &first.response {
        bail!("Bootstrap scope request rejected: {:?}", status);
    }

    let mut latest_config: Option<SwarmBootstrapConfig> = None;
    for record in &first.payload {
        if record.intent.scope != scope_name {
            continue;
        }
        // Verify author signature is present on the pulled config record
        if record.get_sigs(&RhexSignatureType::Author).map(|v| v.is_empty()).unwrap_or(true) {
            log::warn(
                "bootcfg",
                format!(
                    "skipping unsigned config record {}",
                    record.curr.map(|h| log::short_hash(&h)).unwrap_or_default()
                ),
            );
            continue;
        }

        if record.intent.rt == "record:data" {
            match RtRecordData::from_raw_rhex_data(&record.data) {
                Ok(rd) => {
                    let was_encrypted = rd.is_encrypted();
                    match rd.decrypt_with_enclave(enclave, Some(scope_name)) {
                        Ok((dec_pk, json_val)) => {
                            if let Ok(cfg) = serde_json::from_value::<SwarmBootstrapConfig>(json_val) {
                                let signer = dec_pk
                                    .map(|p| log::short_key(&p))
                                    .unwrap_or_else(|| "plaintext".to_string());
                                log::ok(
                                    "bootcfg",
                                    format!(
                                        "loaded {} config from '{}' (key {})",
                                        if was_encrypted { "encrypted" } else { "plain" },
                                        scope_name,
                                        signer
                                    ),
                                );
                                latest_config = Some(cfg);
                            }
                        }
                        Err(e) => {
                            log::warn("bootcfg", format!("could not decrypt record:data: {e}"));
                        }
                    }
                }
                Err(e) => {
                    log::warn("bootcfg", format!("invalid record:data payload: {e}"));
                }
            }
        } else if record.intent.rt == "swarm:config" {
            if let Ok(RhexData::Binary(bytes)) = RhexData::from_slice(&record.data) {
                if let Ok(cfg) = cbor2::from_slice::<SwarmBootstrapConfig>(&bytes) {
                    latest_config = Some(cfg);
                }
            }
        }
    }

    Ok(latest_config)
}

fn resolve_bootstrap_usher(
    config: &UsherIrohConfig,
    usher_map: &UsherMap,
    self_pk: &PublicKey,
) -> Result<PublicKey> {
    if let Some(b64) = &config.bootstrap_usher {
        let trimmed = b64.trim();
        if !trimmed.is_empty() {
            let bytes: [u8; 32] = URL_SAFE_NO_PAD
                .decode(trimmed)?
                .try_into()
                .map_err(|_| anyhow::anyhow!("bootstrap_usher must decode to 32 bytes"))?;
            return Ok(PublicKey::from_bytes(&bytes)?);
        }
    }
    if let Some(peer) = usher_map.keys().find(|k| *k != self_pk) {
        return Ok(*peer);
    }
    Ok(*self_pk)
}

/// Pulls `scope_name` from `target_usher`, verifies our key's spot/membership in the scope,
/// and rehydrates the local scope cache (`scopes/<scope>/` and `.rchain`).
pub async fn verify_and_rehydrate_scope(
    config: &UsherIrohConfig,
    endpoint: &Endpoint,
    enclave: &Enclave,
    usher_map: &UsherMap,
    self_pk: &PublicKey,
    scope_name: &str,
) -> Result<Option<lattice::scope::Scope>> {
    let target_usher = resolve_bootstrap_usher(config, usher_map, self_pk)?;
    if target_usher == *self_pk {
        return Ok(None);
    }

    log::info(
        "rehydrate",
        format!(
            "verifying & rehydrating scope '{}' from {}",
            log::scope_label(scope_name),
            log::short_key(&target_usher)
        ),
    );

    let mut intent = RhexIntent::new();
    intent.scope = scope_name.to_string();
    let self_sigil = enclave
        .sigil_for_iroh(self_pk)
        .unwrap_or_else(|_| lattice::rhex::signature::sigil_bytes_for_pk(self_pk.as_bytes()));
    intent.author = self_sigil;
    intent.usher = target_usher;
    intent.rt = "query:rhex".to_string();

    let mut req_rhex = Rhex::build_with(&intent, &None, &vec![], &None);
    let sig_hash = req_rhex.get_hash(RhexSignatureType::Author);
    let (is_pq, pk_bytes, sig) = enclave.sign_agile(self_pk, &sig_hash)?;
    req_rhex.sigs.push(RhexSignature::from_agile_inline(
        is_pq,
        pk_bytes,
        sig,
        RhexSignatureType::Author,
    ));

    let req = ChatterRequest {
        version: 0,
        address: target_usher,
        request: ChatterRequestType::Submit(req_rhex),
    };

    let responses = lattice::comms::submit::submit_with_endpoint(endpoint, vec![req]).await?;
    let Some(first) = responses.first() else {
        bail!("Empty response while rehydrating scope '{scope_name}'");
    };
    if let ChatterResponseType::Rejected(st) = &first.response {
        bail!("Scope rehydrate rejected: {:?}", st);
    }

    let records = &first.payload;
    if records.is_empty() {
        log::warn("rehydrate", format!("scope '{}' returned 0 records", log::scope_label(scope_name)));
        return Ok(None);
    }

    let mut scope_obj = lattice::scope::Scope::new_with_sigil(&scope_name.to_string(), records[0].intent.author, &records[0].intent.usher)?;
    let mut found_self = false;
    for rec in records {
        if rec.intent.author == self_sigil || rec.intent.usher == *self_pk {
            found_self = true;
        }
        let _ = scope_obj.process_scope_changes(rec);
        scope_obj.head = rec.curr;
    }

    // Check memberships & ushers in the reconstructed Scope
    if scope_obj.memberships.keys().any(|(s, _)| *s == self_sigil)
        || scope_obj
            .ushers
            .values()
            .any(|m| m.contains_key(self_pk))
    {
        found_self = true;
    }

    if !Rhex::is_valid_scope_name(scope_name) {
        bail!("Invalid scope name '{scope_name}'");
    }
    let scope_dir_name = if scope_name.is_empty() { "-root-" } else { scope_name };
    let scope_dir = format!("{}{}/", config.scopes, scope_dir_name);
    Rhex::chain_to_disk(&scope_dir, records)?;
    let rchain_bytes = cbor2::to_canonical_vec(records)?;
    std::fs::write(format!("{}{}.rchain", config.scopes, scope_dir_name), rchain_bytes)?;

    log::ok(
        "rehydrate",
        format!(
            "scope '{}' cached ({} record(s), key_verified={})",
            log::scope_label(scope_name),
            records.len(),
            found_self
        ),
    );
    Ok(Some(scope_obj))
}

/// Directly pulls the root (`""`) scope chain from `--bootstrap-usher` using `query:rhex`
/// (never `query:heads` or `swarm:node.status`), applies and persists records locally,
/// and returns the root `genesis_hash` so the node can subscribe to the namespaced gossip topic.
pub async fn bootstrap_root_from_usher(
    config: &UsherIrohConfig,
    endpoint: &Endpoint,
    appstate: &crate::server::appstate::AppState,
    self_pk: &PublicKey,
) -> Result<Option<[u8; 32]>> {
    let Some(bu_str) = config
        .bootstrap_usher
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return Ok(None);
    };
    let raw = URL_SAFE_NO_PAD
        .decode(bu_str)
        .map_err(|e| anyhow::anyhow!("Invalid --bootstrap-usher base64: {e}"))?;
    let arr: [u8; 32] = raw
        .try_into()
        .map_err(|_| anyhow::anyhow!("--bootstrap-usher must decode to 32 bytes"))?;
    let target_usher = PublicKey::from_bytes(&arr)?;
    if &target_usher == self_pk {
        return Ok(None);
    }

    let self_sigil = {
        let enc = appstate.enclave.read().await;
        enc.sigil_for_iroh(self_pk)
            .unwrap_or_else(|_| lattice::rhex::signature::sigil_bytes_for_pk(self_pk.as_bytes()))
    };

    let req_struct = lattice::rhex::rt_structs::request::RtRequestRhex {
        identifiers: vec![],
        include_data: Some(true),
        max_inline_bytes: None,
    };
    let q_data = RhexData::Binary(req_struct.to_vec()?);
    let mut intent = RhexIntent::new();
    intent.scope = String::new();
    intent.author = self_sigil;
    intent.usher = target_usher;
    intent.rt = "query:rhex".to_string();
    intent.data_hash = Some(q_data.get_data_hash());

    let mut req_rhex = Rhex::build_with(&intent, &None, &vec![], &Some(q_data.to_vec()?));
    {
        let enc = appstate.enclave.read().await;
        let sig_hash = req_rhex.get_hash(RhexSignatureType::Author);
        let (is_pq, pk_bytes, sig) = enc.sign_agile(self_pk, &sig_hash)?;
        req_rhex.sigs.push(RhexSignature::from_agile_inline(
            is_pq,
            pk_bytes,
            sig,
            RhexSignatureType::Author,
        ));
    }

    log::info(
        "bootstrap",
        format!("pulling root scope (-root-) via query:rhex from {}", log::short_key(&target_usher)),
    );

    let req = ChatterRequest {
        version: 0,
        address: target_usher,
        request: ChatterRequestType::Submit(req_rhex),
    };
    let responses = lattice::comms::submit::submit_with_endpoint(endpoint, vec![req]).await?;
    let Some(first) = responses.first() else {
        bail!("Empty response to root query:rhex from {}", log::short_key(&target_usher));
    };
    if let ChatterResponseType::Rejected(status) = &first.response {
        bail!("Root query:rhex rejected by {}: {:?}", log::short_key(&target_usher), status);
    }
    log::debug(
        config.verbose,
        "bootstrap",
        format!(
            "response from {}: {:?}, payload={} record(s)",
            log::short_key(&target_usher),
            first.response,
            first.payload.len()
        ),
    );
    if first.payload.is_empty() {
        log::warn("bootstrap", format!("{} returned 0 records for -root-", log::short_key(&target_usher)));
        return Ok(None);
    }

    let mut applied = 0usize;
    for rhex in &first.payload {
        log::debug(
            config.verbose,
            "bootstrap",
            format!(
                "rx rhex scope='{}' rt='{}' prev={} curr={}",
                log::scope_label(&rhex.intent.scope),
                rhex.intent.rt,
                rhex.intent.prev.map(|h| log::short_hash(&h)).unwrap_or_else(|| "none".to_string()),
                rhex.curr.map(|h| log::short_hash(&h)).unwrap_or_else(|| "none".to_string()),
            ),
        );
        if !rhex.intent.scope.is_empty() {
            continue;
        }
        let check_time = rhex.context.as_ref().map(|c| c.at).unwrap_or(0);
        let mut lattice = appstate.lattice.write().await;

        if rhex.intent.rt == "lattice:genesis" {
            if let Some(root) = lattice.scopes.get("")
                && root.head.is_some()
            {
                log::debug(config.verbose, "bootstrap", "skipping lattice:genesis (root head already present)");
                continue;
            }
            lattice.process_lattice_changes(rhex, &config.scopes, &config.verbose)?;
            if let Some(root) = lattice.scopes.get_mut("") {
                root.head = rhex.curr;
                root.updated = check_time;
            }
            drop(lattice);
            crate::append::store::append_disk(rhex, &config.scopes).await?;
            applied += 1;
            continue;
        }

        let Some(scope) = lattice.scopes.get_mut("") else {
            log::debug(config.verbose, "bootstrap", format!("skipping '{}' (root scope missing after genesis)", rhex.intent.rt));
            continue;
        };
        if rhex.curr.is_some() && scope.head == rhex.curr {
            continue;
        }
        if rhex.intent.prev != scope.head {
            log::debug(
                config.verbose,
                "bootstrap",
                format!(
                    "skipping '{}' (prev={} != local head={})",
                    rhex.intent.rt,
                    rhex.intent.prev.map(|h| log::short_hash(&h)).unwrap_or_else(|| "none".to_string()),
                    scope.head.map(|h| log::short_hash(&h)).unwrap_or_else(|| "none".to_string()),
                ),
            );
            continue;
        }
        let status = scope.final_check(rhex, &check_time)?;
        if status.len() != 1 || status[0] != lattice::rhex::check::CheckStatus::Success {
            bail!(
                "Root bootstrap rejected `{}`: {:?}",
                rhex.intent.rt,
                status
            );
        }
        scope.process_scope_changes(rhex)?;
        scope.head = rhex.curr;
        scope.updated = check_time;
        drop(lattice);
        crate::append::store::append_disk(rhex, &config.scopes).await?;
        applied += 1;
    }

    let root_gh = appstate
        .lattice
        .read()
        .await
        .scopes
        .get("")
        .and_then(|s| s.genesis_hash);
    if root_gh.is_some() {
        appstate.gossip.set_genesis_hash(root_gh).await;
    }
    log::ok(
        "bootstrap",
        format!(
            "synced {applied} root record(s) from {} (genesis={})",
            log::short_key(&target_usher),
            root_gh.map(|h| log::short_hash(&h)).unwrap_or_else(|| "none".to_string())
        ),
    );
    Ok(root_gh)
}
