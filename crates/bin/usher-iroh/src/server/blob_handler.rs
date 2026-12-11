use std::{
    collections::HashMap,
    fmt,
    io::SeekFrom,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::{Result, bail};
use lattice::blobstore::ScopeTier;
use lattice::comms::blob::{
    BlobCapToken, BlobStreamReply, BlobStreamRequest, read_cbor_frame, write_cbor_frame,
};
use iroh::{
    PublicKey,
    endpoint::{Connection, RecvStream, SendStream},
    protocol::{AcceptError, ProtocolHandler},
};
use lattice::{Rhex, rhex::{check::CheckStatus, signature::RhexSignatureType}};
use tokio::{io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt}, sync::Semaphore};

use crate::{config::UsherIrohConfig, log, server::appstate::AppState, usher::{check_delay, record_delay}};

const STREAM_CHUNK_SIZE: usize = 64 * 1024;
const MAX_BLOB_STREAMS_PER_CONN: usize = 64;
const BLOB_IO_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_BLOB_PUSH_BYTES: u64 = 4 * 1024 * 1024 * 1024;

#[derive(Clone)]
pub struct BlobHandler {
    pub config: Arc<UsherIrohConfig>,
    pub appstate: AppState,
}

impl fmt::Debug for BlobHandler {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BlobHandler").finish_non_exhaustive()
    }
}

impl ProtocolHandler for BlobHandler {
    async fn accept(&self, connection: Connection) -> Result<(), AcceptError> {
        let remote_pk = connection.remote_id();
        log::debug(
            self.config.verbose,
            "blob",
            format!("conn {}", log::short_key(&remote_pk)),
        );

        let stream_sem = Arc::new(Semaphore::new(MAX_BLOB_STREAMS_PER_CONN));
        while let Ok((send_stream, recv_stream)) = connection.accept_bi().await {
            let Ok(permit) = stream_sem.clone().try_acquire_owned() else {
                log::warn("blob", format!("stream limit hit for {}", log::short_key(&remote_pk)));
                continue;
            };
            let appstate = self.appstate.clone();
            let config = Arc::clone(&self.config);
            tokio::spawn(async move {
                let _permit = permit;
                if let Err(e) =
                    handle_blob_stream(send_stream, recv_stream, remote_pk, config, appstate).await
                {
                    log::warn("blob", format!("stream error: {e}"));
                }
            });
        }
        Ok(())
    }
}

fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

async fn is_scope_usher(appstate: &AppState, scope_name: &str, pk: &PublicKey, now_gt: u64) -> bool {
    let lattice = appstate.lattice.read().await;
    let Some(scope) = lattice.scopes.get(scope_name) else {
        return false;
    };
    scope
        .ushers_at(now_gt)
        .ok()
        .map(|m| m.values().any(|um| um.contains_key(pk)))
        .unwrap_or(false)
}

async fn scope_tiers_map(appstate: &AppState, self_pk: &PublicKey, now_gt: u64) -> HashMap<String, ScopeTier> {
    let lattice = appstate.lattice.read().await;
    lattice
        .scopes
        .iter()
        .map(|(name, scope)| {
            let tier = crate::gossip::sync::scope_tier_for(scope, self_pk, now_gt);
            (name.clone(), tier)
        })
        .collect()
}

async fn authorize_blob_read(
    appstate: &AppState,
    scope_name: &str,
    hash: &[u8; 32],
    token_opt: Option<&BlobCapToken>,
    remote_pk: &PublicKey,
    now_gt: u64,
    now_ms: u64,
) -> Result<Option<[u8; 32]>> {
    if is_scope_usher(appstate, scope_name, remote_pk, now_gt).await {
        return Ok(None);
    }
    let Some(token) = token_opt else {
        bail!("Unauthorized blob read: peer is not a scope usher and no BlobCapToken provided");
    };
    token.verify(scope_name, hash, now_ms)?;
    let issuer_pk = PublicKey::from_bytes(&token.claims.issued_by)?;
    if !is_scope_usher(appstate, scope_name, &issuer_pk, now_gt).await {
        bail!("BlobCapToken issuer is not an active usher for scope");
    }
    if token.claims.grantee == *remote_pk.as_bytes() {
        Ok(None)
    } else {
        let nonce: [u8; 32] = rand::random();
        Ok(Some(nonce))
    }
}

