use std::{
    collections::{HashMap, HashSet, VecDeque},
    io::SeekFrom,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use anyhow::{Result, bail};
use lattice::blobstore::{BlobStore, ScopeTier};
use lattice::comms::{
    BLOB_PROTOCOL,
    blob::{BlobStreamReply, BlobStreamRequest, read_cbor_frame, write_cbor_frame},
};
use iroh::{Endpoint, PublicKey};
use lattice::Lattice;
use tokio::{
    io::{AsyncSeekExt, AsyncWriteExt},
    sync::{Mutex, RwLock, Semaphore, mpsc},
};

use crate::{config::UsherIrohConfig, gossip::sync::scope_tier_for, log};

const BLOCK_SIZE: u64 = 1024 * 1024; // 1 MiB
const MAX_CONCURRENT_BLOBS: usize = 4;

#[derive(Debug, Clone)]
pub struct BlobSyncJob {
    pub scope: String,
    pub hash: [u8; 32],
    pub size: u64,
    pub mime: Option<String>,
}

#[derive(Clone)]
pub struct BlobSyncQueue {
    tx: mpsc::Sender<BlobSyncJob>,
    in_flight: Arc<Mutex<HashSet<(String, [u8; 32])>>>,
}

impl BlobSyncQueue {
    pub fn spawn(
        endpoint: Endpoint,
        lattice: Arc<RwLock<Lattice>>,
        blob_store: Arc<RwLock<BlobStore>>,
        config: Arc<UsherIrohConfig>,
    ) -> Self {
        let (tx, mut rx) = mpsc::channel::<BlobSyncJob>(256);
        let in_flight = Arc::new(Mutex::new(HashSet::new()));
        let in_flight_bg = Arc::clone(&in_flight);
        let sem = Arc::new(Semaphore::new(MAX_CONCURRENT_BLOBS));

        tokio::spawn(async move {
            while let Some(job) = rx.recv().await {
                let permit = match Arc::clone(&sem).acquire_owned().await {
                    Ok(p) => p,
                    Err(_) => break,
                };
                let ep = endpoint.clone();
                let lat = Arc::clone(&lattice);
                let bs = Arc::clone(&blob_store);
                let cfg = Arc::clone(&config);
                let inf = Arc::clone(&in_flight_bg);

                tokio::spawn(async move {
                    let _permit = permit;
                    let key = (job.scope.clone(), job.hash);
                    if let Err(e) = pull_blob_multi_usher(&ep, &lat, &bs, &cfg, &job).await {
                        log::warn(
                            "blob-sync",
                            format!(
                                "failed {} in {}: {e}",
                                hex::encode(&job.hash[..6]),
                                log::scope_label(&job.scope)
                            ),
                        );
                    }
                    inf.lock().await.remove(&key);
                });
            }
        });

        Self { tx, in_flight }
    }

    pub async fn enqueue(&self, job: BlobSyncJob) {
        let key = (job.scope.clone(), job.hash);
        {
            let mut guard = self.in_flight.lock().await;
            if !guard.insert(key.clone()) {
                return;
            }
        }
        if self.tx.try_send(job).is_err() {
            self.in_flight.lock().await.remove(&key);
        }
    }
}

fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

async fn pull_blob_multi_usher(
    endpoint: &Endpoint,
    lattice: &Arc<RwLock<Lattice>>,
    blob_store: &Arc<RwLock<BlobStore>>,
    config: &UsherIrohConfig,
    job: &BlobSyncJob,
) -> Result<()> {
    {
        let bs = blob_store.read().await;
        if bs.blob_meta_in_scope(&job.scope, &job.hash)?.is_some() {
            return Ok(());
        }
    }

    let self_pk = PublicKey::from_bytes(&config.usher_key)?;
    let now_gt = time::get_current_time();
    let (tier, peers, scope_tiers) = {
        let lat = lattice.read().await;
        let Some(scope) = lat.scopes.get(&job.scope) else {
            return Ok(());
        };
        let tier = scope_tier_for(scope, &self_pk, now_gt);
        if tier == ScopeTier::Cache {
            return Ok(());
        }
        let mut peers: Vec<PublicKey> = scope
            .ushers_at(now_gt)
            .ok()
            .map(|m| {
                m.values()
                    .flat_map(|um| um.keys().copied())
                    .filter(|k| k != &self_pk)
                    .collect()
            })
            .unwrap_or_default();
        peers.dedup();
        let tiers: HashMap<String, ScopeTier> = lat
            .scopes
            .iter()
            .map(|(n, s)| (n.clone(), scope_tier_for(s, &self_pk, now_gt)))
            .collect();
        (tier, peers, tiers)
    };

    if peers.is_empty() {
        return Ok(());
    }

    // Determine exact size if unknown
    let mut total_size = job.size;
    let mut mime = job.mime.clone();
    if total_size == 0 {
        for peer in &peers {
            if let Ok(Some((sz, m))) = query_blob_head(endpoint, *peer, &job.scope, job.hash).await {
                total_size = sz;
                if mime.is_none() {
                    mime = m;
                }
                break;
            }
        }
    }

    let now_ms = now_unix_ms();
    let tag = format!("sync_{}_{}_{}", hex::encode(&job.hash[..6]), now_ms, rand::random::<u64>());
    let (temp_path, _std_file) = {
        let bs = blob_store.read().await;
        bs.begin_temp_blob(&tag)?
    };
    drop(_std_file);

    let file = Arc::new(Mutex::new(tokio::fs::File::create(&temp_path).await?));
    if total_size > 0 {
        file.lock().await.set_len(total_size).await?;
    }

    // Work-stealing block queue across all peer ushers
    let num_blocks = if total_size == 0 {
        0
    } else {
        total_size.div_ceil(BLOCK_SIZE)
    };
    let queue = Arc::new(Mutex::new((0..num_blocks).collect::<VecDeque<u64>>()));
    let failed = Arc::new(Mutex::new(false));

    let mut handles = Vec::new();
    for peer in peers {
        let ep = endpoint.clone();
        let q = Arc::clone(&queue);
        let f = Arc::clone(&file);
        let scope = job.scope.clone();
        let hash = job.hash;
        let fail_flag = Arc::clone(&failed);

        handles.push(tokio::spawn(async move {
            loop {
                if *fail_flag.lock().await {
                    break;
                }
                let idx_opt = q.lock().await.pop_front();
                let Some(idx) = idx_opt else {
                    break;
                };
                let offset = idx * BLOCK_SIZE;
                let len = (total_size - offset).min(BLOCK_SIZE);
                match pull_block(ep.clone(), peer, &scope, hash, offset, len).await {
                    Ok(bytes) => {
                        let mut fg = f.lock().await;
                        if fg.seek(SeekFrom::Start(offset)).await.is_err()
                            || fg.write_all(&bytes).await.is_err()
                        {
                            *fail_flag.lock().await = true;
                            break;
                        }
                    }
                    Err(_) => {
                        // Re-queue block for another peer and retire this peer from this blob
                        q.lock().await.push_back(idx);
                        break;
                    }
                }
            }
        }));
    }

    for h in handles {
        let _ = h.await;
    }

    let remaining = queue.lock().await.len();
    if remaining > 0 || *failed.lock().await {
        let _ = tokio::fs::remove_file(&temp_path).await;
        bail!("Incomplete multi-usher blob pull ({remaining} block(s) remaining)");
    }

    {
        let mut fg = file.lock().await;
        fg.flush().await?;
    }
    drop(file);

    // Verify whole-file BLAKE3 hash via streaming read
    let actual_hash = {
        let mut f = tokio::fs::File::open(&temp_path).await?;
        let mut hasher = blake3::Hasher::new();
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let n = tokio::io::AsyncReadExt::read(&mut f, &mut buf).await?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
        }
        let h: [u8; 32] = hasher.finalize().into();
        h
    };

    if actual_hash != job.hash {
        let _ = tokio::fs::remove_file(&temp_path).await;
        bail!("Downloaded blob hash mismatch");
    }

    blob_store.write().await.commit_temp_blob(
        &temp_path,
        job.hash,
        total_size,
        &job.scope,
        mime,
        tier,
        &scope_tiers,
        now_ms,
    )?;

    log::ok(
        "blob-sync",
        format!(
            "replicated {} ({} B) for {}",
            hex::encode(&job.hash[..6]),
            total_size,
            log::scope_label(&job.scope)
        ),
    );
    Ok(())
}

