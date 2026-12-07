//! LGateway Web-Facing API for the R⬢ DAG (Wired directly to `rhex` / `comms` / `key`)

pub mod append;
pub mod blob;
pub mod convert;
pub mod scope;
pub mod swarm;
pub mod types;

use std::collections::HashMap;
use std::sync::Arc;

use axum::{
    Router,
    extract::DefaultBodyLimit,
    http::{StatusCode, header},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
};
use comms::submit::PeerClient;
use iroh::PublicKey;
use key::enclave::Enclave;
use rhex::web::WebCodecRegistry;
use rhex::web::WebFormItem;
use tokio::sync::RwLock;

#[derive(Clone)]
pub struct GatewayState {
    pub enclave: Arc<RwLock<Enclave>>,
    pub default_usher: PublicKey,
    pub observer_peers: Vec<PublicKey>,
    pub codecs: WebCodecRegistry,
    pub protocol_version: u16,
    pub template_cache: Arc<RwLock<HashMap<(String, u16), Arc<Vec<WebFormItem>>>>>,
    pub verbose: bool,
    pub client: PeerClient,
    pub genesis_ms: Arc<RwLock<Option<i64>>>,
    pub blob_token_cache: comms::blob::BlobCapCache,
    pub lineage_cache: Arc<RwLock<HashMap<String, scope::PostScopeLineageResponse>>>,
}

pub fn lgateway_router(state: GatewayState) -> Router {
    Router::new()
        .route("/", get(|| async { Html(include_str!("../../templates/index.html")) }))
        .route("/browse/", get(|| async { Html(include_str!("../../templates/index.html")) }))
        .route("/browse/{scope}", get(|| async { Html(include_str!("../../templates/index.html")) }))
        .route("/static/styles.css", get(|| async { ([(header::CONTENT_TYPE, "text/css; charset=utf-8")], include_str!("../../static/styles.css")) }))
        .route("/static/tailwind.css", get(|| async { ([(header::CONTENT_TYPE, "text/css; charset=utf-8")], include_str!("../../static/tailwind.css")) }))
        .route("/static/time.js", get(|| async { ([(header::CONTENT_TYPE, "application/javascript; charset=utf-8")], include_str!("../../static/time.js")) }))
        .route("/static/icons.js", get(|| async { ([(header::CONTENT_TYPE, "application/javascript; charset=utf-8")], include_str!("../../static/icons.js")) }))
        .route("/static/markrhex.js", get(|| async { ([(header::CONTENT_TYPE, "application/javascript; charset=utf-8")], include_str!("../../static/markrhex.js")) }))
        .route("/static/ui_kit.js", get(|| async { ([(header::CONTENT_TYPE, "application/javascript; charset=utf-8")], include_str!("../../static/ui_kit.js")) }))
        .route("/static/shell.js", get(|| async { ([(header::CONTENT_TYPE, "application/javascript; charset=utf-8")], include_str!("../../static/shell.js")) }))
        .route("/static/lens_builder.js", get(|| async { ([(header::CONTENT_TYPE, "application/javascript; charset=utf-8")], include_str!("../../static/lens_builder.js")) }))
        .route("/static/scope_browser.js", get(|| async { ([(header::CONTENT_TYPE, "application/javascript; charset=utf-8")], include_str!("../../static/scope_browser.js")) }))
        .route("/static/append.js", get(|| async { ([(header::CONTENT_TYPE, "application/javascript; charset=utf-8")], include_str!("../../static/append.js")) }))
        .route("/static/settings.js", get(|| async { ([(header::CONTENT_TYPE, "application/javascript; charset=utf-8")], include_str!("../../static/settings.js")) }))
        .route("/static/swarm_lens.js", get(|| async { ([(header::CONTENT_TYPE, "application/javascript; charset=utf-8")], include_str!("../../static/swarm_lens.js")) }))
        .route("/keys", get(scope::get_keys))
        .route("/scope/{name}/head", post(scope::post_scope_head))
        .route("/scope/{name}/lineage", post(scope::post_scope_lineage))
        .route("/scope/{name}", post(scope::post_scope))
        .route("/template", post(scope::post_template))
        .route("/append", post(append::post_append))
        .route("/record/encrypt", post(swarm::post_swarm_encrypt))
        .route("/record/decrypt", post(swarm::post_swarm_decrypt))
        .route("/blob", post(blob::post_blob))
        .route("/blob/{ticket}", get(blob::get_blob))
        .layer(DefaultBodyLimit::disable())
        .with_state(state)
}

#[derive(Debug)]
pub enum GatewayError {
    BadRequest(String),
    NotFound(String),
    Internal(String),
}

impl IntoResponse for GatewayError {
    fn into_response(self) -> Response {
        let (status, msg) = match self {
            Self::BadRequest(m) => (StatusCode::BAD_REQUEST, m),
            Self::NotFound(m) => (StatusCode::NOT_FOUND, m),
            Self::Internal(m) => (StatusCode::INTERNAL_SERVER_ERROR, m),
        };
        (status, msg).into_response()
    }
}
