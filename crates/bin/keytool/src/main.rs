use anyhow::Result;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use clap::{Parser, Subcommand};

pub use key::{Key, enclave::Enclave};

mod generate;
mod import;
mod upgrade;
mod vanity;
mod view;

#[derive(Parser)]
#[command(author, version, about = "Lattice key & enclave management tool", long_about = None)]
struct Cli {
    /// Path to the enclave directory containing .key files
    #[arg(short, long, global = true, default_value = "./keys", visible_alias = "enclave-path")]
    enclave: String,

    /// Passphrase used to derive the 32-byte wrapping key for LKENC1-sealed enclaves
    #[arg(long, global = true)]
    passphrase: Option<String>,

    /// Raw 32-byte wrapping key (64-char hex or base64url) for LKENC1-sealed enclaves
    #[arg(long, global = true)]
    wrapping_key: Option<String>,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Generate a new Falcon-512 keypair (with derived Iroh transport key) in the enclave
    Generate {
        #[arg(short, long)]
        name: Option<String>,
        #[arg(short, long)]
        time: Option<u64>,
        #[arg(long)]
        expires: Option<u64>,
    },
    /// View a key (by SigilID, .key file, or base64url EndpointId), or summarize a directory of .key files
    View {
        /// Optional SigilID, directory path, .key file path, or base64url EndpointId (omit to summarize --enclave)
        target: Option<String>,
        #[arg(long)]
        secret: bool,
        #[arg(long)]
        rust: bool,
        /// Rename legacy hex-named .key files to lowercase <sigil>.key filenames
        #[arg(long)]
        rename: bool,
    },
    /// Search for a key whose SigilID starts with --sigil-prefix and write it to --enclave
    Vanity {
        #[arg(short, long)]
        sigil_prefix: String,
        #[arg(short, long)]
        name: Option<String>,
        #[arg(short, long)]
        time: Option<u64>,
        #[arg(long)]
        expires: Option<u64>,
    },
    /// Legacy key upgrade stub (all keys are Falcon-512 on the new lattice)
    Upgrade {
        /// Path to a .key file, SigilID, or base64url EndpointId in the enclave
        target: String,
    },
    /// Import a Falcon-512 keypair (--secret-key + --public-key)
    Import {
        /// Base64url-encoded Falcon-512 secret key
        #[arg(short, long)]
        secret_key: String,
        /// Base64url-encoded Falcon-512 public key
        #[arg(short, long)]
        public_key: String,
        #[arg(short, long)]
        name: Option<String>,
        #[arg(short, long)]
        time: Option<u64>,
        #[arg(long)]
        expires: Option<u64>,
    },
}

pub fn resolve_wrapping_key(
    passphrase: Option<&str>,
    wrapping_key: Option<&str>,
) -> Result<Option<[u8; 32]>> {
    if let Some(raw) = wrapping_key.map(str::trim).filter(|s| !s.is_empty()) {
        if raw.len() == 64 && raw.chars().all(|c| c.is_ascii_hexdigit()) {
            let bytes = hex::decode(raw)?;
            let arr: [u8; 32] = bytes
                .try_into()
                .map_err(|_| anyhow::anyhow!("Expected 32-byte hex wrapping key"))?;
            return Ok(Some(arr));
        }
        let bytes = URL_SAFE_NO_PAD.decode(raw)?;
        let arr: [u8; 32] = bytes
            .try_into()
            .map_err(|_| anyhow::anyhow!("Expected 32-byte base64url wrapping key"))?;
        return Ok(Some(arr));
    }
    if let Some(pass) = passphrase.filter(|s| !s.is_empty()) {
        return Ok(Some(blake3::derive_key(
            "lattice/enclave/passphrase-wrap/v1",
            pass.as_bytes(),
        )));
    }
    Ok(None)
}

pub fn open_enclave(enclave_path: &str, wrapping_key: Option<[u8; 32]>) -> Enclave {
    let p = enclave_path.to_string();
    match wrapping_key {
        Some(wk) => Enclave::new_sealed(Some(&p), wk),
        None => Enclave::new(Some(&p)),
    }
}

fn main() {
    println!("Lattice Key Tool v{}", env!("CARGO_PKG_VERSION"));
    let cli = Cli::parse();
    let enclave_path = cli.enclave;
    let env_pass = std::env::var("LATTICE_ENCLAVE_PASSPHRASE").ok();
    let env_key = std::env::var("LATTICE_ENCLAVE_KEY").ok();
    let wrapping_key = match resolve_wrapping_key(
        cli.passphrase.as_deref().or(env_pass.as_deref()),
        cli.wrapping_key.as_deref().or(env_key.as_deref()),
    ) {
        Ok(wk) => wk,
        Err(e) => {
            eprintln!("Invalid wrapping key: {e}");
            std::process::exit(1);
        }
    };

    match cli.command {
        Commands::Generate {
            name,
            time,
            expires,
        } => {
            if let Err(e) = generate::generate(name, enclave_path, time, expires, wrapping_key) {
                eprintln!("Key generation failed: {e}");
                std::process::exit(1);
            }
        }
        Commands::View {
            target,
            secret,
            rust,
            rename,
        } => {
            if let Err(e) = view::view(target.as_deref(), &enclave_path, secret, rust, rename) {
                eprintln!("View failed: {e}");
                std::process::exit(1);
            }
        }
        Commands::Vanity {
            sigil_prefix,
            name,
            time,
            expires,
        } => {
            if let Err(e) =
                vanity::vanity(sigil_prefix, name, time, expires, enclave_path, wrapping_key)
            {
                eprintln!("Vanity failed: {e}");
                std::process::exit(1);
            }
        }
        Commands::Upgrade { target } => {
            if let Err(e) = upgrade::upgrade(&target, &enclave_path) {
                eprintln!("Upgrade failed: {e}");
                std::process::exit(1);
            }
        }
        Commands::Import {
            secret_key,
            public_key,
            name,
            time,
            expires,
        } => {
            if let Err(e) = import::import(
                &enclave_path,
                &name,
                &secret_key,
                &public_key,
                &time,
                &expires,
                wrapping_key,
            ) {
                eprintln!("Import failed: {e}");
                std::process::exit(1);
            }
        }
    }
}
