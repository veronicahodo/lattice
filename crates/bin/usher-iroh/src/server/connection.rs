use std::{fmt, sync::Arc};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use iroh::{
    endpoint::Connection,
    protocol::{AcceptError, ProtocolHandler},
};
use key::Key;

use crate::{
    config::UsherIrohConfig,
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
        let base64 = URL_SAFE_NO_PAD.encode(node_id.as_bytes());
        println!(
            "Accepted connection from: 💠{} ({})",
            Key::sigil_id(node_id.as_bytes()),
            base64
        );

        let mut appstate = self.appstate.clone();
        while let Ok((mut send_stream, mut recv_stream)) = connection.accept_bi().await {
            if let Err(e) = process_stream(
                &mut send_stream,
                &mut recv_stream,
                &mut appstate,
                &self.config,
            )
            .await
            {
                eprintln!("Stream error: {:?}", e);
            }
        }
        Ok(())
    }
}
