use std::{collections::HashMap, fs};

use anyhow::Result;
use iroh::PublicKey;
use crate::scope::{
    Scope,
    membership::Membership,
    rhex::{
        Rhex,
        rt_structs::usher::{UsherRole, UsherStatus},
    },
};
// use transform::registry::TransformRegistry;
use crate::util::verbose_println;

use crate::Lattice;

impl Lattice {
    pub fn build_from_disk(
        &mut self,
        path: &String,
        // trans_reg: &TransformRegistry,
        verbose: bool,
    ) -> Result<()> {
        print!("Loading scopes from {}", path);
        let mut entries: Vec<_> =
            std::fs::read_dir(path)?.collect::<std::result::Result<Vec<_>, _>>()?;
        // Process root scope before subscopes so `scope:create` entries exist first.
        entries.sort_by_key(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            (!name.starts_with("-root-"), name)
        });
        verbose_println("".to_string(), verbose);
        for entry in entries {
            let (dir, scope_path) = if entry.path().is_dir()
                || entry.path().extension().is_some_and(|e| e == "rchain")
            {
                if entry.path().is_dir() {
                    let path = format!("{}/genesis.rhex", entry.path().display());
                    if fs::exists(&path)? {
                        (
                            true,
                            format!(
                                "{}/",
                                entry.path().as_os_str().to_str().unwrap().to_string()
                            ),
                        )
                    } else {
                        continue;
                    }
                } else {
                    let path = entry.path().as_os_str().to_str().unwrap().to_string();
                    (false, path)
                }
            } else {
                continue;
            };

            if verbose {
                println!("    🌐 Loading scope: {}...", scope_path);
            } else {
                print!(".");
            }
            let rchain = if dir {
                Rhex::chain_from_disk(&scope_path)?
            } else {
                let rchain_bin = std::fs::read(scope_path)?;
                cbor2::from_slice(&rchain_bin)?
            };

            let scope_string = &rchain[0].intent.scope;

            for rhex in &rchain {
                self.process_lattice_changes(rhex, path, &verbose)?;
            }

            let scope = self.scopes.get_mut(scope_string).unwrap();
            for rhex in &rchain {
                scope.process_scope_changes(&rhex)?;
                scope.head = rhex.curr;
            }
            verbose_println("done!".to_string(), verbose);
            if verbose {
                println!("{}", scope_string);
            }
        }

        // Failsafe if there's no scopes at all
        let len = self.scopes.len();
        if len == 0 {
            let genesis_key = PublicKey::from_bytes(&Lattice::GENESIS_KEY)?;
            let genesis_sigil = crate::scope::rhex::signature::sigil_bytes_for_pk(genesis_key.as_bytes());
            let mut new_root: Scope = Scope::new_with_sigil(&"".to_string(), genesis_sigil, &genesis_key)?;
            new_root.add_membership(
                "world_line_zero".to_string(),
                vec![genesis_sigil],
                Membership {
                    issued: 0,
                    eff: 0,
                    exp: 1_000_000_000_000_000,
                    by: genesis_sigil,
                },
            )?;
            let usher_status = UsherStatus {
                issued: 0,
                eff: 0,
                exp: 1_000_000_000_000_000,
                by: genesis_sigil,
            };
            let mut map = HashMap::new();
            map.insert(genesis_key.clone(), vec![usher_status]);
            new_root.ushers.insert(UsherRole::Actor, map.clone());
            new_root.head = None;
            new_root.updated = 0;
            self.add_scope(&new_root);
        }
        Ok(())
    }
}
