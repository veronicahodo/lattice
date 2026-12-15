use std::{collections::HashMap, path::Path};

use anyhow::{Result, bail};
pub use crate::scope::rhex::rt_structs::scope::{
    LineageHop, LineageReport, RtScopeCreate, RtScopeGenesis,
};
use crate::scope::rhex::{Rhex, check::CheckStatus, data::RhexData};
use serde::{Deserialize, Serialize};

use crate::Lattice;

/// Minimal pinned lineage anchor for an ancestor scope that is not fully mirrored
/// on a partial node.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PinnedScopeAnchor {
    pub scope: String,
    pub genesis_hash: Option<[u8; 32]>,
    pub parent_create_hash: Option<[u8; 32]>,
    pub parent_at: Option<u64>,
    pub head: Option<[u8; 32]>,
    pub created_subscopes: HashMap<[u8; 32], (String, u64)>,
}

struct HopView<'a> {
    scope: &'a str,
    genesis_hash: Option<[u8; 32]>,
    parent_create_hash: Option<[u8; 32]>,
    parent_at: Option<u64>,
    head: Option<[u8; 32]>,
    created_subscopes: &'a HashMap<[u8; 32], (String, u64)>,
}

pub fn parent_scope_name(scope_name: &str) -> Option<&str> {
    if scope_name.is_empty() {
        return None;
    }
    match scope_name.rsplit_once('.') {
        Some((parent, _)) => Some(parent),
        None => Some(""),
    }
}

