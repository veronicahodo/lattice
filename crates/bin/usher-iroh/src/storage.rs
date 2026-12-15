use std::{
    collections::HashMap,
    fs,
    path::Path,
    process::Command,
    sync::Arc,
};

use iroh::PublicKey;
use lattice::rhex::rt_structs::swarm::{
    ShareAllocation, StorageMedium, StorageShareConfig, SwarmNodeStatus,
};
use tokio::sync::RwLock;

#[derive(Debug, Clone)]
pub struct StorageMetrics {
    pub medium: StorageMedium,
    pub diskless: bool,
    pub allocation: ShareAllocation,
    pub total_bytes: u64,
    pub available_bytes: u64,
    pub shared_quota_bytes: u64,
    pub used_bytes: u64,
}

#[derive(Debug, Clone)]
pub struct StorageRuntime {
    pub config: StorageShareConfig,
    pub scopes_path: String,
    pub metrics: Arc<RwLock<StorageMetrics>>,
    /// In-memory record cache used by diskless (RAM-sharing) nodes.
    pub ram_store: Arc<RwLock<HashMap<String, Vec<u8>>>>,
}

impl StorageRuntime {
    pub fn init(config: StorageShareConfig, scopes_path: impl Into<String>) -> Self {
        let scopes_path = scopes_path.into();
        let (total_bytes, available_bytes) = match config.medium {
            StorageMedium::Ram => probe_ram_bytes(),
            StorageMedium::Disk => probe_disk_bytes(&scopes_path),
        };
        let used_bytes = match config.medium {
            StorageMedium::Ram => 0,
            StorageMedium::Disk => dir_size_bytes(Path::new(&scopes_path)),
        };
        let shared_quota_bytes = config.resolve_quota_bytes(total_bytes, available_bytes);
        let metrics = StorageMetrics {
            medium: config.medium,
            diskless: config.medium == StorageMedium::Ram,
            allocation: config.allocation.clone(),
            total_bytes,
            available_bytes,
            shared_quota_bytes,
            used_bytes,
        };
        Self {
            config,
            scopes_path,
            metrics: Arc::new(RwLock::new(metrics)),
            ram_store: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    pub async fn reconfigure(&self, new_config: StorageShareConfig) {
        let (total_bytes, available_bytes) = match new_config.medium {
            StorageMedium::Ram => probe_ram_bytes(),
            StorageMedium::Disk => probe_disk_bytes(&self.scopes_path),
        };
        let shared_quota_bytes = new_config.resolve_quota_bytes(total_bytes, available_bytes);
        let mut guard = self.metrics.write().await;
        guard.medium = new_config.medium;
        guard.diskless = new_config.medium == StorageMedium::Ram;
        guard.allocation = new_config.allocation;
        guard.total_bytes = total_bytes;
        guard.available_bytes = available_bytes;
        guard.shared_quota_bytes = shared_quota_bytes;
    }

    pub async fn can_store(&self, additional_bytes: u64) -> bool {
        let guard = self.metrics.read().await;
        if guard.shared_quota_bytes == 0 {
            return false;
        }
        guard.used_bytes.saturating_add(additional_bytes) <= guard.shared_quota_bytes
    }

    pub async fn record_write(&self, key: Option<String>, bytes: Vec<u8>) {
        let len = bytes.len() as u64;
        if self.config.medium == StorageMedium::Ram {
            if let Some(k) = key {
                self.ram_store.write().await.insert(k, bytes);
            }
        }
        let mut guard = self.metrics.write().await;
        guard.used_bytes = guard.used_bytes.saturating_add(len);
    }

    pub async fn status(
        &self,
        pk: &PublicKey,
        role: &str,
        bootstrap_scope: Option<String>,
        scopes: Vec<String>,
    ) -> SwarmNodeStatus {
        let guard = self.metrics.read().await;
        SwarmNodeStatus {
            node_id: base64::Engine::encode(
                &base64::engine::general_purpose::URL_SAFE_NO_PAD,
                pk.as_bytes(),
            ),
            sigil: lattice::util::log::short_key(pk),
            role: role.to_string(),
            medium: guard.medium,
            diskless: guard.diskless,
            allocation: guard.allocation.clone(),
            total_bytes: guard.total_bytes,
            available_bytes: guard.available_bytes,
            shared_quota_bytes: guard.shared_quota_bytes,
            used_bytes: guard.used_bytes,
            bootstrap_scope,
            scopes,
            updated_at: time::get_current_time(),
        }
    }
}


#[cfg(target_os = "windows")]
fn probe_ram_bytes() -> (u64, u64) {
    if let Ok(output) = Command::new("powershell")
        .args([
            "-NoProfile",
            "-Command",
            "$os = Get-CimInstance Win32_OperatingSystem; Write-Output \"$($os.TotalVisibleMemorySize * 1024) $($os.FreePhysicalMemory * 1024)\"",
        ])
        .output()
    {
        if output.status.success() {
            let stdout = String::from_utf8_lossy(&output.stdout);
            let cols: Vec<&str> = stdout.split_whitespace().collect();
            if cols.len() >= 2 {
                let total = cols[0].parse::<u64>().unwrap_or(0);
                let avail = cols[1].parse::<u64>().unwrap_or(0);
                if total > 0 {
                    return (total, avail);
                }
            }
        }
    }
    (512 * 1024 * 1024, 256 * 1024 * 1024)
}

#[cfg(not(target_os = "windows"))]
fn probe_ram_bytes() -> (u64, u64) {
    if let Ok(meminfo) = fs::read_to_string("/proc/meminfo") {
        let mut total_kb = 0u64;
        let mut avail_kb = 0u64;
        for line in meminfo.lines() {
            if line.starts_with("MemTotal:") {
                total_kb = parse_meminfo_kb(line);
            } else if line.starts_with("MemAvailable:") {
                avail_kb = parse_meminfo_kb(line);
            }
        }
        if total_kb > 0 {
            let total = total_kb * 1024;
            let avail = if avail_kb > 0 { avail_kb * 1024 } else { total / 2 };
            return (total, avail);
        }
    }
    // Fallback for non-Linux / sandboxed hosts: 512 MiB virtual RAM pool
    (512 * 1024 * 1024, 256 * 1024 * 1024)
}

fn parse_meminfo_kb(line: &str) -> u64 {
    line.split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0)
}


#[cfg(target_os = "windows")]
fn probe_disk_bytes(path: &str) -> (u64, u64) {
    let target = if Path::new(path).exists() { path } else { "." };
    let ps_cmd = format!(
        "$item = Get-Item -LiteralPath '{}'; $d = $item.PSDrive; Write-Output \"$($d.Used + $d.Free) $($d.Free)\"",
        target.replace('\'', "''")
    );
    if let Ok(output) = Command::new("powershell")
        .args(["-NoProfile", "-Command", &ps_cmd])
        .output()
    {
        if output.status.success() {
            let stdout = String::from_utf8_lossy(&output.stdout);
            let cols: Vec<&str> = stdout.split_whitespace().collect();
            if cols.len() >= 2 {
                let total = cols[0].parse::<u64>().unwrap_or(0);
                let avail = cols[1].parse::<u64>().unwrap_or(0);
                if total > 0 {
                    return (total, avail);
                }
            }
        }
    }
    (10 * 1024 * 1024 * 1024, 5 * 1024 * 1024 * 1024)
}

#[cfg(not(target_os = "windows"))]
fn probe_disk_bytes(path: &str) -> (u64, u64) {
    let target = if Path::new(path).exists() { path } else { "." };
    if let Ok(output) = Command::new("df").args(["-kP", target]).output() {
        if output.status.success() {
            let stdout = String::from_utf8_lossy(&output.stdout);
            if let Some(line) = stdout.lines().nth(1) {
                let cols: Vec<&str> = line.split_whitespace().collect();
                if cols.len() >= 4 {
                    let total_kb = cols[1].parse::<u64>().unwrap_or(0);
                    let avail_kb = cols[3].parse::<u64>().unwrap_or(0);
                    if total_kb > 0 {
                        return (total_kb * 1024, avail_kb * 1024);
                    }
                }
            }
        }
    }
    (10 * 1024 * 1024 * 1024, 5 * 1024 * 1024 * 1024)
}

fn dir_size_bytes(path: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(path) else {
        return 0;
    };
    let mut total = 0u64;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            total = total.saturating_add(dir_size_bytes(&p));
        } else if let Ok(meta) = entry.metadata() {
            total = total.saturating_add(meta.len());
        }
    }
    total
}

pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GiB", b / GB)
    } else if b >= MB {
        format!("{:.1} MiB", b / MB)
    } else if b >= KB {
        format!("{:.1} KiB", b / KB)
    } else {
        format!("{bytes} B")
    }
}
