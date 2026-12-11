//! Embeddable LGateway library for desktop, Tauri, and mobile WebView hosts.

pub mod gateway;

use std::sync::Arc;

use anyhow::Result;
use iroh::PublicKey;
use key::enclave::Enclave;
use lattice::web::WebCodecRegistry;
use tokio::{net::TcpListener, sync::RwLock};
use lattice::util::log;

pub use gateway::{GatewayLimiter, GatewayState, RateLimitConfig, lgateway_router};

/// Builds a `GatewayState` from an initialized `Enclave` and default Usher `EndpointId`,
/// reading rate-limit settings from `LGATEWAY_RATE_LIMIT` / `LGATEWAY_MAX_CONCURRENT` env vars.
pub async fn build_state_from_enclave(
    enclave: Enclave,
    default_usher: PublicKey,
    observer_peers: Vec<PublicKey>,
    verbose: bool,
) -> Result<GatewayState> {
    build_state_from_enclave_with_limits(
        enclave,
        default_usher,
        observer_peers,
        verbose,
        RateLimitConfig::from_env(),
    )
    .await
}

/// Builds a `GatewayState` with an explicit `RateLimitConfig`.
pub async fn build_state_from_enclave_with_limits(
    enclave: Enclave,
    default_usher: PublicKey,
    observer_peers: Vec<PublicKey>,
    verbose: bool,
    limits: RateLimitConfig,
) -> Result<GatewayState> {
    log::register_enclave_sigils(&enclave);
    let client = lattice::comms::submit::PeerClient::bind_default().await?;
    log::ok(
        "net",
        format!("gateway endpoint {}", log::short_key(&client.endpoint.id())),
    );
    log::debug(
        verbose,
        "limits",
        format!(
            "rps={} burst={} max_concurrent={} timeout={}s",
            limits.rate_limit_rps,
            limits.rate_burst,
            limits.max_concurrent,
            limits.request_timeout_secs
        ),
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
        limiter: Arc::new(GatewayLimiter::new(limits)),
        blob_jobs: Default::default(),
        blocked_keys: Default::default(),
        whitelisted_keys: Default::default(),
        usher_pool: lattice::comms::pool::UsherPool::new(),
    })
}

/// Starts the Axum HTTP/WebView server on `bind_addr` (e.g. `"127.0.0.1:1978"`).
pub async fn start_gateway(bind_addr: &str, state: GatewayState) -> Result<()> {
    let listener = TcpListener::bind(bind_addr).await?;
    log::ok("http", format!("listening on http://{bind_addr}"));
    axum::serve(listener, lgateway_router(state)).await?;
    Ok(())
}
