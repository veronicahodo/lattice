use lattice::util::log;
use anyhow::{Result, bail};
use lattice::comms::chatter::{ChatterRequest, ChatterRequestType};
use iroh::endpoint::{RecvStream, SendStream};

use crate::{config::UsherIrohConfig, process, server::appstate::AppState};

/// Maximum number of `ChatterRequest` items allowed in a single RPC batch.
pub const MAX_RPC_BATCH: usize = 64;

pub async fn process_stream(
    remote_pk: iroh::PublicKey,
    send: &mut SendStream,
    recv: &mut RecvStream,
    appstate: &AppState,
    config: &UsherIrohConfig,
) -> Result<()> {
    let now_gt = time::get_current_time();
    if let Some(reason) = appstate
        .access_list
        .read()
        .await
        .is_blocked_endpoint(&remote_pk, now_gt)
    {
        anyhow::bail!("Blocked endpoint {}: {reason}", log::short_key(&remote_pk));
    }
    let max_size = config.max_rpc_bytes;

    // Read all incoming bytes until the client calls finish(), bounded by size and timeout
    let buffer = tokio::time::timeout(
        std::time::Duration::from_secs(15),
        recv.read_to_end(max_size),
    )
    .await
    .map_err(|_| anyhow::anyhow!("RPC stream read timed out"))??;

    let requests: Vec<ChatterRequest> = cbor2::from_slice(&buffer)?;
    if requests.len() > MAX_RPC_BATCH {
        bail!(
            "RPC batch size {} exceeds limit {}",
            requests.len(),
            MAX_RPC_BATCH
        );
    }
    for req in &requests {
        req.request.validate_stage_order()?;
    }

    let summary: Vec<String> = requests
        .iter()
        .map(|r| match &r.request {
            ChatterRequestType::AuthorSign { intent, .. } => format!("author({})", intent.rt),
            ChatterRequestType::UsherSign { intent, .. } => format!("usher({})", intent.rt),
            ChatterRequestType::QuorumSign { intent, .. } => format!("quorum({})", intent.rt),
            ChatterRequestType::ObserverSign(_) => "observer".to_string(),
            ChatterRequestType::Submit(rhex) => {
                format!("submit({}:{})", log::scope_label(&rhex.intent.scope), rhex.intent.rt)
            }
        })
        .collect();
    log::info("rpc", format!("{} req [{}]", requests.len(), summary.join(", ")));

    let response = match process::process_rhex(remote_pk, &requests, config, appstate).await {
        Ok(intents) => intents,
        Err(e) => {
            log::err("rpc", format!("processing error: {e}"));
            return Err(e);
        }
    };
    let response_bytes = cbor2::to_canonical_vec(&response)?;

    // Write response and finish (no length prefix needed)
    send.write_all(&response_bytes).await?;
    send.finish()?;

    Ok(())
}
