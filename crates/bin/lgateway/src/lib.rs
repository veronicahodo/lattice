//! Embeddable LGateway library for desktop, Tauri, and mobile WebView hosts.

pub mod gateway;

use std::sync::Arc;

use anyhow::Result;
use iroh::PublicKey;
use key::enclave::Enclave;
use rhex::web::WebCodecRegistry;
use tokio::{net::TcpListener, sync::RwLock};
use util::log;

pub use gateway::{GatewayState, lgateway_router};

/// Builds a `GatewayState` from an initialized `Enclave` and default Usher `EndpointId`.
pub async fn build_state_from_enclave(
    enclave: Enclave,
    default_usher: PublicKey,
    observer_peers: Vec<PublicKey>,
    verbose: bool,
) -> Result<GatewayState> {
    log::register_enclave_sigils(&enclave);
    let client = comms::submit::PeerClient::bind_default().await?;
    log::ok(
        "net",
        format!("gateway endpoint {}", log::short_key(&client.endpoint.id())),
    );

    Ok(GatewayState {
        enclave: Arc::new(RwLock::new(enclave)),
        default_usher,
        observer_peers,
        codecs: WebCodecRegistry::with_builtins(),
        protocol_version: 0,
        template_cache: Default::default(),
        verbose,
        client,
        genesis_ms: Default::default(),
        blob_token_cache: Default::default(),
        lineage_cache: Default::default(),
    })
}

/// Starts the Axum HTTP/WebView server on `bind_addr` (e.g. `"127.0.0.1:1978"`).
pub async fn start_gateway(bind_addr: &str, state: GatewayState) -> Result<()> {
    let listener = TcpListener::bind(bind_addr).await?;
    log::ok("http", format!("listening on http://{bind_addr}"));
    axum::serve(listener, lgateway_router(state)).await?;
    Ok(())
}
