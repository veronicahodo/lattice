use anyhow::Result;
use iroh::PublicKey;
use key::enclave::Enclave;
use lattice::{
    Lattice, Rhex,
    comms::chatter::{ChatterResponse, ChatterResponseType},
    rhex::check::CheckStatus,
};

use crate::{
    access::KeyAccessList,
    append::helpers::{is_query, verify_request_author_sig},
    config::UsherIrohConfig,
    query,
    server::appstate::DelayTracker,
    storage::StorageRuntime,
    usher::{check_delay, record_delay},
};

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
    let result = match query::process_request(remote_pk, lattice, rhex, config, enclave, blob_store, storage).await {
        Ok(res) => res,
        Err(e) => {
            let msg = e.to_string();
            lattice::util::log::warn("query", format!("{}:{} failed: {msg}", lattice::util::log::scope_label(&rhex.intent.scope), rhex.intent.rt));
            let status = if msg.contains("Alias") {
                CheckStatus::AliasNotResolved(msg)
            } else {
                CheckStatus::QueryFailed(msg)
            };
            return Ok(ChatterResponse {
                version: 0,
                response: ChatterResponseType::Rejected(vec![status]),
                payload: vec![],
            });
        }
    };
    record_delay(&rhex.intent.scope, &rhex.intent.author, &rhex.intent.rt, time, delay_tracker).await;
    Ok(ChatterResponse {
        version: 0,
        response: ChatterResponseType::Accepted(rhex.intent.get_hash()),
        payload: result,
    })
}

