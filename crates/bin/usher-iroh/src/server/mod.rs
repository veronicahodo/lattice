use std::sync::Arc;

use anyhow::Result;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use lattice::iam::{IAm, location::IAmLocation};
use iroh::{Endpoint, PublicKey, endpoint::presets::N0};
use lattice::usher::{Usher, UsherMap, location::UsherLocation, map};
use lattice::util::log;
use tokio::sync::RwLock;
use transform::registry::TransformRegistry;

use crate::{
    access::KeyAccessList,
    bootstrap,
    config::UsherIrohConfig,
    gossip::GossipService,
    server::{
        address::{get_addresses, socket_addrs_to_ip_bytes},
        appstate::AppState,
        connection::RhexHandler,
        init::{init_enclave, init_lattice, init_resource},
    },
    storage::{StorageRuntime, format_bytes},
    swarm::{self, SwarmRegistry},
};

pub mod address;
pub mod appstate;
pub mod blob_handler;
pub mod connection;
pub mod init;
pub mod process;
pub mod rebuild;

pub const PROTOCOL_ALPN: &[u8] = b"rhex-exchange/v1";

pub async fn run(config: Arc<UsherIrohConfig>) -> Result<()> {
    if config.auto_approve {
        let b = config.bind.trim();
        let is_loopback = b == "127.0.0.1" || b == "::1" || b == "localhost";
        if !is_loopback {
            anyhow::bail!(
                "Refusing to start with auto_approve=true on non-loopback bind '{}';                  use explicit swarm approvals or bind to 127.0.0.1 with --unsafe-dev-auto-approve",
                config.bind
            );
        }
        log::warn("security", "UNSAFE DEV MODE: auto_approve is enabled on loopback listener");
    }
    // Initialize directories & .cbor stores
    init::ensure_node_dirs(&config)?;
    let mut trans_registry = if config.enable_transforms {
        init_resource(
            &config.trans_registry,
            "transform registry",
            config.verbose,
            || TransformRegistry::new().to_file(&config.trans_registry),
            || TransformRegistry::from_file(&config.trans_registry, &config.trans_store),
        )?
    } else {
        log::debug(config.verbose, "transform", "transforms disabled on this node (enable_transforms=false)");
        TransformRegistry::new()
    };
    let lattice = init_lattice(&config, &trans_registry)?;
    let usher_map = init_resource(
        &config.usher_map,
        "usher map",
        config.verbose,
        || Ok(map::disk_to(&config.usher_map, UsherMap::new())),
        || Ok(lattice::usher::map::disk_from(&config.usher_map)),
    )?;
    let mut iam = init_resource(
        &config.i_am,
        "I Am",
        config.verbose,
        || IAm::new().disk_to(&config.i_am),
        || IAm::disk_from(&config.i_am),
    )?;
    let pk = PublicKey::from_bytes(&config.usher_key)?;
    iam.add(&pk, None, IAmLocation::Local);

    let enclave = init_enclave(&config, &iam)?;
    log::register_enclave_sigils(&enclave);
    let secret = enclave.export(&pk)?;

    let storage = StorageRuntime::init(config.storage_share.clone(), &config.scopes);
    {
        let m = storage.metrics.read().await;
        log::ok(
            "storage",
            format!(
                "medium={:?} diskless={} quota={} / total={} (used={})",
                m.medium,
                m.diskless,
                format_bytes(m.shared_quota_bytes),
                format_bytes(m.total_bytes),
                format_bytes(m.used_bytes)
            ),
        );
    }

    // Set up listener & gossip
    let secret_for_gossip = secret.clone();
    let alpns = vec![
        PROTOCOL_ALPN.to_vec(),
        lattice::comms::BLOB_PROTOCOL.to_vec(),
        iroh_gossip::ALPN.to_vec(),
    ];
    let bind_ip: std::net::IpAddr = config
        .bind
        .trim()
        .parse()
        .unwrap_or(std::net::IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED));
    let endpoint = if bind_ip.is_loopback() {
        let sock_addr = std::net::SocketAddr::new(bind_ip, config.port);
        log::info(
            "net",
            format!("loopback bind ({sock_addr}) — public relays & DNS discovery disabled"),
        );
        Endpoint::builder(iroh::endpoint::presets::Minimal)
            .clear_ip_transports()
            .bind_addr(sock_addr)?
            .secret_key(secret)
            .alpns(alpns)
            .bind()
            .await?
    } else {
        Endpoint::builder(N0)
            .secret_key(secret)
            .alpns(alpns)
            .bind()
            .await?
    };
    let addr = endpoint.addr();
    let addr_string = get_addresses(addr.ip_addrs().collect());
    let _ips = socket_addrs_to_ip_bytes(addr.ip_addrs());
    log::ok(
        "net",
        format!(
            "endpoint {} ({}) [{}]",
            log::short_key(&addr.id),
            URL_SAFE_NO_PAD.encode(addr.id.as_bytes()),
            addr_string
        ),
    );

    // Pull trusted (encrypted `record:data`) configuration from bootstrap scope if configured
    match bootstrap::pull_bootstrap_config(&config, &endpoint, &enclave, &usher_map, &pk).await {
        Ok(Some(boot_cfg)) => {
            if let Some(share_cfg) = boot_cfg.storage_share {
                storage.reconfigure(share_cfg).await;
                let m = storage.metrics.read().await;
                log::ok(
                    "bootcfg",
                    format!(
                        "applied storage share: medium={:?} quota={}",
                        m.medium,
                        format_bytes(m.shared_quota_bytes)
                    ),
                );
            }
        }
        Ok(None) => {}
        Err(e) => {
            log::warn("bootcfg", format!("bootstrap scope pull failed: {e}"));
        }
    }

    let gossip = GossipService::spawn(endpoint.clone());
    let blob_quota = storage.metrics.read().await.shared_quota_bytes;
    let blob_store = Arc::new(RwLock::new(lattice::blobstore::BlobStore::open(&config.scopes, blob_quota)?));
    let lattice_arc = Arc::new(RwLock::new(lattice));
    let blob_sync = crate::gossip::blob_sync::BlobSyncQueue::spawn(
        endpoint.clone(),
        Arc::clone(&lattice_arc),
        Arc::clone(&blob_store),
        Arc::clone(&config),
    );

    // Mount configured transforms only when transforms are enabled
    if config.enable_transforms {
    for tm in &config.transforms {
        let mount = if tm.mount.trim().is_empty() { "" } else { tm.mount.trim() };
        let full_path = format!("{}{}.trans", config.trans_store, tm.name);
        match transform::package::TransformPackage::disk_get(full_path) {
            Ok(pkg) => {
                if let Some(exp) = tm.expected_hash.as_deref().filter(|h| !h.trim().is_empty()) {
                    if hex::encode(pkg.descriptor.hash) != exp.trim().to_lowercase() {
                        log::warn("transform", format!("skipping '{}': expected_hash mismatch", tm.name));
                        continue;
                    }
                }
                let self_sigil = enclave
                    .sigil_for_iroh(&pk)
                    .unwrap_or_else(|_| lattice::rhex::signature::sigil_bytes_for_pk(pk.as_bytes()));
                if let Err(e) = crate::trans::verify_package_trust(&pkg, &config, Some((&enclave, &self_sigil)), None) {
                    log::warn("transform", format!("skipping '{}': {e}", tm.name));
                    continue;
                }
                if let Err(e) = trans_registry.add_transform_from_package(pkg, mount) {
                    log::warn("transform", format!("failed to mount '{}': {e}", tm.name));
                } else {
                    log::ok("transform", format!("mounted '{}' on '{}'", tm.name, mount));
                }
            }
            Err(e) => log::warn("transform", format!("failed to load '{}': {e}", tm.name)),
        }
    }
    }

    let appstate = AppState {
        lattice: lattice_arc,
        trans_registry: Arc::new(RwLock::new(trans_registry)),
        iam: Arc::new(RwLock::new(iam)),
        enclave: Arc::new(RwLock::new(enclave)),
        usher_map: Arc::new(RwLock::new(usher_map)),
        gossip: gossip.clone(),
        storage: storage.clone(),
        swarm: SwarmRegistry::new(),
        delay_tracker: Arc::new(RwLock::new(std::collections::HashMap::new())),
        blob_store,
        blob_sync,
        access_list: Arc::new(RwLock::new(KeyAccessList::load_or_default(&config.access_list))),
        scope_rate_limiter: Arc::new(RwLock::new(crate::gossip::rate_limit::ScopeRateLimiter::new(config.rate_limits.clone()))),
    };

    let router = iroh::protocol::Router::builder(endpoint)
        .accept(iroh_gossip::ALPN, gossip.gossip.clone())
        .accept(
            PROTOCOL_ALPN,
            RhexHandler {
                config: Arc::clone(&config),
                appstate: appstate.clone(),
            },
        )
        .accept(
            lattice::comms::BLOB_PROTOCOL,
            blob_handler::BlobHandler {
                config: Arc::clone(&config),
                appstate: appstate.clone(),
            },
        )
        .spawn();


    // Verify & rehydrate `--sync-scope` cache if configured
    if let Some(sync_sc) = config.sync_scope.as_deref().map(str::trim).filter(|x| !x.is_empty()) {
        let um_read = appstate.usher_map.read().await;
        let enc_read = appstate.enclave.read().await;
        match bootstrap::verify_and_rehydrate_scope(&config, router.endpoint(), &enc_read, &um_read, &pk, sync_sc).await {
            Ok(Some(rehydrated)) => {
                appstate.lattice.write().await.add_scope(&rehydrated);
            }
            Ok(None) => {}
            Err(e) => {
                log::warn("rehydrate", format!("sync_scope '{}' failed: {e}", sync_sc));
            }
        }
    }

    // Configure gossip signing key and root genesis_hash namespace
    gossip.set_secret_key(secret_for_gossip).await;
    {
        let root_gh = appstate
            .lattice
            .read()
            .await
            .scopes
            .get("")
            .and_then(|s| s.genesis_hash);
        gossip.set_genesis_hash(root_gh).await;
    }

    // If `--bootstrap-usher` is set and we don't have root ("") with a genesis_hash yet,
    // pull root directly via `query:rhex` BEFORE joining gossip so we learn `genesis_hash`
    // and subscribe to the right topic.
    let has_bootstrap_usher = config.bootstrap_usher.as_deref().is_some_and(|s| !s.trim().is_empty());
    let has_root_genesis = appstate
        .lattice
        .read()
        .await
        .scopes
        .get("")
        .and_then(|s| s.genesis_hash)
        .is_some();
    log::debug(
        config.verbose,
        "bootstrap",
        format!(
            "startup check: has_bootstrap_usher={has_bootstrap_usher}, has_root_genesis={has_root_genesis}"
        ),
    );
    if has_bootstrap_usher && !has_root_genesis {
        match bootstrap::bootstrap_root_from_usher(&config, router.endpoint(), &appstate, &pk).await {
            Ok(Some(gh)) => {
                log::debug(
                    config.verbose,
                    "bootstrap",
                    format!("root genesis ready ({}); proceeding to gossip", log::short_hash(&gh)),
                );
            }
            Ok(None) => {
                log::warn("bootstrap", "direct root query:rhex returned no genesis_hash; deferring gossip join");
            }
            Err(e) => {
                log::warn("bootstrap", format!("direct root query:rhex failed: {e}; deferring gossip join"));
            }
        }
    }

    let ready_for_gossip = !has_bootstrap_usher
        || appstate
            .lattice
            .read()
            .await
            .scopes
            .get("")
            .and_then(|s| s.genesis_hash)
            .is_some();
    if ready_for_gossip {
        // Join iroh-gossip topics for all loaded scopes
        if let Err(e) = gossip.join_all_scopes(&appstate, &config, &pk).await {
            log::warn("gossip", format!("initial scope join failed: {e}"));
        }
    } else {
        log::debug(config.verbose, "gossip", "skipping initial gossip join until root genesis_hash is synced");
    }

    // Background Actor-scope blob verification & repair
    {
        let repair_state = appstate.clone();
        let repair_ep = router.endpoint().clone();
        let repair_cfg = Arc::clone(&config);
        tokio::spawn(async move {
            let has_root_gh = repair_state
                .lattice
                .read()
                .await
                .scopes
                .get("")
                .and_then(|s| s.genesis_hash)
                .is_some();
            if has_root_gh || repair_cfg.bootstrap_usher.as_deref().is_none_or(|s| s.trim().is_empty()) {
                crate::gossip::sync::discover_and_sync_peer_scopes(
                    &repair_state,
                    &repair_ep,
                    &repair_cfg,
                    &pk,
                )
                .await;
                let _ = repair_state.gossip.join_all_scopes(&repair_state, &repair_cfg, &pk).await;
            } else {
                log::debug(repair_cfg.verbose, "sync", "skipping background peer discovery until root genesis_hash is synced");
            }
            let scope_names: Vec<String> = {
                repair_state.lattice.read().await.scopes.keys().cloned().collect()
            };
            for sc in scope_names {
                let dir_name = if sc.is_empty() { "-root-" } else { sc.as_str() };
                let scope_dir = format!("{}{}", repair_cfg.scopes, dir_name);
                let _ = crate::gossip::sync::repair_actor_blobs(
                    &repair_state,
                    &repair_ep,
                    &sc,
                    &scope_dir,
                    &pk,
                )
                .await;
            }
            let mut interval = tokio::time::interval(std::time::Duration::from_secs(600));
            interval.tick().await;
            loop {
                interval.tick().await;
                crate::gossip::sync::discover_and_sync_peer_scopes(
                    &repair_state,
                    &repair_ep,
                    &repair_cfg,
                    &pk,
                )
                .await;
                let now_gt = time::get_current_time();
                let now_ms = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_millis() as u64)
                    .unwrap_or(0);
                let (scope_names, tiers): (Vec<String>, std::collections::HashMap<String, lattice::blobstore::ScopeTier>) = {
                    let lat = repair_state.lattice.read().await;
                    let names = lat.scopes.keys().cloned().collect();
                    let tiers = lat
                        .scopes
                        .iter()
                        .map(|(n, s)| (n.clone(), crate::gossip::sync::scope_tier_for(s, &pk, now_gt)))
                        .collect();
                    (names, tiers)
                };
                repair_state.blob_store.write().await.purge_cache(30 * 60 * 1000, now_ms, &tiers);
                for sc in scope_names {
                    let dir_name = if sc.is_empty() { "-root-" } else { sc.as_str() };
                    let scope_dir = format!("{}{}", repair_cfg.scopes, dir_name);
                    let _ = crate::gossip::sync::repair_actor_blobs(
                        &repair_state,
                        &repair_ep,
                        &sc,
                        &scope_dir,
                        &pk,
                    )
                    .await;
                }
            }
        });
    }


    // Only send `request:swarm.join` when `--join <seed_pubkey>` is explicitly passed.
    // `--bootstrap-usher` is strictly for discovering/syncing root (""), never auto-joining a swarm.
    if let Some(seed_b64) = config.join.clone() {
        let seed_trimmed = seed_b64.trim().to_string();
        if !seed_trimmed.is_empty() {
            let join_ep = router.endpoint().clone();
            let join_cfg = Arc::clone(&config);
            let join_state = appstate.clone();
            tokio::spawn(async move {
                let Ok(raw) = URL_SAFE_NO_PAD.decode(&seed_trimmed) else {
                    log::warn("swarm", "invalid --join pubkey base64");
                    return;
                };
                let Ok(arr): std::result::Result<[u8; 32], _> = raw.try_into() else {
                    log::warn("swarm", "--join pubkey must be 32 bytes");
                    return;
                };
                let Ok(seed_pk) = PublicKey::from_bytes(&arr) else {
                    log::warn("swarm", "invalid --join PublicKey");
                    return;
                };
                if seed_pk == pk {
                    return;
                }
                loop {
                    let scopes: Vec<String> = join_state.lattice.read().await.scopes.keys().cloned().collect();
                    let status = join_state
                        .storage
                        .status(&pk, "node", join_cfg.bootstrap_scope.clone(), scopes)
                        .await;
                    let enclave_guard = join_state.enclave.read().await;
                    match swarm::send_join_request(&join_ep, &enclave_guard, &pk, seed_pk, &status).await {
                        Ok(resp) if resp.approved => {
                            log::ok("swarm", format!("approved by {} — added to the fold", resp.usher_sigil));
                            let mut um = join_state.usher_map.write().await;
                            if !um.contains_key(&seed_pk) {
                                um.insert(seed_pk, Usher::create(None, seed_pk, UsherLocation::Unknown, time::get_current_time()));
                                map::disk_to(&join_cfg.usher_map, um.clone());
                            }
                            drop(um);
                            if let Some(bs) = resp.bootstrap_scope.clone() {
                                let mut cfg_clone = (*join_cfg).clone();
                                cfg_clone.bootstrap_scope = Some(bs);
                                cfg_clone.bootstrap_usher = Some(seed_trimmed.clone());
                                let um_read = join_state.usher_map.read().await;
                                if let Ok(Some(boot_cfg)) = bootstrap::pull_bootstrap_config(
                                    &cfg_clone, &join_ep, &enclave_guard, &um_read, &pk,
                                ).await {
                                    if let Some(share_cfg) = boot_cfg.storage_share {
                                        join_state.storage.reconfigure(share_cfg).await;
                                    }
                                }
                            }
                            crate::gossip::sync::discover_and_sync_peer_scopes(
                                &join_state,
                                &join_ep,
                                &join_cfg,
                                &pk,
                            )
                            .await;
                            break;
                        }
                        Ok(resp) => {
                            log::info("swarm", format!("join pending ({}): {}", resp.usher_sigil, resp.message));
                        }
                        Err(e) => {
                            log::warn("swarm", format!("join attempt to {} failed: {e}", log::short_key(&seed_pk)));
                        }
                    }
                    drop(enclave_guard);
                    tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                }
            });
        }
    }

    // Keep the daemon alive until Ctrl+C, then shut down cleanly
    tokio::signal::ctrl_c().await?;
    router.shutdown().await?;
    Ok(())
}
