//! LGateway Web-Facing API for the R⬢ DAG (Wired directly to `rhex` / `comms` / `key`)

pub mod append;
pub mod blob;
pub mod convert;
pub mod scope;
pub mod swarm;
pub mod types;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::{
    Router,
    body::Body,
    extract::{DefaultBodyLimit, Request, State},
    http::{HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
};
use lattice::comms::submit::PeerClient;
use iroh::PublicKey;
use key::enclave::Enclave;
use lattice::web::{WebCodecRegistry, WebFormItem};
use tokio::sync::{Mutex, RwLock, Semaphore};

/// Default max HTTP body size for non-blob routes (2 MiB).
pub const DEFAULT_API_BODY_LIMIT: usize = 2 * 1024 * 1024;

/// Configurable rate-limiting, concurrency, and timeout settings for LGateway.
/// Setting `rate_limit_rps` (or `max_concurrent` / `request_timeout_secs`) to `0`
/// disables that limit for high-volume custom integrations.
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct RateLimitConfig {
    /// Sustained requests per second (`0` = unlimited).
    pub rate_limit_rps: u64,
    /// Token bucket burst capacity (`0` = `rate_limit_rps * 2`).
    pub rate_burst: u64,
    /// Max concurrent in-flight API requests (`0` = unlimited).
    pub max_concurrent: usize,
    /// Per-request timeout in seconds for non-blob API calls (`0` = unlimited).
    pub request_timeout_secs: u64,
}

impl Default for RateLimitConfig {
    fn default() -> Self {
        Self {
            rate_limit_rps: 120,
            rate_burst: 240,
            max_concurrent: 256,
            request_timeout_secs: 30,
        }
    }
}

impl RateLimitConfig {
    pub fn unlimited() -> Self {
        Self {
            rate_limit_rps: 0,
            rate_burst: 0,
            max_concurrent: 0,
            request_timeout_secs: 0,
        }
    }

    pub fn from_env() -> Self {
        let mut cfg = Self::default();
        if let Ok(raw) = std::env::var("LGATEWAY_RATE_LIMIT") {
            let t = raw.trim();
            if t.eq_ignore_ascii_case("none") || t.eq_ignore_ascii_case("unlimited") {
                cfg.rate_limit_rps = 0;
            } else if let Ok(v) = t.parse::<u64>() {
                cfg.rate_limit_rps = v;
            }
        }
        if let Ok(raw) = std::env::var("LGATEWAY_RATE_BURST")
            && let Ok(v) = raw.trim().parse::<u64>()
        {
            cfg.rate_burst = v;
        } else {
            cfg.rate_burst = cfg.rate_limit_rps.saturating_mul(2);
        }
        if let Ok(raw) = std::env::var("LGATEWAY_MAX_CONCURRENT")
            && let Ok(v) = raw.trim().parse::<usize>()
        {
            cfg.max_concurrent = v;
        }
        if let Ok(raw) = std::env::var("LGATEWAY_REQUEST_TIMEOUT_SECS")
            && let Ok(v) = raw.trim().parse::<u64>()
        {
            cfg.request_timeout_secs = v;
        }
        cfg
    }
}

#[derive(Debug)]
struct TokenBucket {
    tokens: f64,
    last_refill: Instant,
    rate_per_sec: f64,
    burst: f64,
}

impl TokenBucket {
    fn new(rps: u64, burst: u64) -> Self {
        let cap = (if burst == 0 { rps.saturating_mul(2) } else { burst }).max(1) as f64;
        Self {
            tokens: cap,
            last_refill: Instant::now(),
            rate_per_sec: rps as f64,
            burst: cap,
        }
    }

    fn try_acquire(&mut self) -> bool {
        let now = Instant::now();
        let elapsed = now.duration_since(self.last_refill).as_secs_f64();
        self.last_refill = now;
        self.tokens = (self.tokens + elapsed * self.rate_per_sec).min(self.burst);
        if self.tokens >= 1.0 {
            self.tokens -= 1.0;
            true
        } else {
            false
        }
    }
}

#[derive(Debug)]
pub struct GatewayLimiter {
    bucket: Option<Mutex<TokenBucket>>,
    semaphore: Option<Arc<Semaphore>>,
    request_timeout: Option<Duration>,
}

impl GatewayLimiter {
    pub fn new(cfg: RateLimitConfig) -> Self {
        let bucket = if cfg.rate_limit_rps > 0 {
            Some(Mutex::new(TokenBucket::new(cfg.rate_limit_rps, cfg.rate_burst)))
        } else {
            None
        };
        let semaphore = if cfg.max_concurrent > 0 {
            Some(Arc::new(Semaphore::new(cfg.max_concurrent)))
        } else {
            None
        };
        let request_timeout = if cfg.request_timeout_secs > 0 {
            Some(Duration::from_secs(cfg.request_timeout_secs))
        } else {
            None
        };
        Self {
            bucket,
            semaphore,
            request_timeout,
        }
    }
}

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
    pub blob_token_cache: lattice::comms::blob::BlobCapCache,
    pub lineage_cache: Arc<RwLock<HashMap<String, scope::PostScopeLineageResponse>>>,
    pub limiter: Arc<GatewayLimiter>,
    pub blob_jobs: Arc<RwLock<HashMap<String, blob::BlobUploadJob>>>,
    pub blocked_keys: Arc<RwLock<HashSet<String>>>,
    pub whitelisted_keys: Arc<RwLock<HashSet<String>>>,
    pub usher_pool: lattice::comms::pool::UsherPool,
}

