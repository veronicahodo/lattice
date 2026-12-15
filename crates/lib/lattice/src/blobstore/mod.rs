use std::{
    collections::{HashMap, HashSet},
    fs,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};

use anyhow::{Result, anyhow, bail};
use serde::{Deserialize, Serialize};

/// Scope replication tier in strict priority order:
/// `Actor > Mirror > Cache`.
/// - `Actor`: Full copy; never evicted for lower tiers; self-repairs on corruption/loss.
/// - `Mirror`: Holds as much as possible without sacrificing `Actor` scopes.
/// - `Cache`: Purged aggressively when space is needed or entries age out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScopeTier {
    Cache = 0,
    Mirror = 1,
    Actor = 2,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlobEntry {
    pub hash_hex: String,
    #[serde(default)]
    pub scope: String,
    #[serde(default)]
    pub scopes: HashSet<String>,
    pub size: u64,
    pub created_ms: u64,
    pub last_accessed_ms: u64,
    #[serde(default)]
    pub mime: Option<String>,
}

impl BlobEntry {
    pub fn has_scope(&self, scope: &str) -> bool {
        self.scopes.contains(scope) || (!self.scope.is_empty() && self.scope == scope)
    }

    pub fn add_scope(&mut self, scope: &str) {
        if !self.scope.is_empty() {
            self.scopes.insert(self.scope.clone());
        } else {
            self.scope = scope.to_string();
        }
        self.scopes.insert(scope.to_string());
    }

