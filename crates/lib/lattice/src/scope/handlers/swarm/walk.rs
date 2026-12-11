use anyhow::{Result, bail};
use rhex::Rhex;

use crate::scope::{Scope, handlers::swarm::verify::verify_swarm_join_claim};

pub fn walk_swarm_join_claim(rhex: &Rhex, scope: &mut Scope) -> Result<()> {
    let (claim, _) = verify_swarm_join_claim(rhex)?;
    if scope.claimed_invites.contains(&claim.invite_id_hex) {
        bail!("Invite {} has already been claimed", claim.invite_id_hex);
    }
    scope.claimed_invites.insert(claim.invite_id_hex);
    Ok(())
}