impl Lattice {
    fn resolve_hop<'a>(&'a self, scope_name: &str) -> Option<HopView<'a>> {
        if let Some(sc) = self.scopes.get(scope_name) {
            return Some(HopView {
                scope: &sc.name,
                genesis_hash: sc.genesis_hash,
                parent_create_hash: sc.parent_create_hash,
                parent_at: sc.parent_at,
                head: sc.head,
                created_subscopes: &sc.created_subscopes,
            });
        }
        if let Some(p) = self.lineage_proofs.get(scope_name) {
            return Some(HopView {
                scope: &p.scope,
                genesis_hash: p.genesis_hash,
                parent_create_hash: p.parent_create_hash,
                parent_at: p.parent_at,
                head: p.head,
                created_subscopes: &p.created_subscopes,
            });
        }
        None
    }

    /// Cached wrapper around `verify_lineage`; caches only verified reports since
    /// a scope's genesis/create lineage is immutable once anchored.
    pub fn verify_lineage_cached(&self, scope_name: &str) -> LineageReport {
        if let Ok(guard) = self.lineage_cache.read()
            && let Some(hit) = guard.get(scope_name)
        {
            return hit.clone();
        }
        let report = self.verify_lineage(scope_name);
        if report.verified
            && let Ok(mut guard) = self.lineage_cache.write()
        {
            guard.insert(scope_name.to_string(), report.clone());
        }
        report
    }

    /// Verifies that `scope_name` traces continuously through `scope:create` -> `scope:genesis`
    /// causal and temporal anchors all the way back to the root `lattice:genesis` record.
    /// Checks full mirrored `self.scopes` first and falls back to pinned `self.lineage_proofs`.
    pub fn verify_lineage(&self, scope_name: &str) -> LineageReport {
        let mut hops = Vec::new();
        let mut cur = scope_name;

        loop {
            let Some(sc) = self.resolve_hop(cur) else {
                return LineageReport {
                    verified: false,
                    root_genesis_hash: None,
                    hops,
                    error: Some(format!("Missing scope '{cur}' in lattice")),
                    proof_records: Vec::new(),
                };
            };

            hops.push(LineageHop {
                scope: sc.scope.to_string(),
                genesis_hash: sc.genesis_hash,
                parent_create_hash: sc.parent_create_hash,
                parent_at: sc.parent_at,
                head: sc.head,
            });

            if cur.is_empty() {
                if sc.genesis_hash.is_none() || sc.head.is_none() {
                    return LineageReport {
                        verified: false,
                        root_genesis_hash: sc.genesis_hash,
                        hops,
                        error: Some("Root scope has no lattice:genesis hash".to_string()),
                        proof_records: Vec::new(),
                    };
                }
                return LineageReport {
                    verified: true,
                    root_genesis_hash: sc.genesis_hash,
                    hops,
                    error: None,
                    proof_records: Vec::new(),
                };
            }

            let Some(parent_name) = parent_scope_name(cur) else {
                return LineageReport {
                    verified: false,
                    root_genesis_hash: None,
                    hops,
                    error: Some(format!("Cannot resolve parent for '{cur}'")),
                    proof_records: Vec::new(),
                };
            };
            let Some(parent_sc) = self.resolve_hop(parent_name) else {
                return LineageReport {
                    verified: false,
                    root_genesis_hash: None,
                    hops,
                    error: Some(format!("Missing parent scope '{parent_name}'")),
                    proof_records: Vec::new(),
                };
            };
            let Some(create_hash) = sc.parent_create_hash else {
                return LineageReport {
                    verified: false,
                    root_genesis_hash: None,
                    hops,
                    error: Some(format!(
                        "Scope '{cur}' is missing parent_create_hash in scope:genesis"
                    )),
                    proof_records: Vec::new(),
                };
            };
            let Some((created_name, created_at)) = parent_sc.created_subscopes.get(&create_hash) else {
                return LineageReport {
                    verified: false,
                    root_genesis_hash: None,
                    hops,
                    error: Some(format!(
                        "Parent scope '{parent_name}' has no scope:create matching {}",
                        hex::encode(create_hash)
                    )),
                    proof_records: Vec::new(),
                };
            };
            if created_name != cur {
                return LineageReport {
                    verified: false,
                    root_genesis_hash: None,
                    hops,
                    error: Some(format!(
                        "Parent scope:create target '{created_name}' does not match '{cur}'"
                    )),
                    proof_records: Vec::new(),
                };
            }
            if let Some(pat) = sc.parent_at
                && pat != *created_at
            {
                return LineageReport {
                    verified: false,
                    root_genesis_hash: None,
                    hops,
                    error: Some(format!(
                        "Temporal mismatch on '{cur}': child parent_at={pat}, parent scope:create at={created_at}"
                    )),
                    proof_records: Vec::new(),
                };
            }

            cur = parent_name;
        }
    }

    /// Collects minimal `lattice:genesis`, `scope:genesis`, and `scope:create` proof `Rhex`
    /// records from disk for `scope_name` and all of its ancestors.
    pub fn collect_lineage_proof_records(&self, scope_name: &str, scopes_root: &str) -> Vec<Rhex> {
        let mut out = Vec::new();
        let mut cur_opt = Some(scope_name);
        while let Some(cur) = cur_opt {
            let dir_name = if cur.is_empty() { "-root-" } else { cur };
            let dir = format!("{scopes_root}{dir_name}/");
            if let Ok(chain) = Rhex::chain_from_disk(&dir) {
                for r in chain {
                    if matches!(
                        r.intent.rt.as_str(),
                        "lattice:genesis" | "scope:genesis" | "scope:create"
                    ) {
                        out.push(r);
                    }
                }
            }
            cur_opt = parent_scope_name(cur);
        }
        out
    }

    /// Verifies `data_hash`, `curr` hash, and cryptographic `Author`/`Usher` Falcon-512
    /// signatures on each proof `Rhex` record before pinning into `self.lineage_proofs`.
    pub fn pin_lineage_proof_records(&mut self, records: &[Rhex]) -> Result<usize> {
        let mut pinned = 0usize;
        for r in records {
            if r.check_data_hash()? != CheckStatus::Success {
                bail!("Proof record {} failed data_hash check", r.intent.rt);
            }
            if r.check_curr_hash()? != CheckStatus::Success {
                bail!("Proof record {} failed curr_hash check", r.intent.rt);
            }
            if r.context.is_none() {
                bail!("Proof record {} missing context", r.intent.rt);
            }
            let curr = r
                .curr
                .ok_or_else(|| anyhow::anyhow!("Proof record {} missing curr hash", r.intent.rt))?;
            let mut has_valid_author = false;
            let mut has_valid_usher = false;
            for sig in &r.sigs {
                if sig.pk.key_bytes.len() <= 10 {
                    continue;
                }
                let ok = sig
                    .validate_with_pq_bytes(&r.get_hash(sig.t), &sig.pk.key_bytes)
                    .unwrap_or(false);
                if !ok {
                    bail!("Proof record {} has invalid {:?} signature", r.intent.rt, sig.t);
                }
                match sig.t {
                    crate::scope::rhex::signature::RhexSignatureType::Author => {
                        if sig.pk.sigil_id_bytes() == Some(r.intent.author) {
                            has_valid_author = true;
                        }
                    }
                    crate::scope::rhex::signature::RhexSignatureType::Usher => {
                        has_valid_usher = true;
                    }
                    _ => {}
                }
            }
            if !has_valid_author || !has_valid_usher {
                bail!(
                    "Proof record {} missing valid inline Author or Usher signature",
                    r.intent.rt
                );
            }
            let entry = self
                .lineage_proofs
                .entry(r.intent.scope.clone())
                .or_insert_with(|| PinnedScopeAnchor {
                    scope: r.intent.scope.clone(),
                    ..Default::default()
                });
            match r.intent.rt.as_str() {
                "lattice:genesis" => {
                    entry.genesis_hash = Some(curr);
                    if entry.head.is_none() {
                        entry.head = Some(curr);
                    }
                    pinned += 1;
                }
                "scope:genesis" => {
                    entry.genesis_hash = Some(curr);
                    if entry.head.is_none() {
                        entry.head = Some(curr);
                    }
                    if let Ok(RhexData::Binary(b)) | Ok(RhexData::Json(b)) = RhexData::from_slice(&r.data)
                        && let Ok(sg) = RtScopeGenesis::from_slice(&b)
                    {
                        entry.parent_create_hash = sg.parent_create_hash;
                        entry.parent_at = sg.parent_at;
                    }
                    pinned += 1;
                }
                "scope:create" => {
                    let at = r.context.as_ref().map(|c| c.at).unwrap_or(0);
                    if let Ok(RhexData::Binary(b)) = RhexData::from_slice(&r.data)
                        && let Ok(sc) = RtScopeCreate::from_slice(&b)
                    {
                        entry.created_subscopes.insert(curr, (sc.scope, at));
                        pinned += 1;
                    }
                }
                _ => {}
            }
        }
        if let Ok(mut cache) = self.lineage_cache.write() {
            cache.clear();
        }
        Ok(pinned)
    }

    pub fn save_lineage_proofs(&self, path: &Path) -> Result<()> {
        let bytes = cbor2::to_canonical_vec(&self.lineage_proofs)?;
        std::fs::write(path, bytes)?;
        Ok(())
    }

    pub fn load_lineage_proofs(&mut self, path: &Path) -> Result<()> {
        if !path.is_file() {
            return Ok(());
        }
        let bytes = std::fs::read(path)?;
        self.lineage_proofs = cbor2::from_slice(&bytes)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scope::{
        Scope,
        rhex::{context::RhexContext, intent::RhexIntent},
    };

    fn sign_and_finalize(mut r: Rhex, author: &key::Key, usher: &key::Key) -> Rhex {
        use crate::scope::rhex::signature::{RhexSignature, RhexSignatureType};
        r.intent.author = author.sigil_bytes();
        r.intent.usher = usher.pk.expect("generated key has iroh pk");
        let ah = r.get_hash(RhexSignatureType::Author);
        let (a_pq, a_pk, a_sig) = author.sign_agile(&ah).unwrap();
        r.sigs.push(RhexSignature::from_agile_inline(a_pq, a_pk, a_sig, RhexSignatureType::Author));

        let uh = r.get_hash(RhexSignatureType::Usher);
        let (u_pq, u_pk, u_sig) = usher.sign_agile(&uh).unwrap();
        r.sigs.push(RhexSignature::from_agile_inline(u_pq, u_pk, u_sig, RhexSignatureType::Usher));

        r.finalize().unwrap();
        r
    }

    #[test]
    fn partial_node_verifies_leaf_lineage_with_pinned_proofs_only() {
        let author = key::Key::generate(Some("author".to_string()), None, None);
        let usher = key::Key::generate(Some("usher".to_string()), None, None);
        let pk = usher.pk.expect("generated key has iroh pk");

        // 1. Build root `lattice:genesis` record
        let mut root_gen = Rhex::new();
        root_gen.intent.scope = "".to_string();
        root_gen.intent.rt = "lattice:genesis".to_string();
        root_gen.context = Some(RhexContext { at: 100, s: None });
        let root_gen = sign_and_finalize(root_gen, &author, &usher);

        // 2. Build `scope:create` in root (`""`) for `"org"` at `at = 200`
        let sc = RtScopeCreate {
            scope: "org".to_string(),
            creator: author.sigil_bytes(),
            ushers: vec![pk],
        };
        let sc_data = RhexData::Binary(sc.to_vec().unwrap());
        let mut sc_intent = RhexIntent::new();
        sc_intent.scope = "".to_string();
        sc_intent.rt = "scope:create".to_string();
        sc_intent.data_hash = Some(sc_data.get_data_hash());
        let sc_rhex = sign_and_finalize(
            Rhex::build_with(
                &sc_intent,
                &Some(RhexContext { at: 200, s: None }),
                &vec![],
                &Some(sc_data.to_vec().unwrap()),
            ),
            &author,
            &usher,
        );

        // 3. Build `org` `scope:genesis` -> `scope:create` for `"org.leaf"`
        let org_gen_payload = RtScopeGenesis {
            desc: "org".to_string(),
            parent_create_hash: sc_rhex.curr,
            parent_at: Some(200),
        };
        let org_gen_data = RhexData::Json(org_gen_payload.to_vec().unwrap());
        let mut org_gen_intent = RhexIntent::new();
        org_gen_intent.scope = "org".to_string();
        org_gen_intent.rt = "scope:genesis".to_string();
        org_gen_intent.data_hash = Some(org_gen_data.get_data_hash());
        let org_gen_rhex = sign_and_finalize(
            Rhex::build_with(
                &org_gen_intent,
                &Some(RhexContext { at: 210, s: None }),
                &vec![],
                &Some(org_gen_data.to_vec().unwrap()),
            ),
            &author,
            &usher,
        );

        let leaf_sc = RtScopeCreate {
            scope: "org.leaf".to_string(),
            creator: author.sigil_bytes(),
            ushers: vec![pk],
        };
        let leaf_sc_data = RhexData::Binary(leaf_sc.to_vec().unwrap());
        let mut leaf_sc_intent = RhexIntent::new();
        leaf_sc_intent.scope = "org".to_string();
        leaf_sc_intent.rt = "scope:create".to_string();
        leaf_sc_intent.data_hash = Some(leaf_sc_data.get_data_hash());
        let leaf_sc_rhex = sign_and_finalize(
            Rhex::build_with(
                &leaf_sc_intent,
                &Some(RhexContext { at: 300, s: None }),
                &vec![],
                &Some(leaf_sc_data.to_vec().unwrap()),
            ),
            &author,
            &usher,
        );

        // 4. Partial node ONLY has `org.leaf` in `lattice.scopes` (zero ancestor Scopes!)
        let mut partial = Lattice::new();
        let mut leaf_scope = Scope::new(&"org.leaf".to_string(), &pk).unwrap();
        leaf_scope.genesis_hash = Some([7u8; 32]);
        leaf_scope.head = Some([7u8; 32]);
        leaf_scope.parent_create_hash = leaf_sc_rhex.curr;
        leaf_scope.parent_at = Some(300);
        partial.add_scope(&leaf_scope);

        // Before pinning proofs, lineage verification fails due to missing parent `org`
        assert!(!partial.verify_lineage("org.leaf").verified);

        // Pin ancestor proof records
        let pinned = partial
            .pin_lineage_proof_records(&[root_gen, sc_rhex, org_gen_rhex, leaf_sc_rhex])
            .unwrap();
        assert_eq!(pinned, 4);

        // Now `verify_lineage_cached("org.leaf")` succeeds with zero parent Scopes in memory!
        let report = partial.verify_lineage_cached("org.leaf");
        assert!(report.verified, "Expected verified lineage, got {:?}", report.error);
        assert_eq!(report.hops.len(), 3);
    }
}

#[cfg(test)]
mod forge_tests {
    use super::*;
    use crate::scope::rhex::context::RhexContext;

    #[test]
    fn unsigned_lineage_proof_is_rejected() {
        let mut fake = Rhex::new();
        fake.intent.scope = "".to_string();
        fake.intent.rt = "lattice:genesis".to_string();
        fake.context = Some(RhexContext { at: 100, s: None });
        fake.finalize().unwrap();

        let mut lattice = Lattice::new();
        assert!(lattice.pin_lineage_proof_records(&[fake]).is_err());
    }
}
