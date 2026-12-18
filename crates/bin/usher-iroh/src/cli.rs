use clap::{Parser, Subcommand};

use crate::config::UsherIrohConfig;

#[derive(Parser)]
pub struct Cli {
    #[arg(short, long, global = true)]
    pub verbose: bool,

    #[arg(
        short,
        long,
        global = true,
        value_name = "PATH"
    )]
    pub enclave: Option<String>,

    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Subcommand)]
pub enum Commands {
    Listen {
        #[arg(short, long, default_value = UsherIrohConfig::DEFAULT_CONFIG)]
        config: String,

        #[arg(long, short)]
        bind: Option<String>,

        #[arg(long, short)]
        port: Option<u16>,

        #[arg(long, short)]
        root: Option<String>,

        #[arg(long, short)]
        i_am: Option<String>,

        #[arg(long, short)]
        scopes: Option<String>,

        #[arg(long, short)]
        usher_map: Option<String>,

        #[arg(long)]
        trans_registry: Option<String>,

        #[arg(long)]
        trans_store: Option<String>,

        #[arg(long)]
        bootstrap: Option<String>,

        #[arg(long)]
        bootstrap_scope: Option<String>,

        #[arg(long)]
        bootstrap_usher: Option<String>,

        #[arg(long)]
        sync_scope: Option<String>,

        /// Swarm membership scope (name or `lattice://scope.here`, default: `swarm`)
        #[arg(long)]
        swarm_scope: Option<String>,

        #[arg(long)]
        join: Option<String>,

        /// UNSAFE (loopback dev only): automatically approve incoming swarm join requests
        #[arg(long = "unsafe-dev-auto-approve")]
        auto_approve: bool,

        #[arg(long, value_parser = ["disk", "ram"])]
        share_medium: Option<String>,

        #[arg(long)]
        share_bytes: Option<u64>,

        #[arg(long)]
        share_percent: Option<f32>,

        #[arg(long)]
        rebuild: bool,

        #[arg(long, short)]
        observer: bool,

        /// Enable loading and executing native transforms (disabled by default on lightweight/non-actor nodes)
        #[arg(long)]
        enable_transforms: bool,

        /// Allow loading unsigned or untrusted transforms (with warning)
        #[arg(long)]
        allow_unverified_transforms: bool,
    },
    Submit {
        #[arg(short, long)]
        chatter: String,
    },
    /// Initialize a new standalone Lattice node (`""` + `swarm` scopes + `config.json`).
    Init {
        #[arg(long, default_value = "./lattice")]
        dir: String,
        #[arg(long, default_value = "node1")]
        name: String,
        /// Optional pre-generated `.key` file to import instead of generating a new key.
        #[arg(long)]
        key_file: Option<String>,
    },
    /// Mint a one-time encrypted invite R⬢ and print its `lattice://<sigil>:<scope>/<id>` URI.
    Invite {
        #[arg(short, long, default_value = UsherIrohConfig::DEFAULT_CONFIG)]
        config: String,
        #[arg(long, default_value = "swarm")]
        scope: String,
        #[arg(long)]
        alias: Option<String>,
        #[arg(long, default_value_t = 600)]
        ttl: u64,
        #[arg(long, default_value = "usher")]
        role: String,
        #[arg(long)]
        linked: Option<String>,
    },
    /// Join an existing swarm from `lattice://[<sigil>:]<scope>/<id>` (skips challenge if key is already enrolled).
    Join {
        uri: String,
        #[arg(long)]
        usher: Option<String>,
        #[arg(long)]
        key: Option<String>,
        /// Optional pre-generated `.key` file to import instead of generating a new key.
        #[arg(long)]
        key_file: Option<String>,
        #[arg(long, default_value = "./lattice")]
        dir: String,
        #[arg(long, default_value = "disk", value_parser = ["disk", "ram"])]
        medium: String,
        #[arg(long, default_value_t = 10.0)]
        percent: f32,
    },
    /// Export active root ("") actor and mirror EndpointIds as a JSON array.
    ExportBootstrap {
        #[arg(short, long, default_value = UsherIrohConfig::DEFAULT_CONFIG)]
        config: String,
        /// Output JSON file path (prints to stdout if omitted).
        #[arg(short, long)]
        output: Option<String>,
    },
}
