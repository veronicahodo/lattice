use std::fs;

use anyhow::{Result, bail};
use lattice::Rhex;

pub async fn append_disk(rhex: &Rhex, scope_path: &String) -> Result<()> {
    if !Rhex::is_valid_scope_name(&rhex.intent.scope) {
        bail!("Refusing append_disk for invalid scope '{}'", rhex.intent.scope);
    }
    let scope_name = match rhex.intent.scope.as_str() {
        "" => "-root-",
        s => s,
    };
    let filename = match rhex.intent.prev {
        None => "genesis.rhex".to_string(),
        Some(hash) => format!("{}.rhex", hex::encode(hash)),
    };
    let scope_dir = format!("{}{}", scope_path, scope_name);

    let fullname = format!("{}/{}", scope_dir, filename);
    if !fs::exists(&scope_dir)? {
        fs::create_dir_all(scope_dir)?;
    }
    rhex.single_disk_put(&fullname)?;
    Ok(())
}
