use std::{fmt, sync::Arc};
use tokio::sync::Semaphore;

use iroh::{
    endpoint::Connection,
    protocol::{AcceptError, ProtocolHandler},
};
use crate::{
    config::UsherIrohConfig,
    log,
    server::{appstate::AppState, process::process_stream},
};

#[derive(Clone)]
pub struct RhexHandler {
    pub config: Arc<UsherIrohConfig>,
    pub appstate: AppState,
}

// `ProtocolHandler` requires `Debug`; manual impl avoids needing `Debug` on every `AppState` field.
impl fmt::Debug for RhexHandler {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RhexHandler").finish_non_exhaustive()
    }
}

impl ProtocolHandler for RhexHandler {
    async fn accept(&self, connection: Connection) -> Result<(), AcceptError> {
        let node_id = connection.remote_id();
        log::debug(self.config.verbose, "net", format!("conn {}", log::short_key(&node_id)));

        let stream_sem = Arc::new(Semaphore::new(64));
        let mut appstate = self.appstate.clone();
        while let Ok((mut send_stream, mut recv_stream)) = connection.accept_bi().await {
            let Ok(_permit) = stream_sem.clone().try_acquire_owned() else {
                log::warn("rpc", format!("stream limit hit for {}", log::short_key(&node_id)));
                continue;
            };
            if let Err(e) = process_stream(
                node_id,
                &mut send_stream,
                &mut recv_stream,
                &mut appstate,
                &self.config,
            )
            .await
            {
                log::warn("rpc", format!("stream error: {e}"));
            }
        }
        Ok(())
    }
}