    pub fn effective_tier(&self, scope_tiers: &HashMap<String, ScopeTier>) -> ScopeTier {
        if self.scopes.is_empty() {
            return scope_tiers.get(&self.scope).copied().unwrap_or(ScopeTier::Cache);
        }
        self.scopes
            .iter()
            .map(|s| scope_tiers.get(s).copied().unwrap_or(ScopeTier::Cache))
            .max()
            .unwrap_or(ScopeTier::Cache)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BlobStoreStats {
    pub quota_bytes: u64,
    pub total_bytes: u64,
    pub actor_bytes: u64,
    pub mirror_bytes: u64,
    pub cache_bytes: u64,
    pub actor_count: usize,
    pub mirror_count: usize,
    pub cache_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct BlobIndex {
    entries: HashMap<String, BlobEntry>,
}

pub struct BlobStore {
    dir: PathBuf,
    index_path: PathBuf,
    quota_bytes: u64,
    index: BlobIndex,
}

impl BlobStore {
    pub fn open(scopes_root: impl AsRef<Path>, quota_bytes: u64) -> Result<Self> {
        let dir = scopes_root.as_ref().join("_blobs");
        fs::create_dir_all(&dir)?;
        let index_path = dir.join("index.json");
        let tmp_dir = dir.join("_tmp");
        if tmp_dir.exists() {
            if let Ok(entries) = fs::read_dir(&tmp_dir) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    if p.extension().and_then(|e| e.to_str()) == Some("part") {
                        let _ = fs::remove_file(p);
                    }
                }
            }
        }
        let index: BlobIndex = if index_path.exists() {
            let raw = fs::read_to_string(&index_path)?;
            serde_json::from_str(&raw).unwrap_or_default()
        } else {
            BlobIndex::default()
        };
        Ok(Self {
            dir,
            index_path,
            quota_bytes,
            index,
        })
    }

    pub fn set_quota(&mut self, quota_bytes: u64) {
        self.quota_bytes = quota_bytes;
    }

    pub fn used_bytes(&self) -> u64 {
        self.index.entries.values().map(|e| e.size).sum()
    }

    pub fn blob_file_path(&self, hash_hex: &str) -> PathBuf {
        self.blob_path(hash_hex)
    }

    fn blob_path(&self, hash_hex: &str) -> PathBuf {
        self.dir.join(format!("{hash_hex}.blob"))
    }

    fn save_index(&self) -> Result<()> {
        let raw = serde_json::to_string_pretty(&self.index)?;
        let tmp_path = self.dir.join("index.json.tmp");
        fs::write(&tmp_path, raw)?;
        fs::rename(&tmp_path, &self.index_path)?;
        Ok(())
    }

    fn hash_file_streaming(path: &Path) -> Result<[u8; 32]> {
        let mut f = fs::File::open(path)?;
        let mut hasher = blake3::Hasher::new();
        let mut buf = [0u8; 64 * 1024];
        loop {
            let n = f.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
        }
        Ok(hasher.finalize().into())
    }

    /// Stores `data` under its BLAKE3 hash for `scope` at `tier`.
    /// Enforces `Actor > Mirror > Cache` eviction priority when quota is tight.
    pub fn put_blob(
        &mut self,
        scope: &str,
        data: &[u8],
        tier: ScopeTier,
        scope_tiers: &HashMap<String, ScopeTier>,
        now_ms: u64,
    ) -> Result<[u8; 32]> {
        let hash: [u8; 32] = blake3::hash(data).into();
        let hash_hex = hex::encode(hash);
        let size = data.len() as u64;

        let path = self.blob_path(&hash_hex);
        if path.exists() {
            if let Some(existing) = self.index.entries.get_mut(&hash_hex) {
                existing.add_scope(scope);
                existing.last_accessed_ms = now_ms;
                let _ = self.save_index();
                return Ok(hash);
            }
        }

        if self.quota_bytes > 0 && self.used_bytes().saturating_add(size) > self.quota_bytes {
            self.evict_for(size, tier, scope_tiers)?;
        }

        fs::write(self.blob_path(&hash_hex), data)?;
        self.index.entries.insert(
            hash_hex.clone(),
            BlobEntry {
                hash_hex,
                scope: scope.to_string(),
                scopes: HashSet::from([scope.to_string()]),
                size,
                created_ms: now_ms,
                last_accessed_ms: now_ms,
                mime: None,
            },
        );
        self.save_index()?;
        Ok(hash)
    }

    /// Reads and verifies a blob by BLAKE3 hash.
    /// If disk corruption is detected, removes the corrupt file and returns an error
    /// so `Actor` scopes can trigger repair from peers.
    pub fn get_blob(&mut self, hash: &[u8; 32], now_ms: u64) -> Result<Option<Vec<u8>>> {
        let hash_hex = hex::encode(hash);
        let path = self.blob_path(&hash_hex);
        if !path.exists() {
            self.index.entries.remove(&hash_hex);
            return Ok(None);
        }
        let actual = Self::hash_file_streaming(&path)?;
        if &actual != hash {
            let _ = fs::remove_file(&path);
            self.index.entries.remove(&hash_hex);
            let _ = self.save_index();
            bail!(
                "Corrupt blob {} detected (actual {}); removed for repair",
                hash_hex,
                hex::encode(actual)
            );
        }
        let bytes = fs::read(&path)?;
        if let Some(entry) = self.index.entries.get_mut(&hash_hex) {
            entry.last_accessed_ms = now_ms;
            let _ = self.save_index();
        }
        Ok(Some(bytes))
    }

    pub fn begin_temp_blob(&self, tag: &str) -> Result<(PathBuf, fs::File)> {
        let tmp_dir = self.dir.join("_tmp");
        fs::create_dir_all(&tmp_dir)?;
        let path = tmp_dir.join(format!("{tag}.part"));
        let file = fs::File::create(&path)?;
        Ok((path, file))
    }

    pub fn commit_temp_blob(
        &mut self,
        temp_path: &Path,
        hash: [u8; 32],
        size: u64,
        scope: &str,
        mime: Option<String>,
        tier: ScopeTier,
        scope_tiers: &HashMap<String, ScopeTier>,
        now_ms: u64,
    ) -> Result<()> {
        let hash_hex = hex::encode(hash);
        let final_path = self.blob_path(&hash_hex);
        if final_path.exists() {
            let _ = fs::remove_file(temp_path);
            if let Some(existing) = self.index.entries.get_mut(&hash_hex) {
                existing.add_scope(scope);
                existing.last_accessed_ms = now_ms;
                if existing.mime.is_none() && mime.is_some() {
                    existing.mime = mime;
                }
                let _ = self.save_index();
                return Ok(());
            }
        }
        if self.quota_bytes > 0 && self.used_bytes().saturating_add(size) > self.quota_bytes {
            self.evict_for(size, tier, scope_tiers)?;
        }
        fs::rename(temp_path, &final_path)?;
        self.index.entries.insert(
            hash_hex.clone(),
            BlobEntry {
                hash_hex,
                scope: scope.to_string(),
                scopes: HashSet::from([scope.to_string()]),
                size,
                created_ms: now_ms,
                last_accessed_ms: now_ms,
                mime,
            },
        );
        self.save_index()?;
        Ok(())
    }

    pub fn blob_meta_in_scope(&self, scope: &str, hash: &[u8; 32]) -> Result<Option<BlobEntry>> {
        let hash_hex = hex::encode(hash);
        match self.index.entries.get(&hash_hex) {
            Some(entry) if entry.has_scope(scope) => {
                if self.blob_path(&hash_hex).exists() {
                    Ok(Some(entry.clone()))
                } else {
                    Ok(None)
                }
            }
            Some(_) => bail!("Blob {hash_hex} does not belong to scope '{scope}'"),
            None => Ok(None),
        }
    }

    /// Streams a byte range from disk using `Seek` + `take` without loading the whole blob into RAM.
    pub fn get_blob_range_in_scope(
        &mut self,
        scope: &str,
        hash: &[u8; 32],
        offset: u64,
        len: Option<u64>,
        now_ms: u64,
    ) -> Result<Option<Vec<u8>>> {
        let hash_hex = hex::encode(hash);
        let file_size = match self.index.entries.get(&hash_hex) {
            Some(entry) if entry.has_scope(scope) => entry.size,
            Some(_) => bail!("Blob {hash_hex} does not belong to scope '{scope}'"),
            None => return Ok(None),
        };
        let path = self.blob_path(&hash_hex);
        if !path.exists() {
            self.index.entries.remove(&hash_hex);
            return Ok(None);
        }
        let start = offset.min(file_size);
        let max_avail = file_size.saturating_sub(start);
        let to_read = match len {
            Some(l) => l.min(max_avail),
            None => max_avail,
        };
        let mut f = fs::File::open(&path)?;
        f.seek(SeekFrom::Start(start))?;
        let mut buf = Vec::with_capacity(to_read as usize);
        f.take(to_read).read_to_end(&mut buf)?;
        if let Some(entry) = self.index.entries.get_mut(&hash_hex) {
            entry.last_accessed_ms = now_ms;
            let _ = self.save_index();
        }
        Ok(Some(buf))
    }

    pub fn get_blob_range(
        &mut self,
        hash: &[u8; 32],
        offset: u64,
        len: Option<u64>,
        now_ms: u64,
    ) -> Result<Option<Vec<u8>>> {
        let Some(bytes) = self.get_blob(hash, now_ms)? else {
            return Ok(None);
        };
        let start = (offset as usize).min(bytes.len());
        let end = match len {
            Some(l) => start.saturating_add(l as usize).min(bytes.len()),
            None => bytes.len(),
        };
        Ok(Some(bytes[start..end].to_vec()))
    }

    /// Aggressively purges `Cache` tier blobs older than `max_age_ms`
    /// and caps total `Cache` usage to at most 10% of `quota_bytes`.
    pub fn purge_cache(
        &mut self,
        max_age_ms: u64,
        now_ms: u64,
        scope_tiers: &HashMap<String, ScopeTier>,
    ) -> u64 {
        let mut freed = 0u64;
        let stale: Vec<String> = self
            .index
            .entries
            .iter()
            .filter(|(_, e)| {
                let t = e.effective_tier(scope_tiers);
                t == ScopeTier::Cache && now_ms.saturating_sub(e.last_accessed_ms) > max_age_ms
            })
            .map(|(k, _)| k.clone())
            .collect();
        for k in stale {
            freed = freed.saturating_add(self.remove_entry(&k));
        }

        if self.quota_bytes > 0 {
            let cache_cap = self.quota_bytes / 10;
            let mut cache_entries: Vec<(String, u64, u64)> = self
                .index
                .entries
                .iter()
                .filter(|(_, e)| {
                    e.effective_tier(scope_tiers) == ScopeTier::Cache
                })
                .map(|(k, e)| (k.clone(), e.last_accessed_ms, e.size))
                .collect();
            let mut cache_used: u64 = cache_entries.iter().map(|x| x.2).sum();
            cache_entries.sort_by_key(|x| x.1);
            for (k, _, sz) in cache_entries {
                if cache_used <= cache_cap {
                    break;
                }
                cache_used = cache_used.saturating_sub(sz);
                freed = freed.saturating_add(self.remove_entry(&k));
            }
        }
        if freed > 0 {
            let _ = self.save_index();
        }
        freed
    }

    /// Verifies all expected `BlobRef` hashes for an `Actor` scope on disk.
    /// Returns any missing or corrupt hashes that need repair from peers.
    pub fn verify_actor_scope(&mut self, expected_hashes: &[[u8; 32]]) -> Vec<[u8; 32]> {
        let mut missing_or_corrupt = Vec::new();
        for h in expected_hashes {
            let hex_h = hex::encode(h);
            let path = self.blob_path(&hex_h);
            if !path.exists() {
                missing_or_corrupt.push(*h);
                continue;
            }
            match Self::hash_file_streaming(&path) {
                Ok(actual) => {
                    if &actual != h {
                        let _ = fs::remove_file(&path);
                        self.index.entries.remove(&hex_h);
                        missing_or_corrupt.push(*h);
                    }
                }
                Err(_) => {
                    missing_or_corrupt.push(*h);
                }
            }
        }
        if !missing_or_corrupt.is_empty() {
            let _ = self.save_index();
        }
        missing_or_corrupt
    }

    pub fn stats(&self, scope_tiers: &HashMap<String, ScopeTier>) -> BlobStoreStats {
        let mut s = BlobStoreStats {
            quota_bytes: self.quota_bytes,
            ..Default::default()
        };
        for e in self.index.entries.values() {
            s.total_bytes = s.total_bytes.saturating_add(e.size);
            match e.effective_tier(scope_tiers) {
                ScopeTier::Actor => {
                    s.actor_bytes = s.actor_bytes.saturating_add(e.size);
                    s.actor_count += 1;
                }
                ScopeTier::Mirror => {
                    s.mirror_bytes = s.mirror_bytes.saturating_add(e.size);
                    s.mirror_count += 1;
                }
                ScopeTier::Cache => {
                    s.cache_bytes = s.cache_bytes.saturating_add(e.size);
                    s.cache_count += 1;
                }
            }
        }
        s
    }

    fn remove_entry(&mut self, hash_hex: &str) -> u64 {
        let _ = fs::remove_file(self.blob_path(hash_hex));
        self.index.entries.remove(hash_hex).map(|e| e.size).unwrap_or(0)
    }

    fn evict_for(
        &mut self,
        needed: u64,
        incoming_tier: ScopeTier,
        scope_tiers: &HashMap<String, ScopeTier>,
    ) -> Result<()> {
        // 1. Always purge Cache blobs aggressively first (oldest accessed first).
        let mut cache_list: Vec<(String, u64)> = self
            .index
            .entries
            .iter()
            .filter(|(_, e)| {
                e.effective_tier(scope_tiers) == ScopeTier::Cache
            })
            .map(|(k, e)| (k.clone(), e.last_accessed_ms))
            .collect();
        cache_list.sort_by_key(|x| x.1);
        for (k, _) in cache_list {
            if self.used_bytes().saturating_add(needed) <= self.quota_bytes {
                let _ = self.save_index();
                return Ok(());
            }
            self.remove_entry(&k);
        }

        // 2. If incoming is Actor or Mirror, evict older Mirror blobs—NEVER Actor blobs.
        if incoming_tier >= ScopeTier::Mirror {
            let mut mirror_list: Vec<(String, u64)> = self
                .index
                .entries
                .iter()
                .filter(|(_, e)| {
                    e.effective_tier(scope_tiers) == ScopeTier::Mirror
                })
                .map(|(k, e)| (k.clone(), e.last_accessed_ms))
                .collect();
            mirror_list.sort_by_key(|x| x.1);
            for (k, _) in mirror_list {
                if self.used_bytes().saturating_add(needed) <= self.quota_bytes {
                    let _ = self.save_index();
                    return Ok(());
                }
                self.remove_entry(&k);
            }
        }

        let _ = self.save_index();
        if self.used_bytes().saturating_add(needed) > self.quota_bytes {
            return Err(anyhow!(
                "Blob quota ({} B) exceeded without sacrificing Actor scopes",
                self.quota_bytes
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multi_scope_dedup_isolates_unauthorized_and_protects_actor_tier() {
        let dir = std::env::temp_dir().join(format!("lattice_blob_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let mut store = BlobStore::open(&dir, 1024).unwrap();
        let mut tiers = HashMap::new();
        tiers.insert("scope.actor".to_string(), ScopeTier::Actor);
        tiers.insert("scope.cache".to_string(), ScopeTier::Cache);

        let payload = b"shared content across two scopes";
        let hash = store.put_blob("scope.actor", payload, ScopeTier::Actor, &tiers, 10).unwrap();
        let (tmp_path, mut f) = store.begin_temp_blob("t1").unwrap();
        std::io::Write::write_all(&mut f, payload).unwrap();
        drop(f);
        store
            .commit_temp_blob(
                &tmp_path,
                hash,
                payload.len() as u64,
                "scope.cache",
                Some("text/plain".to_string()),
                ScopeTier::Cache,
                &tiers,
                20,
            )
            .unwrap();

        assert!(store.blob_meta_in_scope("scope.actor", &hash).unwrap().is_some());
        assert!(store.blob_meta_in_scope("scope.cache", &hash).unwrap().is_some());
        assert!(store.blob_meta_in_scope("scope.unauthorized", &hash).is_err());

        let freed = store.purge_cache(1, 1_000_000, &tiers);
        assert_eq!(freed, 0);
        assert!(store.get_blob_range_in_scope("scope.actor", &hash, 0, None, 1_000_000).unwrap().is_some());
        let _ = fs::remove_dir_all(&dir);
    }
}
