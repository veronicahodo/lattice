use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use clap::Parser;

use cli::Commands;

mod build;
mod cli;
mod finalize;
mod genesis;
mod get_head;
mod submit;
mod swarm;
mod view;

#[tokio::main]
async fn main() {
    println!("Lattice R⬢ Crafting Tool {}", env!("CARGO_PKG_VERSION"));
    let cli = cli::Cli::parse();
    match cli.command {
        Commands::Build {
            prev,
            scope,
            author,
            usher,
            schema,
            rt,
            data,
            json,
            output,
            get_head,
            enclave,
        } => {
            let status = build::build(
                prev, scope, author, usher, schema, rt, data, json, output, get_head, enclave,
            )
            .await;
            if let Err(e) = status {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        Commands::Finalize {
            input,
            output,
            use_curr,
        } => {
            let _ = finalize::finalize(input, output, use_curr);
        }
        Commands::Genesis { config } => {
            let config = match config {
                None => "./config.json".to_string(),
                Some(cfg) => cfg,
            };
            let status = genesis::do_genesis(config);
            match status {
                Ok(prev) => println!("Last Hash: {}", URL_SAFE_NO_PAD.encode(prev)),
                Err(e) => eprintln!("{e}"),
            }
        }
        Commands::View { input } => {
            let _ = view::view(input);
        }
        Commands::Submit {
            rhex,
            address,
            request,
            token,
            enclave,
        } => {
            let status = submit::submit(rhex, address, request, token, enclave).await;
            if let Err(s) = status {
                eprintln!("{s:?}");
                std::process::exit(1);
            }
        }
        Commands::Swarm { action } => {
            if let Err(e) = swarm::run(action).await {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
    }
}
