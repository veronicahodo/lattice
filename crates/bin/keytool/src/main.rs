use clap::{Parser, Subcommand};

pub use key::Key;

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
    /// Attach a Falcon-512 keypair to an existing Ed25519 .key file and migrate to <sigil>.key
    Upgrade {
        /// Path to a .key file, SigilID, or base64url EndpointId in the enclave
        target: String,
    },
    /// Import a Falcon-512 keypair (--secret-key + --public-key) or legacy 32-byte Ed25519 secret key
    Import {
        /// Base64url-encoded secret key (Falcon-512 SK with --public-key, or legacy 32-byte Ed25519 SK)
        #[arg(short, long)]
        secret_key: String,
        /// Base64url-encoded Falcon-512 public key (required when importing a Falcon-512 keypair)
        #[arg(short, long)]
        public_key: Option<String>,
        #[arg(short, long)]
        name: Option<String>,
        #[arg(short, long)]
        time: Option<u64>,
        #[arg(long)]
        expires: Option<u64>,
    },
}

fn main() {
    println!("Lattice Key Tool v{}", env!("CARGO_PKG_VERSION"));
    let cli = Cli::parse();
    let enclave_path = cli.enclave;
    match cli.command {
        Commands::Generate {
            name,
            time,
            expires,
        } => {
            if let Err(e) = generate::generate(name, enclave_path, time, expires) {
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
            if let Err(e) = vanity::vanity(sigil_prefix, name, time, expires, enclave_path) {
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
                public_key.as_deref(),
                &time,
                &expires,
            ) {
                eprintln!("Import failed: {e}");
                std::process::exit(1);
            }
        }
    }
}