async fn query_blob_head(
    endpoint: &Endpoint,
    peer: PublicKey,
    scope: &str,
    hash: [u8; 32],
) -> Result<Option<(u64, Option<String>)>> {
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
    let conn = endpoint.connect(peer, BLOB_PROTOCOL).await?;
    let (mut send, mut recv) = conn.open_bi().await?;
    write_cbor_frame(
        &mut send,
        &BlobStreamRequest::Head {
            scope: scope.to_string(),
            hash,
            token: None,
        },
    )
    .await?;
    let reply: BlobStreamReply = read_cbor_frame(&mut recv).await?;
    if !reply.ok {
        return Ok(None);
    }
    Ok(reply.size.map(|s| (s, reply.mime)))
    }).await.map_err(|_| anyhow::anyhow!("query_blob_head timed out"))?
}

async fn pull_block(
    endpoint: Endpoint,
    peer: PublicKey,
    scope: &str,
    hash: [u8; 32],
    offset: u64,
    len: u64,
) -> Result<Vec<u8>> {
    tokio::time::timeout(std::time::Duration::from_secs(30), async {
    let conn = endpoint.connect(peer, BLOB_PROTOCOL).await?;
    let (mut send, mut recv) = conn.open_bi().await?;
    write_cbor_frame(
        &mut send,
        &BlobStreamRequest::Pull {
            scope: scope.to_string(),
            hash,
            offset,
            len: Some(len),
            token: None,
        },
    )
    .await?;
    let reply: BlobStreamReply = read_cbor_frame(&mut recv).await?;
    if !reply.ok {
        bail!("{}", reply.error.unwrap_or_else(|| "Pull rejected".into()));
    }
    let bytes = recv.read_to_end((len as usize) + 1024).await?;
    Ok(bytes)
    }).await.map_err(|_| anyhow::anyhow!("pull_block timed out"))?
}
