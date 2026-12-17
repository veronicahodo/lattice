use std::sync::Arc;

use axum::{
    Json,
    extract::{Path, State},
    http::header,
    response::{IntoResponse, Response},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use lattice::comms::chatter::{ChatterRequest, ChatterRequestType, ChatterResponseType};
use key::Key;
use rhex::{
    Rhex,
    data::RhexData,
    intent::RhexIntent,
    rt_structs::{
        lattice::RtLatticeGenesis,
        request::RtRequestRhex,
        scope::LineageReport,
    },
};
use lattice::util::log;

use super::{
    GatewayError, GatewayState,
    append::{pick_signing_sigil, resolve_author_sigil, sign_rhex_query},
    convert::rhex_to_web,
    types::*,
};

/// `GET /keys` -> Lists public keys currently loaded in `Enclave`.
pub async fn get_keys(
    State(state): State<GatewayState>,
) -> Result<Json<GetKeysResponse>, GatewayError> {
    let enclave = state.enclave.read().await;
    let keys = enclave
        .sigil_ids
        .iter()
        .enumerate()
        .map(|(idx, sigil_bytes)| {
            let sigil = Key::format_sigil_10(sigil_bytes);
            let pubkey = enclave
                .sigils
                .get(sigil_bytes)
                .map(|pk| URL_SAFE_NO_PAD.encode(pk.as_bytes()))
                .unwrap_or_default();
            StoredKeyInfo {
                label: format!("Enclave Key #{}", idx + 1),
                pubkey,
                sigil: format!("💠{sigil}"),
                role: "author".to_string(),
            }
        })
        .collect();

    let default_usher = URL_SAFE_NO_PAD.encode(state.default_usher.as_bytes());
    drop(enclave);
    let ushers = state
        .usher_pool
        .known_ushers(state.default_usher)
        .await
        .into_iter()
        .enumerate()
        .map(|(idx, pk)| StoredKeyInfo {
            label: if pk == state.default_usher {
                "Default Usher".to_string()
            } else {
                format!("Usher #{}", idx + 1)
            },
            pubkey: URL_SAFE_NO_PAD.encode(pk.as_bytes()),
            sigil: log::short_key(&pk),
            role: if pk == state.default_usher {
                "default".to_string()
            } else {
                "usher".to_string()
            },
        })
        .collect();
    let genesis_ms = resolve_genesis_ms(&state).await;
    Ok(Json(GetKeysResponse { keys, ushers, genesis_ms, default_usher }))
}

/// `POST /scope/{name}/head` -> Submits a `query:head` R⬢ to the Usher.
pub async fn post_scope_head(
    State(state): State<GatewayState>,
    Path(_name): Path<String>,
    Json(payload): Json<PostScopeHead>,
) -> Result<Json<PostScopeHeadResponse>, GatewayError> {
    let scope = payload.scope;
    let address = state.usher_pool.pick_for_scope(&scope, state.default_usher).await;

    let author_sigil = resolve_author_sigil(payload.as_key.as_deref(), &state.enclave).await?;
    let mut intent = RhexIntent::new();
    intent.scope = scope;
    intent.author = author_sigil;
    intent.usher = address;
    intent.rt = "query:head".to_string();

    let mut req_rhex = Rhex::build_with(&intent, &None, &vec![], &None);
    sign_rhex_query(&state.enclave, &mut req_rhex).await?;

    let req = ChatterRequest {
        version: state.protocol_version,
        address,
        request: ChatterRequestType::Submit(req_rhex),
    };

    let responses = state.client.send(vec![req])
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

/// `POST /scope/{name}` -> Submits a `query:rhex` R⬢ with `identifiers` to the Usher.
pub async fn post_scope(
    State(state): State<GatewayState>,
    // FIXME: Path is broken because we rely on payload because of root.
    // It should not be like that.
    Path(_name): Path<String>,
    Json(payload): Json<PostScope>,
) -> Result<Json<PostScopeResponse>, GatewayError> {
    let scope = payload.scope;
    let address = state.usher_pool.pick_for_scope(&scope, state.default_usher).await;

    let data = if payload.identifiers.is_empty() && payload.include_data.is_none() {
        RhexData::None
    } else {
        let data_bytes = cbor2::to_canonical_vec(&RtRequestRhex {
            identifiers: payload.identifiers,
            include_data: payload.include_data,
            max_inline_bytes: None,
        })
        .map_err(|e| GatewayError::Internal(e.to_string()))?;

        RhexData::Binary(data_bytes)
    };

    let author_sigil = resolve_author_sigil(payload.as_key.as_deref(), &state.enclave).await?;
    let mut intent = RhexIntent::new();
    intent.scope = scope.clone();
    intent.author = author_sigil;
    intent.usher = address;
    intent.rt = "query:rhex".to_string();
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
    sign_rhex_query(&state.enclave, &mut req_rhex).await?;

    let req = ChatterRequest {
        version: state.protocol_version,
        address,
        request: ChatterRequestType::Submit(req_rhex),
    };

    let responses = state.client.send(vec![req])
        .await
        .map_err(|e| GatewayError::Internal(e.to_string()))?;

    let Some(first) = responses.first() else {
        return Err(GatewayError::Internal("Empty response from Usher".into()));
    };
    if let ChatterResponseType::Rejected(reasons) = &first.response {
        let msg = reasons
            .iter()
            .map(|r| r.to_string())
            .collect::<Vec<_>>()
            .join("; ");
        return Err(GatewayError::BadRequest(msg));
    }

    let rhex = first
        .payload
        .iter()
        .map(|r| rhex_to_web(r, &state.codecs))
        .collect::<Vec<_>>();
    log::debug(state.verbose, "scope", format!("fetched '{}' ({} record(s))", log::scope_label(&scope), rhex.len()));
    let summary = format!("Scope '{scope}': {} record(s) returned", rhex.len());
    Ok(Json(PostScopeResponse {
        rhex,
        response: summary,
    }))
}

/// `POST /template` -> Loads HTML template for `(scope, record_type, version)`.
pub async fn post_template(
    State(state): State<GatewayState>,
    Json(payload): Json<PostTemplate>,
) -> Result<Response, GatewayError> {
    let cache_key = (payload.record_type.clone(), payload.version);
    if let Some(cached) = state.template_cache.read().await.get(&cache_key) {
        return Ok((
            [(header::CACHE_CONTROL, "public, max-age=3600")],
            Json(GetTemplateResponse {
                fields: cached.as_ref().clone(),
            }),
        )
            .into_response());
    }

    let fields = state.codecs.web_form(&payload.record_type).unwrap_or_else(|| {
        use lattice::web::{WebField, WebFieldKind, WebFormItem, WebPanel, WebWidget, WebWidth};
        if payload.record_type == "value:set" {
            vec![WebFormItem::Panel(
                WebPanel::new(
                    "Set Value",
                    vec![
                        WebFormItem::Field(
                            WebField::new("key", "Key", WebFieldKind::Text, serde_json::json!(""))
                                .with_width(WebWidth::Half),
                        ),
                        WebFormItem::Field(
                            WebField::new("value", "Value (JSON or string)", WebFieldKind::Json, serde_json::json!(""))
                                .with_widget(WebWidget::Textarea)
                                .with_width(WebWidth::Full),
                        ),
                    ],
                )
                .with_icon("sliders"),
            )]
        } else {
            vec![WebFormItem::Panel(
                WebPanel::new(
                    &format!("{} Payload", payload.record_type),
                    vec![WebFormItem::Field(
                        WebField::new("payload", "JSON Data", WebFieldKind::Json, serde_json::json!({}))
                            .with_widget(WebWidget::Textarea)
                            .with_width(WebWidth::Full),
                    )],
                )
                .with_icon("file_text"),
            )]
        }
    });

    let arc_fields = Arc::new(fields.clone());
    state
        .template_cache
        .write()
        .await
        .insert(cache_key, arc_fields);

    Ok((
        [(header::CACHE_CONTROL, "public, max-age=3600")],
        Json(GetTemplateResponse { fields }),
    )
        .into_response())
}



// ============================================================================
// Swarm Control Lens & `record:data` Encryption Handler Endpoints
// ============================================================================


pub async fn resolve_genesis_ms(state: &GatewayState) -> Option<i64> {
    if let Some(ms) = *state.genesis_ms.read().await {
        return Some(ms);
    }
    let author_sigil = pick_signing_sigil(&state.enclave).await.ok()?;
    let mut intent = RhexIntent::new();
    intent.scope = "".to_string();
    intent.author = author_sigil;
    intent.usher = state.default_usher;
    intent.rt = "query:rhex".to_string();

    let mut req_rhex = Rhex::build_with(&intent, &None, &vec![], &None);
    sign_rhex_query(&state.enclave, &mut req_rhex).await.ok()?;
    let req = ChatterRequest {
        version: state.protocol_version,
        address: state.default_usher,
        request: ChatterRequestType::Submit(req_rhex),
    };
    let responses = state.client.send(vec![req]).await.ok()?;
    let first = responses.first()?;
    for r in &first.payload {
        if r.intent.rt == "lattice:genesis" {
            if let Ok(rd) = cbor2::from_slice::<RhexData>(&r.data) {
                let at_opt = match rd {
                    RhexData::Binary(b) => cbor2::from_slice::<RtLatticeGenesis>(&b).ok().map(|g| g.at),
                    RhexData::Json(b) => serde_json::from_slice::<RtLatticeGenesis>(&b).ok().map(|g| g.at),
                    _ => None,
                };
                if let Some(ms) = at_opt {
                    *state.genesis_ms.write().await = Some(ms);
                    return Some(ms);
                }
            }
        }
    }
    None
}

#[derive(Clone, serde::Serialize)]
pub struct WebLineageHop {
    pub scope: String,
    pub genesis_hash: Option<String>,
    pub parent_create_hash: Option<String>,
    pub parent_at: Option<u64>,
    pub genesis_at: u64,
}

#[derive(Clone, serde::Serialize)]
pub struct PostScopeLineageResponse {
    pub verified: bool,
    pub root_genesis_hash: Option<String>,
    pub hops: Vec<WebLineageHop>,
    pub error: Option<String>,
}

/// `POST /scope/{name}/lineage` -> Verifies causal & temporal lineage via `usher-iroh` (`query:lineage`),
/// caching verified responses in `GatewayState::lineage_cache`.
pub async fn post_scope_lineage(
    State(state): State<GatewayState>,
    Path(name): Path<String>,
    Json(payload): Json<PostScopeHead>,
) -> Result<Json<PostScopeLineageResponse>, GatewayError> {
    let raw_scope = if !payload.scope.is_empty() { payload.scope } else { name };
    let scope_name = if raw_scope == "-root-" { String::new() } else { raw_scope };

    if let Some(cached) = state.lineage_cache.read().await.get(&scope_name).cloned() {
        return Ok(Json(cached));
    }

    let address = state.default_usher;
    let author_sigil = resolve_author_sigil(payload.as_key.as_deref(), &state.enclave).await?;

    let mut intent = RhexIntent::new();
    intent.scope = scope_name.clone();
    intent.author = author_sigil;
    intent.usher = address;
    intent.rt = "query:lineage".to_string();
    let mut req_rhex = Rhex::build_with(&intent, &None, &vec![], &None);
    sign_rhex_query(&state.enclave, &mut req_rhex).await?;

    let req = ChatterRequest {
        version: state.protocol_version,
        address,
        request: ChatterRequestType::Submit(req_rhex),
    };
    let responses = state
        .client
        .send(vec![req])
        .await
        .map_err(|e| GatewayError::Internal(e.to_string()))?;
    let Some(first) = responses.first() else {
        return Ok(Json(PostScopeLineageResponse {
            verified: false,
            root_genesis_hash: None,
            hops: vec![],
            error: Some(format!("No response from usher for '{scope_name}' lineage")),
        }));
    };

    let reply_rhex = match &first.response {
        ChatterResponseType::Accepted(_) => first.payload.first().ok_or_else(|| {
            GatewayError::Internal(format!("Empty lineage payload for '{scope_name}'"))
        })?,
        ChatterResponseType::Rejected(reasons) => {
            return Err(GatewayError::BadRequest(format!(
                "query:lineage rejected on '{scope_name}': {reasons:?}"
            )));
        }
        other => {
            return Err(GatewayError::Internal(format!(
                "Unexpected query:lineage response on '{scope_name}': {other:?}"
            )));
        }
    };

    let report: LineageReport = match RhexData::from_slice(&reply_rhex.data) {
        Ok(RhexData::Json(j)) => serde_json::from_slice(&j)
            .map_err(|e| GatewayError::Internal(format!("Invalid LineageReport JSON: {e}")))?,
        _ => {
            return Err(GatewayError::Internal(format!(
                "Invalid RhexData type in query:lineage response for '{scope_name}'"
            )));
        }
    };

    let proof_times: std::collections::HashMap<[u8; 32], u64> = report
        .proof_records
        .iter()
        .filter_map(|r| Some((r.curr?, r.context.as_ref()?.at)))
        .collect();

    let resp = PostScopeLineageResponse {
        verified: report.verified,
        root_genesis_hash: report.root_genesis_hash.map(|h| URL_SAFE_NO_PAD.encode(h)),
        hops: report
            .hops
            .into_iter()
            .map(|h| {
                let genesis_at = h
                    .genesis_hash
                    .and_then(|g| proof_times.get(&g).copied())
                    .or(h.parent_at)
                    .unwrap_or(0);
                WebLineageHop {
                    scope: h.scope,
                    genesis_hash: h.genesis_hash.map(|g| URL_SAFE_NO_PAD.encode(g)),
                    parent_create_hash: h.parent_create_hash.map(|p| URL_SAFE_NO_PAD.encode(p)),
                    parent_at: h.parent_at,
                    genesis_at,
                }
            })
            .collect(),
        error: report.error,
    };

    if resp.verified {
        state
            .lineage_cache
            .write()
            .await
            .insert(scope_name, resp.clone());
    }
    Ok(Json(resp))
}



