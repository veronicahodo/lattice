use std::{path::PathBuf, process::exit, sync::Arc};

use crate::{
    cli::{Cli, Commands},
    config::UsherIrohConfig,
};
use clap::Parser;
use lattice::comms::chatter::ChatterRequest;
pub mod access;
pub mod append;
pub mod author;
pub mod bootstrap;
pub mod cli;
pub mod config;
pub mod gossip;
pub mod log;
pub mod observe;
pub mod process;
pub mod quorum;
pub mod query;
pub mod response;
pub mod server;
pub mod setup;
pub mod storage;
pub mod swarm;
pub mod trans;
pub mod usher;

#[tokio::main]
async fn main() {
    log::set_source("usher-iroh");
    log::info("boot", "Lattice Usher Daemon (iroh)");

    let cli = Cli::parse();
    match cli.command {
        Commands::Listen {
            config,
            bind,
            port,
            root,
            i_am,
            scopes,
            usher_map,
            trans_registry,
            trans_store,
            bootstrap,
            bootstrap_scope,
            bootstrap_usher,
            sync_scope,
            swarm_scope,
            join,
            auto_approve,
            share_medium,
            share_bytes,
            share_percent,
            rebuild,
            observer,
            enable_transforms,
            allow_unverified_transforms,
        } => {
            let enclave = cli.enclave;
            let verbose = cli.verbose;
            log::debug(verbose, "config", format!("loading {config}"));
            let config_string = config.clone();
            let config = UsherIrohConfig::from_disk(config);
            if config.is_err() {
                log::err(
                    "config",
                    format!("failed to load: {}", config.err().unwrap()),
                );
                exit(1);
            }
            let mut config = config.unwrap();
            let merge_status = config.merge(
                config_string,
                bind,
                port,
                root,
                enclave,
                i_am,
                scopes,
                usher_map,
                trans_registry,
                trans_store,
                bootstrap,
                bootstrap_scope,
                bootstrap_usher,
                sync_scope,
                swarm_scope,
                join,
                auto_approve,
                share_medium,
                share_bytes,
                share_percent,
                rebuild,
                observer,
                enable_transforms,
                allow_unverified_transforms,
                verbose,
            );
            if merge_status.is_err() {
                log::err("config", "failed to merge CLI overrides");
                exit(2);
            }

            log::debug(verbose, "boot", "starting listener");
            let run_status = server::run(Arc::new(config)).await;
            if run_status.is_err() {
                log::err(
                    "server",
                    format!("exited with error: {}", run_status.err().unwrap()),
                );
                exit(3);
            }
        }
        Commands::Submit { chatter } => {
            let chatter: Vec<ChatterRequest> =
                cbor2::from_slice(&std::fs::read(&PathBuf::from(chatter)).unwrap()).unwrap();
            let _ = lattice::comms::submit::submit(chatter).await;
        }
        Commands::Init { dir, name, key_file } => {
            if let Err(e) = setup::run_init(dir, name, key_file) {
                log::err("init", format!("{e}"));
                exit(1);
            }
        }
        Commands::Invite { config, scope, alias, ttl, role, linked } => {
            if let Err(e) = setup::run_invite(config, scope, alias, ttl, role, linked).await {
                log::err("invite", format!("{e}"));
                exit(1);
            }
        }
        Commands::Join { uri, usher, key, key_file, dir, medium, percent } => {
            if let Err(e) = setup::run_join(uri, usher, key, key_file, dir, medium, percent).await {
                log::err("join", format!("{e}"));
                exit(1);
            }
        }
    }
}
