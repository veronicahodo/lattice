use anyhow::{Result, bail};
use axum::{
    Json,
    body::Body,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::Response,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use comms::{
    BLOB_PROTOCOL,
    blob::{BlobStreamReply, BlobStreamRequest, read_cbor_frame, write_cbor_frame},
};
use futures_lite::StreamExt;
use rhex::{Rhex, intent::RhexIntent};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

use super::{
    GatewayError, GatewayState,
    append::{resolve_author_endpoint, resolve_author_sigil, sign_rhex_query},
    convert::decode_32,
};

#[derive(Debug, Deserialize)]
pub struct PostBlobQuery {
    #[serde(default)]
    pub scope: String,
    pub mime: Option<String>,
    pub as_key: Option<String>,
    pub rt: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct PostBlobResponse {
    pub hash: String,
    pub hash_hex: String,
    pub size: u64,
    pub mime: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct GetBlobQuery {
    pub scope: Option<String>,
    pub as_key: Option<String>,
}

/// `POST /blob?scope=...&mime=...&as_key=...`
/// Streams request body directly to `default_usher` over `rhex-blob/v1` without buffering in RAM.
pub async fn post_blob(
    State(state): State<GatewayState>,
    Query(q): Query<PostBlobQuery>,
    body: Body,
) -> Result<Json<PostBlobResponse>, GatewayError> {
    let author_sigil = resolve_author_sigil(q.as_key.as_deref(), &state.enclave).await?;

    let mut intent = RhexIntent::new();
    intent.scope = q.scope.clone();
    intent.author = author_sigil;
    intent.usher = state.default_usher;
    intent.rt = q
        .rt
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("record:data")
        .to_string();
    let mut auth_rhex = Rhex::build_with(&intent, &None, &vec![], &None);
    sign_rhex_query(&state.enclave, &mut auth_rhex).await?;

    let conn = state
        .client
        .endpoint
        .connect(state.default_usher, BLOB_PROTOCOL)
        .await
        .map_err(|e| GatewayError::Internal(format!("Blob connect failed: {e}")))?;
    let (mut send, mut recv) = conn
        .open_bi()
        .await
        .map_err(|e| GatewayError::Internal(format!("Blob stream open failed: {e}")))?;

    write_cbor_frame(
        &mut send,
        &BlobStreamRequest::Push {
            scope: q.scope,
            mime: q.mime.clone(),
            expected_size: None,
            auth_rhex: Some(auth_rhex),
        },
    )
    .await
    .map_err(|e| GatewayError::Internal(e.to_string()))?;

    let ack: BlobStreamReply = read_cbor_frame(&mut recv)
        .await
        .map_err(|e| GatewayError::Internal(e.to_string()))?;
    if !ack.ok {
        return Err(GatewayError::BadRequest(
            ack.error.unwrap_or_else(|| "Blob push rejected".into()),
        ));
    }

    let mut stream = body.into_data_stream();
    while let Some(chunk_res) = stream.next().await {
        let chunk = chunk_res.map_err(|e| GatewayError::BadRequest(format!("Stream read error: {e}")))?;
        if !chunk.is_empty() {
            send.write_all(&chunk)
                .await
                .map_err(|e| GatewayError::Internal(format!("Blob write error: {e}")))?;
        }
    }
    send.finish()
        .map_err(|e| GatewayError::Internal(format!("Blob finish error: {e}")))?;

    let done: BlobStreamReply = read_cbor_frame(&mut recv)
        .await
        .map_err(|e| GatewayError::Internal(e.to_string()))?;
    if !done.ok {
        return Err(GatewayError::Internal(
            done.error.unwrap_or_else(|| "Blob push failed".into()),
        ));
    }
    let hash = done
        .hash
        .ok_or_else(|| GatewayError::Internal("Missing hash from usher".into()))?;
    let size = done.size.unwrap_or(0);

    Ok(Json(PostBlobResponse {
        hash: URL_SAFE_NO_PAD.encode(hash),
        hash_hex: hex::encode(hash),
        size,
        mime: done.mime.or(q.mime),
    }))
}

/// `GET /blob/{ticket}?scope=...&as_key=...`
/// Acquires a short-lived `BlobCapToken`, answers PoP challenge, and streams via HTTP `Range`
/// using a sliding-window multi-usher block funnel.
pub async fn get_blob(
    Path(ticket): Path<String>,
    Query(q): Query<GetBlobQuery>,
    headers: HeaderMap,
    State(state): State<GatewayState>,
) -> Result<Response, GatewayError> {
    let hash = parse_blob_hash(&ticket)
        .map_err(|e| GatewayError::BadRequest(format!("Invalid blob hash '{ticket}': {e}")))?;
    let scope = q.scope.unwrap_or_default();
    let author_sigil = resolve_author_sigil(q.as_key.as_deref(), &state.enclave).await?;
    let author_pk = resolve_author_endpoint(&author_sigil, &state.enclave).await?;

    let token = comms::blob::fetch_blob_cap_token(
        &state.client,
        &state.blob_token_cache,
        &state.enclave,
        state.protocol_version,
        state.default_usher,
        &scope,
        hash,
        author_pk,
    )
    .await
    .map_err(|e| GatewayError::BadRequest(format!("Blob token denied: {e}")))?;

    let (total_size, mime_opt) = comms::blob::query_blob_head(
        &state.client.endpoint,
        &state.enclave,
        state.default_usher,
        &scope,
        hash,
        &token,
        author_pk,
    )
    .await
    .map_err(|e| GatewayError::NotFound(format!("Blob head failed: {e}")))?;

    let range_hdr = headers
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok());
    let (is_partial, start, end) = parse_range_header(range_hdr, total_size)
        .map_err(|e| GatewayError::BadRequest(e.to_string()))?;
    let content_len = if total_size == 0 {
        0
    } else {
        end.saturating_sub(start).saturating_add(1)
    };

    let content_type = mime_opt.unwrap_or_else(|| "application/octet-stream".to_string());
    let peers = vec![state.default_usher];

    let (tx, rx) = mpsc::channel::<Result<Vec<u8>, std::io::Error>>(comms::blob::FUNNEL_LOOKAHEAD + 2);
    if content_len > 0 {
        let ep_bg = state.client.endpoint.clone();
        let enc_bg = state.enclave.clone();
        let scope_bg = scope.clone();
        let token_bg = token.clone();
        tokio::spawn(async move {
            if let Err(e) = comms::blob::run_sliding_window_funnel(
                ep_bg,
                enc_bg,
                peers,
                scope_bg,
                hash,
                start,
                content_len,
                total_size,
                token_bg,
                author_pk,
                tx.clone(),
            )
            .await
            {
                let _ = tx.send(Err(std::io::Error::other(e.to_string()))).await;
            }
        });
    } else {
        drop(tx);
    }

    let body_stream = futures_lite::stream::unfold(rx, |mut rx| async move {
        rx.recv().await.map(|item| (item, rx))
    });
    let body = Body::from_stream(body_stream);

    let mut builder = Response::builder()
        .status(if is_partial { StatusCode::PARTIAL_CONTENT } else { StatusCode::OK })
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_TYPE, content_type)
        .header(header::CONTENT_LENGTH, content_len.to_string());

    if is_partial && total_size > 0 {
        builder = builder.header(
            header::CONTENT_RANGE,
            format!("bytes {start}-{end}/{total_size}"),
        );
    }

    builder
        .body(body)
        .map_err(|e| GatewayError::Internal(e.to_string()))
}

fn parse_blob_hash(s: &str) -> Result<[u8; 32]> {
    let trimmed = s.trim();
    if trimmed.len() == 64 && trimmed.chars().all(|c| c.is_ascii_hexdigit()) {
        let bytes = hex::decode(trimmed)?;
        return bytes
            .try_into()
            .map_err(|_| anyhow::anyhow!("Expected 32-byte hex hash"));
    }
    decode_32(trimmed)
}

fn parse_range_header(hdr: Option<&str>, total_size: u64) -> Result<(bool, u64, u64)> {
    let Some(raw) = hdr else {
        return Ok((false, 0, total_size.saturating_sub(1)));
    };
    if total_size == 0 {
        return Ok((true, 0, 0));
    }
    let spec = raw
        .trim()
        .strip_prefix("bytes=")
        .ok_or_else(|| anyhow::anyhow!("Unsupported Range unit"))?;
    let first = spec.split(',').next().unwrap_or("").trim();
    let (a, b) = first
        .split_once('-')
        .ok_or_else(|| anyhow::anyhow!("Invalid Range syntax"))?;
    if a.is_empty() {
        let suffix: u64 = b.parse()?;
        let start = total_size.saturating_sub(suffix);
        return Ok((true, start, total_size - 1));
    }
    let start: u64 = a.parse()?;
    if start >= total_size {
        bail!("Range start out of bounds");
    }
    let end = if b.is_empty() {
        total_size - 1
    } else {
        b.parse::<u64>()?.min(total_size - 1)
    };
    if end < start {
        bail!("Range end < start");
    }
    Ok((true, start, end))
}

