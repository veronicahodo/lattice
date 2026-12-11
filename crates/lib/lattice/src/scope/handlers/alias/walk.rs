use anyhow::Result;
use rhex::Rhex;

use crate::scope::{Scope, handlers};

pub fn walk_alias_set(rhex: &Rhex, scope: &mut Scope, scopes_path: &String) -> Result<()> {
    let alias_set = handlers::alias::verify::verify_alias_set(
        rhex,
        &format!("{}{}/", scopes_path, scope.name),
    )?;
    let key = alias_set
        .label
        .strip_prefix('@')
        .unwrap_or(&alias_set.label)
        .to_ascii_lowercase();
    scope.aliases.insert(key, alias_set.address);
    Ok(())
}
