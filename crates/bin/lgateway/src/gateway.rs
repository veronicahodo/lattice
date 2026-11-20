//! LGateway Web-Facing API for the R⬢ DAG (Wired directly to `usher-iroh` / `lattice` / `comms` / `key`)
//!
//! Expected crate layout:
//! ```text
//! your-crate/
//! ├── Cargo.toml
//! ├── src/
//! │   ├── main.rs
//! │   └── l_gateway.rs
//! ├── templates/
//! │   └── index.html
//! └── static/
//!     ├── styles.css
//!     └── app.js
//! ```

use std::sync::Arc;

use anyhow::{Result, bail};
use axum::{
    Json, Router,
    extract::{Path, State},
    http::{StatusCode, header},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use comms::chatter::{ChatterRequest, ChatterRequestType, ChatterResponseType};
use iroh::PublicKey;
use key::{Key, enclave::Enclave};
use lattice::{
    Rhex,
    rhex::{
        data::RhexData,
        intent::RhexIntent,
        signature::{AgileKey, RhexSigAlgo, RhexSignature, RhexSignatureType},
        web::WebCodecRegistry,
    },
};
use rhex::{rt_structs::request::RtRequestRhex, web::WebFormItem};
use serde::{Deserialize, Serialize};
use tokio::sync::RwLock;

// ============================================================================
// App State (No traits, no lifetimes)
// ============================================================================

#[derive(Clone)]
pub struct GatewayState {
    pub enclave: Arc<RwLock<Enclave>>,
    pub default_usher: PublicKey,
    pub codecs: WebCodecRegistry,
    pub protocol_version: u16,
}

// ============================================================================
// Router (Includes `/` and `/static/*` baked in at compile time)
// ============================================================================

pub fn lgateway_router(state: GatewayState) -> Router {
    Router::new()
        .route(
            "/",
            get(|| async { Html(include_str!("../templates/index.html")) }),
        )
        .route(
            "/static/styles.css",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
                    include_str!("../static/styles.css"),
                )
            }),
        )
        .route(
            "/static/ui_kit.js",
            get(|| async {
                (
                    [(
                        header::CONTENT_TYPE,
                        "application/javascript; charset=utf-8",
                    )],
                    include_str!("../static/ui_kit.js"),
                )
            }),
        )
        .route(
            "/static/widgets.js",
            get(|| async {
                (
                    [(
                        header::CONTENT_TYPE,
                        "application/javascript; charset=utf-8",
                    )],
                    include_str!("../static/widgets.js"),
                )
            }),
        )
        .route(
            "/static/app.js",
            get(|| async {
                (
                    [(
                        header::CONTENT_TYPE,
                        "application/javascript; charset=utf-8",
                    )],
                    include_str!("../static/app.js"),
                )
            }),
        )
        .route("/keys", get(get_keys))
        .route("/scope/{name}/head", post(post_scope_head))
        .route("/scope/{name}", post(post_scope))
        .route("/template", post(post_template))
        .route("/append", post(post_append))
        .with_state(state)
}

// ============================================================================
// Error Handling
// ============================================================================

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

// ============================================================================
// API Models
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredKeyInfo {
    pub label: String,
    pub pubkey: String,
    pub sigil: String,
    pub role: String,
}

#[derive(Debug, Serialize)]
pub struct GetKeysResponse {
    pub keys: Vec<StoredKeyInfo>,
}

