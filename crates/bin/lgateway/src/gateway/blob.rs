use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Result, bail};
use axum::{
    Json,
    body::Body,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::Response,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use lattice::comms::{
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BlobUploadStatus {
    Uploading,
    Complete,
    Failed,
}

#[derive(Debug, Clone, Serialize)]
pub struct BlobUploadJob {
    pub job_id: String,
    pub status: BlobUploadStatus,
    pub bytes_sent: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hash_hex: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mime: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing)]
    pub updated_ms: u64,
}

#[derive(Debug, Deserialize)]
pub struct GetBlobQuery {
    pub scope: Option<String>,
    pub as_key: Option<String>,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// `POST /blob?scope=...&mime=...&as_key=...`
/// Validates auth and opens the `rhex-blob/v1` push stream, then offloads body streaming
/// to a background task and returns `202 Accepted` with `{ job_id, status: "uploading" }`.
pub async fn post_blob(
    State(state): State<GatewayState>,
    Query(q): Query<PostBlobQuery>,
    body: Body,
) -> Result<(StatusCode, Json<BlobUploadJob>), GatewayError> {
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

    let job_id = format!("blob_{}_{:08x}", now_ms(), rand::random::<u32>());
    let initial_job = BlobUploadJob {
        job_id: job_id.clone(),
        status: BlobUploadStatus::Uploading,
        bytes_sent: 0,
        hash: None,
        hash_hex: None,
        size: None,
        mime: q.mime.clone(),
        error: None,
        updated_ms: now_ms(),
    };

    {
        let mut jobs = state.blob_jobs.write().await;
        let cutoff = now_ms().saturating_sub(3_600_000);
        jobs.retain(|_, j| j.status == BlobUploadStatus::Uploading || j.updated_ms >= cutoff);
        jobs.insert(job_id.clone(), initial_job.clone());
    }

    let jobs_bg = state.blob_jobs.clone();
    let job_id_bg = job_id.clone();
    let mime_bg = q.mime;
    tokio::spawn(async move {
        let mut stream = body.into_data_stream();
        let mut bytes_sent: u64 = 0;

        let upload_res: Result<BlobStreamReply> = async {
            while let Some(chunk_res) = stream.next().await {
                let chunk = chunk_res.map_err(|e| anyhow::anyhow!("Stream read error: {e}"))?;
                if !chunk.is_empty() {
                    send.write_all(&chunk)
                        .await
                        .map_err(|e| anyhow::anyhow!("Blob write error: {e}"))?;
                    bytes_sent = bytes_sent.saturating_add(chunk.len() as u64);
                    if let Ok(mut jobs) = jobs_bg.try_write()
                        && let Some(j) = jobs.get_mut(&job_id_bg)
                    {
                        j.bytes_sent = bytes_sent;
                        j.updated_ms = now_ms();
                    }
                }
            }
            send.finish()
                .map_err(|e| anyhow::anyhow!("Blob finish error: {e}"))?;
            let done: BlobStreamReply = read_cbor_frame(&mut recv).await?;
            if !done.ok {
                bail!("{}", done.error.unwrap_or_else(|| "Blob push failed".into()));
            }
            Ok(done)
        }
        .await;

        let mut jobs = jobs_bg.write().await;
        if let Some(j) = jobs.get_mut(&job_id_bg) {
            j.bytes_sent = bytes_sent;
            j.updated_ms = now_ms();
            match upload_res {
                Ok(done) => {
                    j.status = BlobUploadStatus::Complete;
                    j.hash = done.hash.map(|h| URL_SAFE_NO_PAD.encode(h));
                    j.hash_hex = done.hash.map(hex::encode);
                    j.size = done.size.or(Some(bytes_sent));
                    j.mime = done.mime.or(mime_bg);
                }
                Err(e) => {
                    j.status = BlobUploadStatus::Failed;
                    j.error = Some(e.to_string());
                }
            }
        }
    });

    Ok((StatusCode::ACCEPTED, Json(initial_job)))
}

/// `GET /blob/status/{job_id}` -> Polls background blob upload progress and final hash.
pub async fn get_blob_status(
    Path(job_id): Path<String>,
    State(state): State<GatewayState>,
) -> Result<Json<BlobUploadJob>, GatewayError> {
    let jobs = state.blob_jobs.read().await;
    let job = jobs
        .get(&job_id)
        .cloned()
        .ok_or_else(|| GatewayError::NotFound(format!("Upload job '{job_id}' not found")))?;
    Ok(Json(job))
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

    let token = lattice::comms::blob::fetch_blob_cap_token(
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

    let (total_size, mime_opt) = lattice::comms::blob::query_blob_head(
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

    let (tx, rx) = mpsc::channel::<Result<Vec<u8>, std::io::Error>>(lattice::comms::blob::FUNNEL_LOOKAHEAD + 2);
    if content_len > 0 {
        let ep_bg = state.client.endpoint.clone();
        let enc_bg = state.enclave.clone();
        let scope_bg = scope.clone();
        let token_bg = token.clone();
        tokio::spawn(async move {
            if let Err(e) = lattice::comms::blob::run_sliding_window_funnel(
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
