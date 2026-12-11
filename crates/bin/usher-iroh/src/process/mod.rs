use anyhow::{Result, bail};
use lattice::comms::chatter::{ChatterRequest, ChatterRequestType, ChatterResponse};

use crate::{
    append,
    author::sign_as_author,
    config::UsherIrohConfig,
    observe, quorum,
    server::appstate::AppState,
    usher::{self},
};

/// Minimum cooldown between `ObserverSign` requests from the same non-whitelisted peer (~100ms in micromarks).
const OBSERVER_COOLDOWN_MICROMARKS: u64 = 1_160;

pub async fn process_rhex(
    remote_pk: iroh::PublicKey,
    chatter: &Vec<ChatterRequest>,
    config: &UsherIrohConfig,
    appstate: &AppState,
) -> Result<Vec<ChatterResponse>> {
    let mut output: Vec<ChatterResponse> = Vec::new();

    for c in chatter {
        let response = match &c.request {
            ChatterRequestType::AuthorSign { intent, token } => {
                let enclave_guard = appstate.enclave.read().await;
                sign_as_author(intent, token, &enclave_guard)?
            }
            ChatterRequestType::UsherSign { intent, sigs } => {
                let lattice_guard = appstate.lattice.read().await;
                let trans_reg_guard = appstate.trans_registry.read().await;
                let iam_guard = appstate.iam.read().await;
                let enclave_guard = appstate.enclave.read().await;
                let access_guard = appstate.access_list.read().await;
                usher::sign_as_usher(
                    intent,
                    sigs,
                    &enclave_guard,
                    &iam_guard,
                    &trans_reg_guard,
                    &lattice_guard,
                    &appstate.delay_tracker,
                    &access_guard,
                    config,
                )
                .await?
            }
            ChatterRequestType::QuorumSign {
                intent,
                context,
                sigs,
            } => {
                let lattice_guard = appstate.lattice.read().await;
                let enclave_guard = appstate.enclave.read().await;
                quorum::sign_as_quorum(
                    &c.address,
                    &enclave_guard,
                    intent,
                    context,
                    sigs,
                    &lattice_guard,
                )?
            }
            ChatterRequestType::ObserverSign(bin) => {
                if !config.observer {
                    bail!("Observer signing is disabled on this node (observer = false)");
                }
                let now_gt = time::get_current_time();
                let whitelisted = appstate
                    .access_list
                    .read()
                    .await
                    .is_whitelisted_endpoint(&remote_pk);
                if !whitelisted {
                    let remote_sigil =
                        lattice::rhex::signature::sigil_bytes_for_pk(remote_pk.as_bytes());
                    let key = ("_observer".to_string(), remote_sigil, "observer:sign".to_string());
                    let mut tracker = appstate.delay_tracker.write().await;
                    if let Some(&prev) = tracker.get(&key)
                        && now_gt < prev.saturating_add(OBSERVER_COOLDOWN_MICROMARKS)
                    {
                        bail!("ObserverSign rate limit exceeded");
                    }
                    tracker.insert(key, now_gt);
                }
                let enclave_guard = appstate.enclave.read().await;
                let key = c.address.clone();
                observe::sign_as_observer(&enclave_guard, &key, bin)?
            }
            ChatterRequestType::Submit(r)
                if r.intent.rt.starts_with("query:") || r.intent.rt == "swarm:node.status" =>
            {
                let lattice_guard = appstate.lattice.read().await;
                let enclave_guard = appstate.enclave.read().await;
                let access_guard = appstate.access_list.read().await;
                append::submit_query_rhex(
                    remote_pk,
                    config,
                    r,
                    &lattice_guard,
                    &enclave_guard,
                    &appstate.storage,
                    &appstate.delay_tracker,
                    &access_guard,
                    &appstate.blob_store,
                )
                .await?
            }
            ChatterRequestType::Submit(r) => {
                let mut lattice_guard = appstate.lattice.write().await;
                let mut trans_reg_guard = appstate.trans_registry.write().await;
                let enclave_guard = appstate.enclave.read().await;
                let mut usher_map_guard = appstate.usher_map.write().await;
                append::submit_rhex(
                    remote_pk,
                    config,
                    r,
                    &mut lattice_guard,
                    &mut trans_reg_guard,
                    &enclave_guard,
                    &appstate.gossip,
                    &appstate.storage,
                    &mut usher_map_guard,
                    &appstate.swarm,
                    &appstate.delay_tracker,
                    &appstate.access_list,
                    &appstate.blob_store,
                )
                .await?
            }
        };

        output.push(response);
    }

    Ok(output)
}