fn extract_request_key(req: &Request<Body>) -> Option<String> {
    if let Some(val) = req
        .headers()
        .get("x-lattice-key")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Some(val.to_ascii_lowercase());
    }
    req.uri().query().and_then(|q| {
        q.split('&').find_map(|pair| {
            let (k, v) = pair.split_once('=')?;
            if k == "as_key" && !v.trim().is_empty() {
                Some(v.trim().to_ascii_lowercase())
            } else {
                None
            }
        })
    })
}

async fn api_rate_limit_middleware(
    State(state): State<GatewayState>,
    req: Request<Body>,
    next: Next,
) -> Response {
    let req_key = extract_request_key(&req);
    if let Some(ref k) = req_key
        && state.blocked_keys.read().await.contains(k)
    {
        return (StatusCode::FORBIDDEN, "Key is blocked").into_response();
    }
    let is_whitelisted = match req_key {
        Some(ref k) => state.whitelisted_keys.read().await.contains(k),
        None => false,
    };

    if !is_whitelisted
        && let Some(bucket) = &state.limiter.bucket
    {
        let allowed = bucket.lock().await.try_acquire();
        if !allowed {
            let mut resp = (StatusCode::TOO_MANY_REQUESTS, "Rate limit exceeded").into_response();
            resp.headers_mut()
                .insert(header::RETRY_AFTER, HeaderValue::from_static("1"));
            return resp;
        }
    }

    let _permit = if let Some(sem) = &state.limiter.semaphore {
        match sem.clone().try_acquire_owned() {
            Ok(p) => Some(p),
            Err(_) => {
                return (
                    StatusCode::SERVICE_UNAVAILABLE,
                    "Gateway concurrency limit reached",
                )
                    .into_response();
            }
        }
    } else {
        None
    };

    let is_blob = req.uri().path().starts_with("/blob");
    if !is_blob
        && let Some(timeout) = state.limiter.request_timeout
    {
        match tokio::time::timeout(timeout, next.run(req)).await {
            Ok(resp) => resp,
            Err(_) => (StatusCode::GATEWAY_TIMEOUT, "Gateway request timed out").into_response(),
        }
    } else {
        next.run(req).await
    }
}

pub fn lgateway_router(state: GatewayState) -> Router {
    let static_routes = Router::new()
        .route("/", get(|| async { Html(include_str!("../../templates/index.html")) }))
        .route("/browse/", get(|| async { Html(include_str!("../../templates/index.html")) }))
        .route("/browse/{scope}", get(|| async { Html(include_str!("../../templates/index.html")) }))
        .route("/favicon.ico", get(|| async { ([(header::CONTENT_TYPE, "image/svg+xml; charset=utf-8")], include_str!("../../static/favicon.svg")) }))
        .route("/static/favicon.svg", get(|| async { ([(header::CONTENT_TYPE, "image/svg+xml; charset=utf-8")], include_str!("../../static/favicon.svg")) }))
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
        .route("/static/swarm_lens.js", get(|| async { ([(header::CONTENT_TYPE, "application/javascript; charset=utf-8")], include_str!("../../static/swarm_lens.js")) }));

    let api_routes = Router::new()
        .route("/keys", get(scope::get_keys))
        .route("/scope/{name}/head", post(scope::post_scope_head))
        .route("/scope/{name}/lineage", post(scope::post_scope_lineage))
        .route("/scope/{name}", post(scope::post_scope))
        .route("/template", post(scope::post_template))
        .route("/append", post(append::post_append))
        .route("/record/encrypt", post(swarm::post_swarm_encrypt))
        .route("/record/decrypt", post(swarm::post_swarm_decrypt))
        .layer(DefaultBodyLimit::max(DEFAULT_API_BODY_LIMIT))
        .layer(middleware::from_fn_with_state(state.clone(), api_rate_limit_middleware));

    let blob_routes = Router::new()
        .route("/blob", post(blob::post_blob))
        .route("/blob/status/{job_id}", get(blob::get_blob_status))
        .route("/blob/{ticket}", get(blob::get_blob))
        .layer(DefaultBodyLimit::disable())
        .layer(middleware::from_fn_with_state(state.clone(), api_rate_limit_middleware));

    static_routes
        .merge(api_routes)
        .merge(blob_routes)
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
