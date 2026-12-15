use lattice::util::log;
use std::path::Path;

use anyhow::Result;
use lattice::iam::IAm;
use key::enclave::Enclave;
use lattice::Lattice;
use transform::registry::TransformRegistry;

use crate::config::UsherIrohConfig;
use crate::{server};

/// # init_resource<T, FInit, FLoad>(...)
///
/// This loads a resource from file, creating it if necessary
///
pub fn ensure_node_dirs(config: &UsherIrohConfig) -> Result<()> {
    for dir in [
        &config.root,
        &config.enclave,
        &config.scopes,
        &config.trans_store,
        &config.bootstrap,
    ] {
        if !dir.trim().is_empty() {
            std::fs::create_dir_all(dir)?;
        }
    }
    for file_path in [
        &config.i_am,
        &config.usher_map,
        &config.trans_registry,
    ] {
        if let Some(parent) = Path::new(file_path).parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
    }
    Ok(())
}

pub fn init_resource<T, FInit, FLoad>(
    path: &str,
    label: &str,
    verbose: bool,
    rebuild_fn: FInit,
    load_fn: FLoad,
) -> Result<T>
where
    FInit: FnOnce() -> Result<()>,
    FLoad: FnOnce() -> Result<T>,
{
    if !Path::new(path).exists() {
        if let Some(parent) = Path::new(path).parent() && !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
        log::debug(verbose, "init", format!("{label} missing, initializing"));
        rebuild_fn()?;
    }
    let resource = load_fn()?;
    log::debug(verbose, "init", format!("loaded {label}"));

    Ok(resource)
}

/// # init_lattice(config, registry)
///
/// This sets up the lattice as seen by this usher. It walks through
/// scopes and verifies everything is hunky dory before we kick off
/// the listener
///
pub fn init_lattice(config: &UsherIrohConfig, _registry: &TransformRegistry) -> Result<Lattice> {
    let lattice = if config.rebuild {
        log::info("init", format!("rebuilding from {}", config.bootstrap));
        server::rebuild::rebuild(config).unwrap()
    } else {
        let mut building_lattice = Lattice::new();
        building_lattice.build_from_disk(&config.scopes, /* registry, */ config.verbose)?;
        building_lattice
    };
    log::ok("lattice", format!("{} scope(s) loaded", lattice.scopes.len()));
    Ok(lattice)
}

/// # init_enclave(config, iam)
///
/// This takes each entry in the IAm that is set to Local and makes
/// sure we can in fact sign as those keys.
///
pub fn init_enclave(config: &UsherIrohConfig, iam: &IAm) -> Result<Enclave> {
    let mut enclave = Enclave::new(Some(&config.enclave.clone()));
    enclave.populate()?;
    enclave.check_map(iam.get_local()?)?;
    log::debug(config.verbose, "enclave", format!("{} key(s) verified", enclave.keys.len()));

    Ok(enclave)
}
