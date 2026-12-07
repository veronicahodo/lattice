use std::collections::HashMap;

use anyhow::Result;
pub use scope;
pub use scope::rhex;
pub use scope::rhex::Rhex;
use scope::rhex::data::RhexData;
pub use usher;

pub mod bootstrap;
pub mod handlers;
pub mod lineage;
pub mod startup;

pub struct Lattice {
    pub scopes: HashMap<String, scope::Scope>,
    pub ushers: usher::UsherMap,
    pub gt: u64,
    pub lineage_cache: std::sync::RwLock<HashMap<String, lineage::LineageReport>>,
    pub lineage_proofs: HashMap<String, lineage::PinnedScopeAnchor>,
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
        }
    }

    pub fn add_scope(&mut self, scope: &scope::Scope) {
        self.scopes.insert(scope.name.clone(), scope.clone());
    }

    pub fn add_usher(&mut self, usher: usher::Usher) {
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
