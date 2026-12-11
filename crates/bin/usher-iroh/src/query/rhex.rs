use anyhow::Result;
use lattice::{
    Rhex,
    scope::{Scope, handlers},
};

pub fn request_rhex(rhex: &Rhex, scopes_path: &String, scope: &Scope) -> Result<Vec<Rhex>> {
    let out = handlers::request::action::action_request_rhex(rhex, scope, scopes_path)?;
    Ok(out)
}
