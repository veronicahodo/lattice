use anyhow::Result;
use lattice::{
    Rhex,
    scope::{Scope, handlers},
};

pub fn request_head(rhex: &Rhex, scope: &Scope) -> Result<Option<[u8; 32]>> {
    let head = handlers::request::action::action_request_head(rhex, scope)?;
    Ok(head)
}
