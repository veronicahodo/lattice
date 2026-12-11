use std::collections::BTreeMap;

use anyhow::{Result, bail};
use lattice::{
    Lattice, Rhex,
    rhex::data::RhexData,
    scope::{Scope, handlers},
};

pub fn request_head(rhex: &Rhex, scope: &Scope) -> Result<Option<[u8; 32]>> {
    let head = handlers::request::action::action_request_head(rhex, scope)?;
    Ok(head)
}

/// Multi-scope head lookup (`query:heads`).
/// Payload may be empty (returns all hosted scopes) or CBOR/JSON `Vec<String>` scope filter.
pub fn request_heads(rhex: &Rhex, lattice: &Lattice) -> Result<BTreeMap<String, Option<[u8; 32]>>> {
    let requested: Vec<String> = if rhex.data.is_empty() {
        Vec::new()
    } else {
        match RhexData::from_slice(&rhex.data)
            .map_err(|e| anyhow::anyhow!("Invalid query:heads RhexData: {e}"))?
        {
            RhexData::None => Vec::new(),
            RhexData::Binary(b) => cbor2::from_slice(&b)?,
            RhexData::Json(j) => serde_json::from_slice(&j)?,
            _ => bail!("Expected Binary, Json, or None payload for query:heads"),
        }
    };

    let mut out = BTreeMap::new();
    if requested.is_empty() {
        for (name, scope) in &lattice.scopes {
            out.insert(name.clone(), scope.head);
        }
    } else {
        for name in requested {
            if !Rhex::is_valid_scope_name(&name) {
                continue;
            }
            if let Some(scope) = lattice.scopes.get(&name) {
                out.insert(name, scope.head);
            }
        }
    }
    Ok(out)
}
