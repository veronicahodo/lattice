use anyhow::Result;
use rhex::{
    Rhex,
    rt_structs::policy::{RtPolicySet, Rule},
};

use crate::scope::Scope;

fn post_genesis_policy(desc: &str, group: &str, effective_at: u64) -> RtPolicySet {
    RtPolicySet {
        desc: desc.to_string(),
        rules: vec![Rule {
            append: vec![group.to_string()],
            k: 1,
            o: 1,
            quorum: vec![group.to_string()],
            delay: 1_000_000_000_000,
            rt: vec!["policy:set".to_string()],
            window: 25_000,
        }],
        eff: effective_at,
        exp: 1_000_000_000_000_000,
        tags: vec!["genesis".to_string()],
        issued: effective_at,
    }
}

pub fn walk_scope_genesis(rhex: &Rhex, scope: &mut Scope) -> Result<()> {
    let at = rhex.context.as_ref().map(|c| c.at).unwrap_or(0);
    if let Ok(rhex::data::RhexData::Json(j)) = rhex::data::RhexData::from_slice(&rhex.data)
        && let Ok(sg) = rhex::rt_structs::scope::RtScopeGenesis::from_slice(&j)
    {
        if let Some(pat) = sg.parent_at
            && at < pat
        {
            anyhow::bail!("scope:genesis context.at ({at}) precedes parent scope:create ({pat})");
        }
        scope.parent_create_hash = sg.parent_create_hash;
        scope.parent_at = sg.parent_at;
    }
    let policy = post_genesis_policy("Post-Scope-Genesis Policy", "creator", at);
    scope.policy_map.push((at, policy));
    Ok(())
}

pub fn walk_lattice_genesis_scope(rhex: &Rhex, scope: &mut Scope) -> Result<()> {
    let at = rhex.context.as_ref().map(|c| c.at).unwrap_or(0);
    let policy = post_genesis_policy("Post-Lattice-Genesis Policy", "world_line_zero", at);
    scope.policy_map.push((at, policy));
    Ok(())
}

pub fn walk_scope_request(_rhex: &Rhex) -> Result<()> {
    Ok(())
}

pub fn walk_scope_revoke(rhex: &Rhex, scope: &mut Scope) -> Result<()> {
    let _ = crate::scope::handlers::scope::verify::verify_scope_revoke(rhex)?;
    scope.revoked = true;
    Ok(())
}
