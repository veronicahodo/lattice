use std::path::PathBuf;
use clap::{Parser, Subcommand};
use crate::pack::DEFAULT_WASM_TARGET;

#[derive(Parser)]
#[command(
    name = "trans-pack",
    about = "Compile, package, sign, compress, and post Wasm transforms to the Lattice"
)]
pub struct Cli {
    #[command(subcommand)]
    pub cmd: Cmd,
}

#[derive(Subcommand)]
pub enum Cmd {
    /// Compiles a wasm32-unknown-unknown transform crate and optionally writes a zstd-compressed `.trans` TransformPackage.
    Build {
        #[arg(long, default_value = "./Cargo.toml")]
        manifest_path: PathBuf,
        #[arg(long, default_value = DEFAULT_WASM_TARGET)]
        target: String,
        #[arg(long)]
        lib_name: Option<String>,
        #[arg(long)]
        descriptor: Option<PathBuf>,
        #[arg(long)]
        out: Option<PathBuf>,
        /// Optional Enclave directory to Falcon-512 sign the TransformPackage
        #[arg(long)]
        enclave: Option<String>,
        /// Optional publisher SigilID in --enclave (defaults to first key)
        #[arg(long)]
        signer: Option<String>,
    },
    /// Compiles (or takes `--wasm`), packages, Falcon-512 signs, zstd-compresses, and posts a TransformPackage blob + alias to an usher.
    Post {
        #[arg(long, default_value = "./Cargo.toml")]
        manifest_path: PathBuf,
        #[arg(long, default_value = DEFAULT_WASM_TARGET)]
        target: String,
        #[arg(long)]
        lib_name: Option<String>,
        #[arg(long)]
        wasm: Option<PathBuf>,
        #[arg(long)]
        descriptor: Option<PathBuf>,
        #[arg(long)]
        scope: String,
        #[arg(long)]
        alias: Option<String>,
        #[arg(long)]
        usher: String,
        #[arg(long, default_value = "./enclave")]
        enclave: String,
        #[arg(long)]
        author: Option<String>,
        #[arg(long)]
        signer: Option<String>,
    },
}

