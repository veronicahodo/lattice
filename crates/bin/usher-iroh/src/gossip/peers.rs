use std::collections::HashSet;

use iroh::PublicKey;
use lattice::{scope::Scope, usher::UsherMap};

/// Collects bootstrap peer `PublicKey`s for a scope from its active ushers
/// and the global `UsherMap`, excluding `self_key`.
pub fn collect_bootstrap_peers(
    scope: &Scope,
    usher_map: &UsherMap,
    self_key: &PublicKey,
) -> Vec<PublicKey> {
    let mut seen = HashSet::new();
    let now = time::get_current_time();

    if let Ok(role_map) = scope.usher_index_at(now) {
        for keys in role_map.into_values() {
            for pk in keys {
                if &pk != self_key {
                    seen.insert(pk);
                }
            }
        }
    }

    for pk in usher_map.keys() {
        if pk != self_key {
            seen.insert(*pk);
        }
    }

    seen.into_iter().collect()
}
