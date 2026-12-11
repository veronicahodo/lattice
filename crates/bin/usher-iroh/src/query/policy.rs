use anyhow::Result;
use lattice::{
    Rhex,
    rhex::rt_structs::policy::RtPolicySet,
    scope::{Scope, handlers},
};

pub fn request_policy(rhex: &Rhex, scope: &Scope) -> Result<RtPolicySet> {
    let policy = handlers::request::action::action_request_policy(rhex, scope)?;
    Ok(policy)
}
