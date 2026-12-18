use std::collections::BTreeSet;

use anyhow::{Result, bail};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use lattice::{Lattice, rhex::rt_structs::usher::UsherRole, util::log};

use crate::config::UsherIrohConfig;

/// Exports the active root (`""`) actor and mirror usher `EndpointId`s as a
/// flat JSON array of base64url strings (`["...", "..."]`).
pub fn run_export_bootstrap(config_path: String, output: Option<String>) -> Result<()> {
    let config = UsherIrohConfig::from_disk(config_path)?;
    let mut lattice = Lattice::new();
    lattice.build_from_disk(&config.scopes, config.verbose)?;

    let Some(root_scope) = lattice.scopes.get("") else {
        bail!("Root scope (\"\") not found in {}", config.scopes);
    };

    let now_gt = time::get_current_time();
    let active_by_role = root_scope.ushers_at(now_gt)?;

    let mut addresses: BTreeSet<String> = BTreeSet::new();
    for (role, members) in active_by_role {
        if matches!(role, UsherRole::Actor | UsherRole::Mirror) {
            for pk in members.keys() {
                addresses.insert(URL_SAFE_NO_PAD.encode(pk.as_bytes()));
            }
        }
    }

    let list: Vec<String> = addresses.into_iter().collect();
    let json = serde_json::to_string_pretty(&list)?;

    if let Some(out_path) = output.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(parent) = std::path::Path::new(out_path).parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(out_path, format!("{json}\n"))?;
        log::ok(
            "bootstrap",
            format!("wrote {} root actor/mirror address(es) to {out_path}", list.len()),
        );
    } else {
        println!("{json}");
    }

    Ok(())
}
