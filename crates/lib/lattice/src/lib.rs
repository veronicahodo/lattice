use std::{collections::HashMap, sync::Arc};

use anyhow::Result;

pub use key;
pub use rhex;
pub use time;
pub use transform;

pub mod blobstore;
pub mod comms;
pub mod iam;
pub mod processor;
pub mod scope;
pub mod usher;
pub mod util;
pub mod web;
pub use crate::scope::rhex::Rhex;
use crate::scope::rhex::data::RhexData;

pub mod bootstrap;
pub mod handlers;
pub mod lineage;
pub mod startup;

pub struct Lattice {
    pub scopes: HashMap<String, crate::scope::Scope>,
    pub ushers: crate::usher::UsherMap,
    pub gt: u64,
    pub lineage_cache: std::sync::RwLock<HashMap<String, lineage::LineageReport>>,
    pub lineage_proofs: HashMap<String, lineage::PinnedScopeAnchor>,
    pub pq_key_pool: HashMap<[u8; 10], Arc<[u8]>>,
}

impl Lattice {
    /// # Genesis Master Key
    /// This is the only assumption, other than the bootstrapped
    /// addresses of the root scope ushers.
    pub const GENESIS_KEY: [u8; 32] = [
        87, 135, 128, 79, 106, 64, 254, 179, 160, 51, 227, 90, 193, 88, 114, 178, 76, 135, 38, 102,
        215, 90, 22, 212, 232, 186, 192, 17, 42, 29, 161, 109,
    ];

    pub fn new() -> Self {
        Self {
            scopes: HashMap::new(),
            ushers: HashMap::new(),
            gt: 0,
            lineage_cache: std::sync::RwLock::new(HashMap::new()),
            lineage_proofs: HashMap::new(),
            pq_key_pool: HashMap::new(),
        }
    }

    pub fn add_scope(&mut self, scope: &crate::scope::Scope) {
        let mut s = scope.clone();
        s.dedupe_pq_keys_from(&mut self.pq_key_pool);
        self.scopes.insert(s.name.clone(), s);
    }

    /// Re-interns any newly pinned PQ keys in `scope_name` against `self.pq_key_pool`.
    pub fn dedupe_scope_keys(&mut self, scope_name: &str) {
        if let Some(sc) = self.scopes.get_mut(scope_name) {
            sc.dedupe_pq_keys_from(&mut self.pq_key_pool);
        }
    }

    pub fn add_usher(&mut self, usher: crate::usher::Usher) {
        self.ushers.insert(usher.pk, usher);
    }

    pub fn reset(&mut self) {
        self.scopes = HashMap::new();
        self.ushers = HashMap::new();
        self.gt = 0;
        if let Ok(mut c) = self.lineage_cache.write() {
            c.clear();
        }
        self.lineage_proofs.clear();
        self.pq_key_pool.clear();
    }

    pub fn process_lattice_changes(
        &mut self,
        rhex: &Rhex,
        scopes_path: &String,
        verbose: &bool,
    ) -> Result<()> {
        match rhex.intent.rt.as_str() {
            "lattice:genesis" => {
                self.walk_lattice_genesis(rhex, verbose)?;
            }
            "lattice:manifesto" => {
                // Do nothing... it's equivalent to `record:markdown`
            }

            "scope:create" => {
                handlers::scope::walk::walk_scope_create(
                    &RhexData::from_slice(&rhex.data).map_err(|st| anyhow::anyhow!("Invalid scope:create RhexData: {st}"))?,
                    self,
                )?;
            }
            "scope:update" => {
                let scope_dir = if rhex.intent.scope.is_empty() {
                    "-root-"
                } else {
                    rhex.intent.scope.as_str()
                };
                handlers::scope::walk::walk_scope_update(
                    rhex,
                    &format!("{}{}/", scopes_path, scope_dir),
                    self,
                )?;
            }
            _ => {}
        };

        Ok(())
    }
}
