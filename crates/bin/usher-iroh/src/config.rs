fn normalize_scope_arg(raw: &str) -> String {
    let t = raw.trim();
    if let Ok(parsed) = lattice::rhex::rt_structs::swarm::parse_lattice_uri(t) {
        return parsed.scope;
    }
    if t == "-root-" { String::new() } else { t.to_ascii_lowercase() }
}

use anyhow::{Result, anyhow};
use lattice::rhex::{context::ContextSpacial, rt_structs::swarm::{ShareAllocation, StorageMedium, StorageShareConfig}};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransformMountConfig {
    pub name: String,
    #[serde(default)]
    pub mount: String,
    #[serde(default)]
    pub expected_hash: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UsherSpatialConfig {
    pub s_ref: String,
    #[serde(default)]
    pub s_data: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ScopeRateLimitOverride {
    /// Override whether rate limiting is active for this scope.
    pub enabled: Option<bool>,
    /// Minimum allowed average `context.at` delta per record (in micromarks).
    /// (~11,606 micromarks ≈ 1 second; 1,161 ≈ 100 ms)
    pub min_delta_micromarks: Option<u64>,
    /// Number of consecutive records/announcements evaluated in the rolling window.
    pub sample_window: Option<usize>,
    /// Maximum records accepted in a single sync batch before tripping cooldown.
    pub max_records_per_sync: Option<usize>,
    /// Base cooldown duration (in micromarks) when the threshold is breached.
    pub cooldown_micromarks: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ScopeRateLimitConfig {
    /// Enable per-scope sync & append velocity rate limiting.
    pub enabled: bool,
    /// Minimum allowed average `context.at` delta per record (in micromarks).
    /// Baseline: 1_161 (~100 ms/record, ~10 records/sec sustained).
    pub min_delta_micromarks: u64,
    /// Rolling window size (records/announcements) for delta averaging.
    /// Baseline: 8.
    pub sample_window: usize,
    /// Hard cap on records applied in a single sync batch before tripping cooldown.
    /// Baseline: 64.
    pub max_records_per_sync: usize,
    /// Base cooldown duration in micromarks after tripping (~30 seconds).
    /// Baseline: 348_173.
    pub cooldown_micromarks: u64,
    /// Exponential backoff multiplier applied on consecutive trips.
    /// Baseline: 2.
    pub cooldown_backoff_multiplier: u32,
    /// Maximum cooldown duration in micromarks (~5 minutes).
    /// Baseline: 3_481_728.
    pub max_cooldown_micromarks: u64,
    /// Scopes exempt from rate limiting (e.g. `""` for root genesis).
    pub exempt_scopes: Vec<String>,
    /// Optional per-scope overrides keyed by normalized scope name.
    pub per_scope: std::collections::HashMap<String, ScopeRateLimitOverride>,
}

impl Default for ScopeRateLimitConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            min_delta_micromarks: 1_161,
            sample_window: 8,
            max_records_per_sync: 64,
            cooldown_micromarks: 348_173,
            cooldown_backoff_multiplier: 2,
            max_cooldown_micromarks: 3_481_728,
            exempt_scopes: vec!["".to_string()],
            per_scope: std::collections::HashMap::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct UsherIrohConfig {
    pub config: String,
    pub bind: String,
    pub port: u16,
    pub root: String,
    pub enclave: String,
    pub i_am: String,
    pub usher_sigil: Option<[u8; 10]>,
    pub usher_key: [u8; 32],
    pub scopes: String,
    pub usher_map: String,
    pub trans_registry: String,
    pub trans_store: String,
    pub bootstrap: String,
    pub bootstrap_scope: Option<String>,
    pub bootstrap_usher: Option<String>,
    pub sync_scope: Option<String>,
    pub swarm_scope: String,
    pub join: Option<String>,
    pub auto_approve: bool,
    pub storage_share: StorageShareConfig,
    pub rebuild: bool,
    pub observer: bool,
    pub spatial: Option<UsherSpatialConfig>,
    pub transforms: Vec<TransformMountConfig>,
    pub enable_transforms: bool,
    pub allow_unverified_transforms: bool,
    pub trusted_transform_publishers: Vec<[u8; 10]>,
    pub max_rpc_bytes: usize,
    pub access_list: String,
    pub rate_limits: ScopeRateLimitConfig,
    pub verbose: bool,
}

/// # UsherConfigJson
///
/// This the intermediate step in loading of the config file.
/// The file of course is in JSON and we are turning it into a
/// UsherIrohConfig by way of this struct.
///
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UsherConfigJson {
    bind: Option<String>,
    port: Option<u16>,
    root: Option<String>,
    enclave: Option<String>,
    i_am: Option<String>,
    usher_key: Option<String>,
    scopes: Option<String>,
    usher_map: Option<String>,
    trans_registry: Option<String>,
    trans_store: Option<String>,
    bootstrap: Option<String>,
    bootstrap_scope: Option<String>,
    bootstrap_usher: Option<String>,
    sync_scope: Option<String>,
    swarm_scope: Option<String>,
    join: Option<String>,
    auto_approve: Option<bool>,
    storage_share: Option<StorageShareConfig>,
    rebuild: Option<bool>,
    observer: Option<bool>,
    spatial: Option<UsherSpatialConfig>,
    #[serde(default)]
    transforms: Vec<TransformMountConfig>,
    enable_transforms: Option<bool>,
    allow_unverified_transforms: Option<bool>,
    trusted_transform_publishers: Option<Vec<String>>,
    max_rpc_bytes: Option<usize>,
    access_list: Option<String>,
    #[serde(default)]
    rate_limits: ScopeRateLimitConfig,
    verbose: Option<bool>,
}

impl UsherIrohConfig {
    pub const DEFAULT_CONFIG: &'static str = "./config.json";
    pub const DEFAULT_BIND: &'static str = "0.0.0.0";
    pub const DEFAULT_PORT: u16 = 1984;
    pub const DEFAULT_ROOT: &'static str = "./";
    pub const DEFUALT_ENCLAVE: &'static str = "./keys/";
    pub const DEFAULT_IAM: &'static str = "./iam.cbor";
    pub const DEFAULT_SCOPES: &'static str = "./scopes/";
    pub const DEFAULT_USHER_MAP: &'static str = "./ushers.cbor";
    pub const DEFAULT_TRANS_REGISTRY: &'static str = "./trans.cbor";
    pub const DEFAULT_TRANS_STORE: &'static str = "./trans/";
    pub const DEFAULT_BOOTSTRAP: &'static str = "./bootstrap/";
    pub const DEFAULT_SWARM_SCOPE: &'static str = "swarm";
    pub const DEFAULT_MAX_RPC_BYTES: usize = 1024 * 1024;
    pub const DEFAULT_ACCESS_LIST: &'static str = "./access_list.cbor";

    /// # new()
    ///
    /// Makes a new config struct with the defaults
    ///
    pub fn new() -> UsherIrohConfig {
        let private_key: [u8; 32] = rand::random();
        UsherIrohConfig {
            config: UsherIrohConfig::DEFAULT_CONFIG.to_string(),
            bind: UsherIrohConfig::DEFAULT_BIND.to_string(),
            port: UsherIrohConfig::DEFAULT_PORT,
            root: UsherIrohConfig::DEFAULT_ROOT.to_string(),
            enclave: UsherIrohConfig::DEFUALT_ENCLAVE.to_string(),
            i_am: UsherIrohConfig::DEFAULT_IAM.to_string(),
            usher_sigil: None,
            usher_key: private_key,
            scopes: UsherIrohConfig::DEFAULT_SCOPES.to_string(),
            usher_map: UsherIrohConfig::DEFAULT_USHER_MAP.to_string(),
            trans_registry: UsherIrohConfig::DEFAULT_TRANS_REGISTRY.to_string(),
            trans_store: UsherIrohConfig::DEFAULT_TRANS_STORE.to_string(),
            bootstrap: UsherIrohConfig::DEFAULT_BOOTSTRAP.to_string(),
            bootstrap_scope: None,
            bootstrap_usher: None,
            sync_scope: None,
            swarm_scope: UsherIrohConfig::DEFAULT_SWARM_SCOPE.to_string(),
            join: None,
            auto_approve: false,
            storage_share: StorageShareConfig::default(),
            rebuild: false,
            observer: false,
            spatial: None,
            transforms: Vec::new(),
            enable_transforms: false,
            allow_unverified_transforms: false,
            trusted_transform_publishers: Vec::new(),
            max_rpc_bytes: UsherIrohConfig::DEFAULT_MAX_RPC_BYTES,
            access_list: UsherIrohConfig::DEFAULT_ACCESS_LIST.to_string(),
            rate_limits: ScopeRateLimitConfig::default(),
            verbose: false,
        }
    }

    /// # from_disk(path)
    ///
    /// Loads a JSON file with, in theory, the config values
    ///
    pub fn from_disk(path: String) -> Result<UsherIrohConfig> {
        let data: UsherConfigJson = serde_json::from_slice(&std::fs::read(&path)?)?;
        let enclave_path = data
            .enclave
            .clone()
            .unwrap_or_else(|| UsherIrohConfig::DEFUALT_ENCLAVE.to_string());
        let mut enclave = key::enclave::Enclave::new(Some(&enclave_path));
        let _ = enclave.populate();

        let (usher_sigil, usher_key): (Option<[u8; 10]>, [u8; 32]) =
            if let Some(usher) = data.usher_key.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                let sigil = key::Key::parse_sigil_10(usher).ok_or_else(|| {
                    anyhow!(
                        "Invalid `usher_key` in config: expected a SigilID (e.g. `💠xxxx-xxxx-xxxx-xxxx`), got `{usher}`"
                    )
                })?;
                let pk = enclave.sigils.get(&sigil).ok_or_else(|| {
                    anyhow!(
                        "Usher SigilID 💠{} not found (or has no derived Iroh EndpointId) in enclave '{}'",
                        key::Key::format_sigil_10(&sigil).to_lowercase(),
                        enclave_path
                    )
                })?;
                (Some(sigil), *pk.as_bytes())
            } else if let Some(first_sigil) = enclave.sigil_ids.first().copied() {
                let pk = enclave
                    .sigils
                    .get(&first_sigil)
                    .map(|p| *p.as_bytes())
                    .unwrap_or_else(rand::random);
                (Some(first_sigil), pk)
            } else {
                (None, rand::random())
            };
        Ok(UsherIrohConfig {
            config: path,
            bind: data
                .bind
                .unwrap_or_else(|| UsherIrohConfig::DEFAULT_BIND.to_string()),
            port: data.port.unwrap_or_else(|| UsherIrohConfig::DEFAULT_PORT),
            root: data
                .root
                .unwrap_or_else(|| UsherIrohConfig::DEFAULT_ROOT.to_string()),
            enclave: enclave_path,
            i_am: data
                .i_am
                .unwrap_or_else(|| UsherIrohConfig::DEFAULT_IAM.to_string()),
            usher_sigil,
            usher_key,
            scopes: data
                .scopes
                .unwrap_or_else(|| UsherIrohConfig::DEFAULT_SCOPES.to_string()),
            usher_map: data
                .usher_map
                .unwrap_or_else(|| UsherIrohConfig::DEFAULT_USHER_MAP.to_string()),
            trans_registry: data
                .trans_registry
                .unwrap_or_else(|| UsherIrohConfig::DEFAULT_TRANS_REGISTRY.to_string()),
            trans_store: data
                .trans_store
                .unwrap_or_else(|| UsherIrohConfig::DEFAULT_TRANS_STORE.to_string()),
            bootstrap: data
                .bootstrap
                .unwrap_or_else(|| UsherIrohConfig::DEFAULT_BOOTSTRAP.to_string()),
            bootstrap_scope: data.bootstrap_scope,
            bootstrap_usher: data.bootstrap_usher,
            sync_scope: data.sync_scope,
            swarm_scope: data
                .swarm_scope
                .as_deref()
                .map(normalize_scope_arg)
                .unwrap_or_else(|| UsherIrohConfig::DEFAULT_SWARM_SCOPE.to_string()),
            join: data.join,
            auto_approve: data.auto_approve.unwrap_or(false),
            storage_share: data.storage_share.unwrap_or_default(),
            rebuild: data.rebuild.unwrap_or(false),
            observer: data.observer.unwrap_or(false),
            spatial: data.spatial,
            transforms: data.transforms,
            enable_transforms: data.enable_transforms.unwrap_or(false),
            allow_unverified_transforms: data.allow_unverified_transforms.unwrap_or(false),
            trusted_transform_publishers: {
                let mut pubs: Vec<[u8; 10]> = data
                    .trusted_transform_publishers
                    .unwrap_or_default()
                    .iter()
                    .filter_map(|s| key::Key::parse_sigil_10(s))
                    .collect();
                if let Some(s) = usher_sigil
                    && !pubs.contains(&s)
                {
                    pubs.push(s);
                }
                pubs
            },
            max_rpc_bytes: data.max_rpc_bytes.unwrap_or(UsherIrohConfig::DEFAULT_MAX_RPC_BYTES),
            access_list: data.access_list.unwrap_or_else(|| UsherIrohConfig::DEFAULT_ACCESS_LIST.to_string()),
            rate_limits: data.rate_limits,
            verbose: data.verbose.unwrap_or(false),
        })
    }

    /// # merge(...)
    ///
    /// This takes the command line parameters passed from the Parser
    /// and merges them with a pre-existing set (usually either
    /// `UsherIrohConfig::new()` or `UsherIrohConfig::from_disk(path)`)
    ///
    #[allow(clippy::too_many_arguments)]
    pub fn merge(
        &mut self,
        config: String,
        bind: Option<String>,
        port: Option<u16>,
        root: Option<String>,
        enclave: Option<String>,
        i_am: Option<String>,
        scopes: Option<String>,
        usher_map: Option<String>,
        trans_registry: Option<String>,
        trans_store: Option<String>,
        bootstrap: Option<String>,
        bootstrap_scope: Option<String>,
        bootstrap_usher: Option<String>,
        sync_scope: Option<String>,
        swarm_scope: Option<String>,
        join: Option<String>,
        auto_approve: bool,
        share_medium: Option<String>,
        share_bytes: Option<u64>,
        share_percent: Option<f32>,
        rebuild: bool,
        observer: bool,
        enable_transforms: bool,
        allow_unverified_transforms: bool,
        verbose: bool,
    ) -> Result<()> {
        self.config = config;
        if let Some(b) = bind {
            self.bind = b;
        }
        if let Some(p) = port {
            self.port = p;
        }
        if let Some(r) = root {
            self.root = r;
        }
        if let Some(e) = enclave {
            self.enclave = e;
        }
        if let Some(i) = i_am {
            self.i_am = i;
        }
        if let Some(s) = scopes {
            self.scopes = s;
        }
        if let Some(u) = usher_map {
            self.usher_map = u;
        }
        if let Some(t) = trans_registry {
            self.trans_registry = t;
        }
        if let Some(t) = trans_store {
            self.trans_store = t;
        }
        if let Some(b) = bootstrap {
            self.bootstrap = b;
        }
        if let Some(bs) = bootstrap_scope {
            self.bootstrap_scope = Some(bs);
        }
        if let Some(bu) = bootstrap_usher {
            self.bootstrap_usher = Some(bu);
        }
        if let Some(ss) = sync_scope {
            self.sync_scope = Some(ss);
        }
        if let Some(sw) = swarm_scope {
            self.swarm_scope = normalize_scope_arg(&sw);
        }
        if let Some(j) = join {
            self.join = Some(j);
        }
        if auto_approve {
            self.auto_approve = true;
        }
        if let Some(m) = share_medium {
            self.storage_share.medium = match m.as_str() {
                "ram" => StorageMedium::Ram,
                _ => StorageMedium::Disk,
            };
        }
        if let Some(bytes) = share_bytes {
            self.storage_share.allocation = ShareAllocation::FixedBytes { bytes };
        } else if let Some(pct) = share_percent {
            self.storage_share.allocation = ShareAllocation::Percent {
                percent: pct.clamp(0.0, 100.0),
            };
        }
        if rebuild {
            self.rebuild = true
        };
        if observer {
            self.observer = true
        };
        if enable_transforms {
            self.enable_transforms = true;
        }
        if allow_unverified_transforms {
            self.allow_unverified_transforms = true;
        }
        if verbose {
            self.verbose = true
        };
        Ok(())
    }
}

impl UsherIrohConfig {
    pub fn build_context_spatial(&self) -> Option<ContextSpacial> {
        self.spatial.as_ref().map(|sp| {
            ContextSpacial::new(
                sp.s_ref.clone(),
                sp.s_data.as_deref().unwrap_or("").as_bytes().to_vec(),
            )
        })
    }
}