#[derive(Debug, Deserialize)]
pub struct PostScopeHead {
    pub scope: String,
    pub as_key: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct PostScopeHeadResponse {
    pub head: Option<String>,
    /// 0: Success (head is accurate)
    /// 1: Usher doesn't have a scope named `scope`
    /// 2: Unknown
    pub status: u8,
}

#[derive(Debug, Deserialize)]
pub struct PostScope {
    pub scope: String,
    pub identifiers: Vec<String>,
    pub as_key: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct PostScopeResponse {
    pub rhex: Vec<WebRhex>,
    pub response: String,
}

#[derive(Debug, Deserialize)]
pub struct PostTemplate {
    pub record_type: String,
    pub version: u16,
    pub scope: String,
}

#[derive(Debug, Serialize)]
pub struct GetTemplateResponse {
    pub fields: Vec<WebFormItem>,
}

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AppendStage {
    Awaiting = 0,
    AuthorSigned = 1,
    UsherSigned = 2,
    QuorumAcquiringOrMet = 3,
    FinalSubmissionSuccessful = 4,
}

#[derive(Debug, Deserialize)]
pub struct PostAppend {
    pub input: WebRhexIntent,
    pub request_type: u8,
    pub token: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct PostAppendResponse {
    pub action: u8,
    pub status: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum WebRhexData {
    None,
    Json {
        json: serde_json::Value,
    },
    Binary {
        base64url: String,
    },
    Mixed {
        meta: serde_json::Value,
        base64url: String,
    },
    Removed {
        reason: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebRhex {
    pub intent: WebRhexIntent,
    pub context: Option<WebRhexContext>,
    pub sigs: Vec<WebRhexSignature>,
    pub data: Vec<u8>,
    pub data_view: WebRhexData,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebRhexIntent {
    pub prev: String,
    pub scope: String,
    pub author: String,
    pub usher: String,
    pub schema: String,
    pub rt: String,
    pub data_hash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebRhexContext {
    pub at: u64,
    pub s: Option<(String, String)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebAgileKey {
    pub kind: String,
    pub key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebRhexSignature {
    pub key: WebAgileKey,
    pub sig: String,
    pub t: String,
}

// ============================================================================
// Handlers
// ============================================================================

/// `GET /keys` -> Lists public keys currently loaded in `Enclave`.
async fn get_keys(
    State(state): State<GatewayState>,
) -> Result<Json<GetKeysResponse>, GatewayError> {
    let enclave = state.enclave.read().await;
    let keys = enclave
        .keys
        .iter()
        .enumerate()
        .map(|(idx, pk_bytes)| {
            let sigil = PublicKey::from_bytes(pk_bytes)
                .map(|pk| Key::sigil_id(&pk))
                .unwrap_or_else(|_| format!("key-{idx}"));
            StoredKeyInfo {
                label: format!("Enclave Key #{}", idx + 1),
                pubkey: URL_SAFE_NO_PAD.encode(pk_bytes),
                sigil: format!("💠{sigil}"),
                role: "author".to_string(),
            }
        })
        .collect();

    Ok(Json(GetKeysResponse { keys }))
}

/// `POST /scope/{name}/head` -> Submits a `request:head` R⬢ to the Usher.
async fn post_scope_head(
    State(state): State<GatewayState>,
    Path(name): Path<String>,
    Json(payload): Json<PostScopeHead>,
) -> Result<Json<PostScopeHeadResponse>, GatewayError> {
    let scope = payload.scope;
    let address = resolve_target_address(payload.as_key.as_deref(), state.default_usher)
        .map_err(|e| GatewayError::BadRequest(e.to_string()))?;

    let author_bytes = pick_signing_key(&state.enclave).await?;
    let mut intent = RhexIntent::new();
    intent.scope = scope;
    intent.author = PublicKey::from_bytes(&author_bytes)
        .map_err(|e| GatewayError::Internal(format!("Invalid author key: {e}")))?;
    intent.usher = address;
    intent.rt = "request:head".to_string();

    let mut req_rhex = Rhex::build_with(&intent, &None, &vec![], &None);
    sign_rhex_author(&state.enclave, &mut req_rhex).await?;

    let req = ChatterRequest {
        version: state.protocol_version,
        address,
        request: ChatterRequestType::Submit(req_rhex),
    };

    let responses = comms::submit::submit(vec![req])
        .await
        .map_err(|e| GatewayError::Internal(e.to_string()))?;

    let Some(first) = responses.first() else {
        return Ok(Json(PostScopeHeadResponse {
            head: None,
            status: 2,
        }));
    };

    match &first.response {
        ChatterResponseType::Accepted(_) => {
            let Some(reply_rhex) = first.payload.first() else {
                return Ok(Json(PostScopeHeadResponse {
                    head: None,
                    status: 2,
                }));
            };
            // `request/mod.rs` packs `RhexData::Binary(cbor2::to_canonical_vec(&head)?)`
            let rhex_data: RhexData = cbor2::from_slice(&reply_rhex.data)
                .map_err(|e| GatewayError::Internal(format!("Invalid RhexData CBOR: {e}")))?;
            let head_opt: Option<[u8; 32]> = match rhex_data {
                RhexData::Binary(bytes) => cbor2::from_slice(&bytes)
                    .map_err(|e| GatewayError::Internal(format!("Invalid head CBOR: {e}")))?,
                _ => None,
            };
            Ok(Json(PostScopeHeadResponse {
                head: head_opt.map(|h| URL_SAFE_NO_PAD.encode(h)),
                status: 0,
            }))
        }
        ChatterResponseType::Rejected(_) => Ok(Json(PostScopeHeadResponse {
            head: None,
            status: 1,
        })),
        _ => Ok(Json(PostScopeHeadResponse {
            head: None,
            status: 2,
        })),
    }
}

/// `POST /scope/{name}` -> Submits a `request:rhex` R⬢ with `identifiers` to the Usher.
async fn post_scope(
    State(state): State<GatewayState>,
    // FIXME: Path is broken because we rely on payload because of root.
    // It should not be like that.
    Path(name): Path<String>,
    Json(payload): Json<PostScope>,
) -> Result<Json<PostScopeResponse>, GatewayError> {
    let scope = payload.scope;
    let address = resolve_target_address(payload.as_key.as_deref(), state.default_usher)
        .map_err(|e| GatewayError::BadRequest(e.to_string()))?;

    let data = if payload.identifiers.len() == 0 {
        RhexData::None
    } else {
        let data_bytes = cbor2::to_canonical_vec(&RtRequestRhex {
            identifiers: payload.identifiers,
        })
        .map_err(|e| GatewayError::Internal(e.to_string()))?;

        RhexData::Binary(data_bytes)
    };

    let author_bytes = pick_signing_key(&state.enclave).await?;
    let mut intent = RhexIntent::new();
    intent.scope = scope.clone();
    intent.author = PublicKey::from_bytes(&author_bytes)
        .map_err(|e| GatewayError::Internal(format!("Invalid author key: {e}")))?;
    intent.usher = address;
    intent.rt = "request:rhex".to_string();
    intent.data_hash = Some(data.get_data_hash());

    let mut req_rhex = Rhex::build_with(
        &intent,
        &None,
        &vec![],
        &Some(
            data.to_vec()
                .map_err(|e| GatewayError::Internal(format!("Can't serialize data: {e}")))?,
        ),
    );
    sign_rhex_author(&state.enclave, &mut req_rhex).await?;

    let req = ChatterRequest {
        version: state.protocol_version,
        address,
        request: ChatterRequestType::Submit(req_rhex),
    };

    let responses = comms::submit::submit(vec![req])
        .await
        .map_err(|e| GatewayError::Internal(e.to_string()))?;

    let Some(first) = responses.first() else {
        return Err(GatewayError::Internal("Empty response from Usher".into()));
    };

    let rhex = first.payload.iter().map(rhex_to_web).collect::<Vec<_>>();
    let summary = format!("Scope '{scope}': {} record(s) returned", rhex.len());
    Ok(Json(PostScopeResponse {
        rhex,
        response: summary,
    }))
}

/// `POST /template` -> Loads HTML template for `(scope, record_type, version)`.
async fn post_template(
    State(state): State<GatewayState>,
    Json(payload): Json<PostTemplate>,
) -> Result<Json<GetTemplateResponse>, GatewayError> {
    /* let scope_dir = if payload.scope.is_empty() {
        "-root-"
    } else {
        &payload.scope
    };
    let record_type = payload.record_type.replace(":", "_");
    let path = format!(
        "templates/scopes/{}/{}_v{}.html",
        scope_dir, record_type, payload.version
    );
    let html = tokio::fs::read_to_string(&path).await.map_err(|_| {
        GatewayError::NotFound(format!(
            "Template not found for {}/{} v{}",
            payload.scope, payload.record_type, payload.version
        ))
    })?;*/
    let fields = state
        .codecs
        .web_form(&payload.record_type)
        .ok_or_else(|| GatewayError::NotFound(format!("No codec for {}", payload.record_type)))?;

    Ok(Json(GetTemplateResponse { fields }))
}

/// `POST /append` -> Signs with local `Enclave` (or delegates via `token`), then runs UsherSign -> QuorumSign -> Submit.
async fn post_append(
    State(state): State<GatewayState>,
    Json(payload): Json<PostAppend>,
) -> Result<Json<PostAppendResponse>, GatewayError> {
    let intent = web_intent_to_rhex(&payload.input)
        .map_err(|e| GatewayError::BadRequest(format!("Invalid intent: {e}")))?;
    let address = PublicKey::from_bytes(&intent.usher)
        .map_err(|e| GatewayError::BadRequest(format!("Invalid usher key: {e}")))?;

    let mut rhex = Rhex::build_with(&intent, &None, &vec![], &None);

    // Stage 1: AuthorSign (using local Enclave if key is present; otherwise remote AuthorSign with `token`)
    let has_local_key = {
        let enclave = state.enclave.read().await;
        enclave.keys.contains(intent.author.as_bytes())
    };

    if has_local_key {
        sign_rhex_author(&state.enclave, &mut rhex).await?;
    } else {
        let token_bytes = match payload.token {
            Some(t) if !t.trim().is_empty() => URL_SAFE_NO_PAD
                .decode(t.trim())
                .map_err(|e| GatewayError::BadRequest(format!("Invalid token base64: {e}")))?,
            _ => vec![],
        };
        run_remote_author_sign(state.protocol_version, address, &mut rhex, token_bytes)
            .await
            .map_err(|e| GatewayError::Internal(e.to_string()))?;
    }

    if payload.request_type == 1 {
        return Ok(Json(PostAppendResponse {
            action: AppendStage::AuthorSigned as u8,
            status: 0,
        }));
    }

    // Stage 2: UsherSign
    run_usher_sign(state.protocol_version, address, &mut rhex)
        .await
        .map_err(|e| GatewayError::Internal(e.to_string()))?;
    if payload.request_type == 2 {
        return Ok(Json(PostAppendResponse {
            action: AppendStage::UsherSigned as u8,
            status: 0,
        }));
    }

    // Stage 3: QuorumSign
    run_quorum_sign(state.protocol_version, address, &mut rhex)
        .await
        .map_err(|e| GatewayError::Internal(e.to_string()))?;
    if payload.request_type == 3 {
        return Ok(Json(PostAppendResponse {
            action: AppendStage::QuorumAcquiringOrMet as u8,
            status: 0,
        }));
    }

    // Stage 4: Final Submit
    let final_rhex = finalize(&rhex).map_err(|e| GatewayError::Internal(e.to_string()))?;
    let submit_req = ChatterRequest {
        version: state.protocol_version,
        address,
        request: ChatterRequestType::Submit(final_rhex),
    };
    let resp = comms::submit::submit(vec![submit_req])
        .await
        .map_err(|e| GatewayError::Internal(e.to_string()))?;

    match resp.first().map(|r| &r.response) {
        Some(ChatterResponseType::Appended { .. }) => Ok(Json(PostAppendResponse {
            action: AppendStage::FinalSubmissionSuccessful as u8,
            status: 0,
        })),
        Some(ChatterResponseType::Rejected(_)) => Ok(Json(PostAppendResponse {
            action: AppendStage::FinalSubmissionSuccessful as u8,
            status: 1,
        })),
        _ => Ok(Json(PostAppendResponse {
            action: AppendStage::FinalSubmissionSuccessful as u8,
            status: 2,
        })),
    }
}

// ============================================================================
// Enclave & Chatter Helpers
// ============================================================================

async fn pick_signing_key(enclave: &Arc<RwLock<Enclave>>) -> Result<[u8; 32], GatewayError> {
    let guard = enclave.read().await;
    guard
        .keys
        .iter()
        .next()
        .copied()
        .ok_or_else(|| GatewayError::Internal("No keys loaded in Enclave".into()))
}

async fn sign_rhex_author(
    enclave: &Arc<RwLock<Enclave>>,
    rhex: &mut Rhex,
) -> Result<(), GatewayError> {
    let hash = rhex.get_hash(RhexSignatureType::Author);
    let sig = {
        let guard = enclave.read().await;
        guard
            .sign(&rhex.intent.author, &hash)
            .map_err(|e| GatewayError::Internal(format!("Enclave sign failed: {e}")))?
    };
    rhex.sigs.push(RhexSignature {
        pk: AgileKey {
            algo: RhexSigAlgo::Ed25519,
            key_bytes: rhex.intent.author.to_vec(),
        },
        sig: sig.to_vec(),
        t: RhexSignatureType::Author,
    });
    Ok(())
}

async fn run_remote_author_sign(
    version: u16,
    address: PublicKey,
    rhex: &mut Rhex,
    token: Vec<u8>,
) -> Result<()> {
    let req = ChatterRequest {
        version,
        address,
        request: ChatterRequestType::AuthorSign {
            intent: rhex.intent.clone(),
            token,
        },
    };
    let response = comms::submit::submit(vec![req]).await?;
    match &response
        .first()
        .ok_or_else(|| anyhow::anyhow!("Empty response"))?
        .response
    {
        ChatterResponseType::AuthorSignResponse { intent_hash, sig } => {
            if intent_hash != &rhex.intent.get_hash() {
                bail!("Intent hash mismatch on AuthorSignResponse");
            }
            rhex.sigs.push(sig.clone());
            Ok(())
        }
        ChatterResponseType::Rejected(status) => bail!("AuthorSign rejected: {:?}", status),
        other => bail!("Unexpected AuthorSign response: {:?}", other),
    }
}

async fn run_usher_sign(version: u16, address: PublicKey, rhex: &mut Rhex) -> Result<()> {
    let req = ChatterRequest {
        version,
        address,
        request: ChatterRequestType::UsherSign {
            intent: rhex.intent.clone(),
            sigs: rhex.sigs.clone(),
        },
    };
    let response = comms::submit::submit(vec![req]).await?;
    match &response
        .first()
        .ok_or_else(|| anyhow::anyhow!("Empty response"))?
        .response
    {
        ChatterResponseType::UsherSignResponse {
            usher_hash,
            context,
            sig,
        } => {
            rhex.context = Some(context.clone());
            rhex.sigs.push(sig.clone());
            let expected = rhex.get_hash(RhexSignatureType::Usher);
            if usher_hash != &expected {
                bail!("Usher hash mismatch on UsherSignResponse");
            }
            Ok(())
        }
        ChatterResponseType::Rejected(status) => bail!("UsherSign rejected: {:?}", status),
        other => bail!("Unexpected UsherSign response: {:?}", other),
    }
}

async fn run_quorum_sign(version: u16, address: PublicKey, rhex: &mut Rhex) -> Result<()> {
    let context = rhex
        .context
        .clone()
        .ok_or_else(|| anyhow::anyhow!("Missing context before QuorumSign"))?;
    let req = ChatterRequest {
        version,
        address,
        request: ChatterRequestType::QuorumSign {
            intent: rhex.intent.clone(),
            context,
            sigs: rhex.sigs.clone(),
        },
    };
    let response = comms::submit::submit(vec![req]).await?;
    match &response
        .first()
        .ok_or_else(|| anyhow::anyhow!("Empty response"))?
        .response
    {
        ChatterResponseType::QuorumSignResponse { sig_hash, sig } => {
            let quorum_time = match sig.t {
                RhexSignatureType::Quorum(t) => t,
                _ => bail!("Expected Quorum signature type"),
            };
            let expected = rhex.get_hash(RhexSignatureType::Quorum(quorum_time));
            if &expected != sig_hash {
                bail!("Quorum hash mismatch");
            }
            rhex.sigs.push(sig.clone());
            Ok(())
        }
        ChatterResponseType::Rejected(status) => bail!("QuorumSign rejected: {:?}", status),
        other => bail!("Unexpected QuorumSign response: {:?}", other),
    }
}

fn finalize(rhex: &Rhex) -> Result<Rhex> {
    let mut r = rhex.clone();
    r.sort_sigs();
    let iroh = r.to_iroh()?;
    let hash = iroh.to_hash()?;
    r.curr = Some(*hash.as_bytes());
    Ok(r)
}

// ============================================================================
// Wire <-> DAG Type Conversions
// ============================================================================

fn decode_32(encoded: &str) -> Result<[u8; 32]> {
    let bytes = URL_SAFE_NO_PAD.decode(encoded)?;
    bytes
        .try_into()
        .map_err(|_| anyhow::anyhow!("Expected 32 bytes for key/hash"))
}

fn resolve_target_address(as_key: Option<&str>, default_usher: PublicKey) -> Result<PublicKey> {
    match as_key {
        Some(k) if !k.trim().is_empty() => Ok(PublicKey::from_bytes(&decode_32(k.trim())?)?),
        _ => Ok(default_usher),
    }
}

pub fn web_intent_to_rhex(w: &WebRhexIntent) -> Result<RhexIntent> {
    Ok(RhexIntent {
        prev: if w.prev.is_empty() {
            None
        } else {
            Some(decode_32(&w.prev)?)
        },
        nonce: RhexIntent::gen_nonce(),
        scope: w.scope.clone(),
        author: PublicKey::from_bytes(&decode_32(&w.author)?)?,
        usher: PublicKey::from_bytes(&decode_32(&w.usher)?)?,
        schema: if w.schema.is_empty() {
            None
        } else {
            Some(w.schema.clone())
        },
        rt: w.rt.clone(),
        data_hash: if w.data_hash.is_empty() {
            None
        } else {
            Some(decode_32(&w.data_hash)?)
        },
    })
}

pub fn rhex_to_web(r: &Rhex) -> WebRhex {
    WebRhex {
        intent: WebRhexIntent {
            prev: r
                .intent
                .prev
                .map(|p| URL_SAFE_NO_PAD.encode(p))
                .unwrap_or_default(),
            scope: r.intent.scope.clone(),
            author: URL_SAFE_NO_PAD.encode(r.intent.author),
            usher: URL_SAFE_NO_PAD.encode(r.intent.usher),
            schema: r.intent.schema.clone().unwrap_or_default(),
            rt: r.intent.rt.clone(),
            data_hash: r
                .intent
                .data_hash
                .map(|h| URL_SAFE_NO_PAD.encode(h))
                .unwrap_or_default(),
        },
        context: r.context.as_ref().map(|c| WebRhexContext {
            at: c.at,
            s: c.s
                .as_ref()
                .map(|sp| (sp.s_ref.clone(), URL_SAFE_NO_PAD.encode(&sp.s_data))),
        }),
        sigs: r.sigs.iter().map(sig_to_web).collect(),
        data: r.data.clone(),
        data_view: decode_web_rhex_data(&r.data),
    }
}

fn decode_web_rhex_data(raw: &[u8]) -> WebRhexData {
    if raw.is_empty() {
        return WebRhexData::None;
    }
    let rd = cbor2::from_slice::<RhexData>(raw).unwrap();
    match rd {
        RhexData::None => WebRhexData::None,
        RhexData::Json(bytes) => {
            let json = serde_json::from_slice(&bytes).unwrap_or_else(|_| {
                serde_json::Value::String(String::from_utf8_lossy(&bytes).into_owned())
            });
            WebRhexData::Json { json }
        }
        RhexData::Binary(bytes) => WebRhexData::Binary {
            base64url: URL_SAFE_NO_PAD.encode(&bytes),
        },
        RhexData::Mixed { meta, binary } => {
            let meta_val = serde_json::from_slice(&meta).unwrap_or_else(|_| {
                serde_json::Value::String(String::from_utf8_lossy(&meta).into_owned())
            });
            WebRhexData::Mixed {
                meta: meta_val,
                base64url: URL_SAFE_NO_PAD.encode(&binary),
            }
        }
        RhexData::Removed(reason) => WebRhexData::Removed { reason },
    }
}

fn sig_to_web(s: &RhexSignature) -> WebRhexSignature {
    let kind = match s.pk.algo {
        RhexSigAlgo::Ed25519 => "ed25519",
    };
    let t = match s.t {
        RhexSignatureType::Author => "author",
        RhexSignatureType::Usher => "usher",
        RhexSignatureType::Quorum(_) => "quorum",
        RhexSignatureType::Observer(_) => "observer",
        RhexSignatureType::Other => "other",
    };
    WebRhexSignature {
        key: WebAgileKey {
            kind: kind.to_string(),
            key: URL_SAFE_NO_PAD.encode(&s.pk.key_bytes),
        },
        sig: URL_SAFE_NO_PAD.encode(&s.sig),
        t: t.to_string(),
    }
}