async fn verify_pop_if_challenged(
    challenge: Option<[u8; 32]>,
    token_opt: Option<&BlobCapToken>,
    recv: &mut RecvStream,
) -> Result<()> {
    let Some(nonce) = challenge else {
        return Ok(());
    };
    let token = token_opt.ok_or_else(|| anyhow::anyhow!("Missing token for PoP"))?;
    let mut sig = [0u8; 64];
    recv.read_exact(&mut sig).await?;
    token.verify_pop(&nonce, &sig)?;
    log::info(
        "cap",
        format!(
            "verified PoP grantee={} scope={}",
            log::short_key(&PublicKey::from_bytes(&token.claims.grantee).unwrap_or_else(|_| PublicKey::from_bytes(&[0u8; 32]).unwrap())),
            log::scope_label(&token.claims.scope)
        ),
    );
    Ok(())
}

async fn handle_blob_stream(
    mut send: SendStream,
    mut recv: RecvStream,
    remote_pk: PublicKey,
    config: Arc<UsherIrohConfig>,
    appstate: AppState,
) -> Result<()> {
    let req: BlobStreamRequest = match tokio::time::timeout(BLOB_IO_TIMEOUT, read_cbor_frame(&mut recv)).await {
        Ok(Ok(r)) => r,
        Ok(Err(e)) => {
            let _ = write_cbor_frame(&mut send, &BlobStreamReply::err(e.to_string())).await;
            let _ = send.finish();
            let _ = send.stopped().await;
            return Err(e);
        }
        Err(_) => {
            let _ = write_cbor_frame(&mut send, &BlobStreamReply::err("Blob request header timed out")).await;
            let _ = send.finish();
            let _ = send.stopped().await;
            bail!("Blob request header timed out");
        }
    };
    let now_gt = time::get_current_time();
    if let Some(reason) = appstate
        .access_list
        .read()
        .await
        .is_blocked_endpoint(&remote_pk, now_gt)
    {
        let _ = write_cbor_frame(&mut send, &BlobStreamReply::err(format!("Blocked: {reason}"))).await;
        let _ = send.finish();
        let _ = send.stopped().await;
        bail!("Blocked endpoint {}: {reason}", log::short_key(&remote_pk));
    }
    let now_ms = now_unix_ms();

    match req {
        BlobStreamRequest::Head {
            scope,
            hash,
            token,
        } => {
            if !Rhex::is_valid_scope_name(&scope) {
                write_cbor_frame(&mut send, &BlobStreamReply::err("Invalid scope name")).await?;
                send.finish()?;
                let _ = send.stopped().await;
                return Ok(());
            }
            let challenge = match authorize_blob_read(
                &appstate,
                &scope,
                &hash,
                token.as_ref(),
                &remote_pk,
                now_gt,
                now_ms,
            )
            .await
            {
                Ok(c) => c,
                Err(e) => {
                    write_cbor_frame(&mut send, &BlobStreamReply::err(e.to_string())).await?;
                    send.finish()?;
                    let _ = send.stopped().await;
                    return Ok(());
                }
            };
            let meta = {
                let bs = appstate.blob_store.read().await;
                bs.blob_meta_in_scope(&scope, &hash)?
            };
            let Some(meta) = meta else {
                write_cbor_frame(&mut send, &BlobStreamReply::err("Blob not found in scope")).await?;
                send.finish()?;
                let _ = send.stopped().await;
                return Ok(());
            };
            let reply = BlobStreamReply {
                ok: true,
                error: None,
                size: Some(meta.size),
                mime: meta.mime,
                hash: Some(hash),
                challenge,
            };
            write_cbor_frame(&mut send, &reply).await?;
            if let Err(e) = verify_pop_if_challenged(challenge, token.as_ref(), &mut recv).await {
                write_cbor_frame(&mut send, &BlobStreamReply::err(e.to_string())).await?;
            }
            send.finish()?;
            let _ = send.stopped().await;
        }

        BlobStreamRequest::Pull {
            scope,
            hash,
            offset,
            len,
            token,
        } => {
            if !Rhex::is_valid_scope_name(&scope) {
                write_cbor_frame(&mut send, &BlobStreamReply::err("Invalid scope name")).await?;
                send.finish()?;
                let _ = send.stopped().await;
                return Ok(());
            }
            let challenge = match authorize_blob_read(
                &appstate,
                &scope,
                &hash,
                token.as_ref(),
                &remote_pk,
                now_gt,
                now_ms,
            )
            .await
            {
                Ok(c) => c,
                Err(e) => {
                    write_cbor_frame(&mut send, &BlobStreamReply::err(e.to_string())).await?;
                    send.finish()?;
                    let _ = send.stopped().await;
                    return Ok(());
                }
            };

            let meta_and_path = {
                let bs = appstate.blob_store.read().await;
                let meta = bs.blob_meta_in_scope(&scope, &hash)?;
                let path = bs.blob_file_path(&hex::encode(hash));
                (meta, path)
            };
            let (Some(meta), path) = meta_and_path else {
                write_cbor_frame(&mut send, &BlobStreamReply::err("Blob not found in scope")).await?;
                send.finish()?;
                let _ = send.stopped().await;
                return Ok(());
            };

            let reply = BlobStreamReply {
                ok: true,
                error: None,
                size: Some(meta.size),
                mime: meta.mime,
                hash: Some(hash),
                challenge,
            };
            write_cbor_frame(&mut send, &reply).await?;

            if let Err(e) = verify_pop_if_challenged(challenge, token.as_ref(), &mut recv).await {
                let _ = write_cbor_frame(&mut send, &BlobStreamReply::err(e.to_string())).await;
                let _ = send.finish();
                let _ = send.stopped().await;
                return Err(e);
            }

            let start = offset.min(meta.size);
            let remaining_avail = meta.size.saturating_sub(start);
            let mut to_send = len.map(|l| l.min(remaining_avail)).unwrap_or(remaining_avail);

            let mut file = tokio::fs::File::open(&path).await?;
            file.seek(SeekFrom::Start(start)).await?;
            let mut buf = vec![0u8; STREAM_CHUNK_SIZE];
            while to_send > 0 {
                let want = (to_send as usize).min(buf.len());
                let n = file.read(&mut buf[..want]).await?;
                if n == 0 {
                    break;
                }
                tokio::time::timeout(BLOB_IO_TIMEOUT, send.write_all(&buf[..n]))
                    .await
                    .map_err(|_| anyhow::anyhow!("Blob pull write timed out"))??;
                to_send -= n as u64;
            }
            send.finish()?;
            let _ = send.stopped().await;
        }

        BlobStreamRequest::Push {
            scope,
            mime,
            expected_size,
            auth_rhex,
        } => {
            if !Rhex::is_valid_scope_name(&scope) {
                write_cbor_frame(&mut send, &BlobStreamReply::err("Invalid scope name")).await?;
                send.finish()?;
                let _ = send.stopped().await;
                return Ok(());
            }
            let auth_err: Option<String> = if is_scope_usher(&appstate, &scope, &remote_pk, now_gt).await {
                None
            } else if let Some(rhex) = &auth_rhex {
                if rhex.intent.scope != scope {
                    Some(format!("Unauthorized blob push: scope mismatch ('{}' != '{}')", rhex.intent.scope, scope))
                } else {
                    let lattice = appstate.lattice.read().await;
                    match lattice.scopes.get(&scope) {
                        None => Some(format!("Unauthorized blob push: unknown scope '{}'", log::scope_label(&scope))),
                        Some(s) => {
                            let hash = rhex.get_hash(RhexSignatureType::Author);
                            let sig_ok = rhex
                                .get_sigs(&RhexSignatureType::Author)
                                .unwrap_or_default()
                                .iter()
                                .any(|sig| {
                                    s.resolve_sig_pk_and_bytes(sig, rhex).is_some_and(|(sigil, _, pk_bytes)| {
                                        sigil == rhex.intent.author
                                            && sig.validate_with_pq_bytes(&hash, &pk_bytes).unwrap_or(false)
                                    })
                                });
                            if !sig_ok {
                                Some("Unauthorized blob push: invalid author signature".to_string())
                            } else {
                                match s.check_rt_access(rhex) {
                            Ok(CheckStatus::Success) => {
                                if let Some(delay_err) = check_delay(s, &rhex.intent.author, &rhex.intent.rt, now_gt, &appstate.delay_tracker).await {
                                    Some(format!("Unauthorized blob push: {:?}", delay_err))
                                } else {
                                    None
                                }
                            }
                            Ok(st) => Some(format!(
                                "Unauthorized blob push: {:?} for author {} on {}:{}",
                                st,
                                lattice::rhex::signature::format_sigil(&rhex.intent.author),
                                log::scope_label(&scope),
                                rhex.intent.rt
                            )),
                            Err(e) => Some(format!("Unauthorized blob push: policy check error: {e}")),
                                }
                            }
                        }
                    }
                }
            } else {
                Some("Unauthorized blob push: peer is not a scope usher and no auth_rhex provided".to_string())
            };

            if let Some(reason) = auth_err {
                log::warn("blob", &reason);
                write_cbor_frame(&mut send, &BlobStreamReply::err(reason)).await?;
                send.finish()?;
                let _ = send.stopped().await;
                return Ok(());
            }

            let tag = format!("push_{}_{}", now_ms, rand::random::<u64>());
            let (temp_path, _std_file) = {
                let bs = appstate.blob_store.read().await;
                bs.begin_temp_blob(&tag)?
            };
            drop(_std_file);

            write_cbor_frame(
                &mut send,
                &BlobStreamReply {
                    ok: true,
                    error: None,
                    size: expected_size,
                    mime: mime.clone(),
                    hash: None,
                    challenge: None,
                },
            )
            .await?;

            let mut file = tokio::fs::File::create(&temp_path).await?;
            let mut hasher = blake3::Hasher::new();
            let mut written: u64 = 0;
            let mut buf = vec![0u8; STREAM_CHUNK_SIZE];
            if let Some(exp) = expected_size
                && exp > MAX_BLOB_PUSH_BYTES
            {
                let _ = tokio::fs::remove_file(&temp_path).await;
                write_cbor_frame(
                    &mut send,
                    &BlobStreamReply::err(format!("Blob exceeds max size ({MAX_BLOB_PUSH_BYTES} B)")),
                )
                .await?;
                send.finish()?;
                let _ = send.stopped().await;
                return Ok(());
            }
            loop {
                let n = tokio::time::timeout(BLOB_IO_TIMEOUT, recv.read(&mut buf))
                    .await
                    .map_err(|_| anyhow::anyhow!("Blob push read timed out"))??
                    .unwrap_or(0);
                if n == 0 {
                    break;
                }
                written = written.saturating_add(n as u64);
                if written > MAX_BLOB_PUSH_BYTES {
                    drop(file);
                    let _ = tokio::fs::remove_file(&temp_path).await;
                    write_cbor_frame(
                        &mut send,
                        &BlobStreamReply::err(format!("Blob exceeds max size ({MAX_BLOB_PUSH_BYTES} B)")),
                    )
                    .await?;
                    send.finish()?;
                    let _ = send.stopped().await;
                    return Ok(());
                }
                hasher.update(&buf[..n]);
                file.write_all(&buf[..n]).await?;
            }
            file.flush().await?;
            drop(file);

            if let Some(exp) = expected_size
                && exp != written
            {
                let _ = tokio::fs::remove_file(&temp_path).await;
                write_cbor_frame(
                    &mut send,
                    &BlobStreamReply::err(format!("Size mismatch: expected {exp}, got {written}")),
                )
                .await?;
                send.finish()?;
                let _ = send.stopped().await;
                return Ok(());
            }

            let hash: [u8; 32] = hasher.finalize().into();
            let self_pk = PublicKey::from_bytes(&config.usher_key)?;
            let tiers = scope_tiers_map(&appstate, &self_pk, now_gt).await;
            let tier = tiers.get(&scope).copied().unwrap_or(ScopeTier::Cache);

            if let Err(e) = appstate.blob_store.write().await.commit_temp_blob(
                &temp_path,
                hash,
                written,
                &scope,
                mime.clone(),
                tier,
                &tiers,
                now_ms,
            ) {
                let _ = tokio::fs::remove_file(&temp_path).await;
                write_cbor_frame(&mut send, &BlobStreamReply::err(e.to_string())).await?;
                send.finish()?;
                let _ = send.stopped().await;
                return Ok(());
            }

            if let Some(rhex) = &auth_rhex {
                record_delay(&scope, &rhex.intent.author, &rhex.intent.rt, now_gt, &appstate.delay_tracker).await;
            }

            log::ok(
                "blob",
                format!(
                    "stored {} ({} B) in {}",
                    hex::encode(&hash[..6]),
                    written,
                    log::scope_label(&scope)
                ),
            );

            write_cbor_frame(
                &mut send,
                &BlobStreamReply {
                    ok: true,
                    error: None,
                    size: Some(written),
                    mime,
                    hash: Some(hash),
                    challenge: None,
                },
            )
            .await?;
            send.finish()?;
            let _ = send.stopped().await;
        }
    }

    Ok(())
}
