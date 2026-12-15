use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(author, version, about, long_about = None)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Subcommand)]
pub enum Commands {
    Build {
        #[arg(long)]
        prev: Option<String>,
        #[arg(long)]
        scope: String,
        #[arg(long)]
        author: String,
        #[arg(long)]
        usher: String,
        #[arg(long)]
        schema: Option<String>,
        #[arg(long)]
        rt: String,
        #[arg(long)]
        data: Option<String>,
        /// JSON file path or inline JSON string encoded via `WebCodecRegistry`
        #[arg(long)]
        json: Option<String>,
        #[arg(long)]
        get_head: bool,
        #[arg(long)]
        enclave: Option<String>,
        output: String,
    },
    Finalize {
        #[arg(short, long)]
        input: String,
        #[arg(short, long)]
        output: String,
        #[arg(short, long)]
        use_curr: bool,
    },
    View {
        #[arg(short, long)]
        input: String,
        /// Expand full Base64 hashes, keys, signatures, and payloads
        #[arg(long, default_value_t = false)]
        full: bool,
    },
    Submit {
        #[arg(long)]
        rhex: String,
        #[arg(short, long)]
        address: Option<String>,
        /// Step(s) to run: `author`, `usher`, `quorum`, `observer`, `submit`,
        /// comma-separated (e.g. `author,usher,quorum,submit`), or `all` (default).
        #[arg(short, long)]
        request: Option<String>,
        /// Optional base64url delegation token for `author` signing.
        #[arg(short, long)]
        token: Option<String>,
        /// Optional local Enclave path for signing `Author` locally without RPC.
        #[arg(short, long)]
        enclave: Option<String>,
    },
    /// Hands-on swarm inspection, encrypted invites, join claims, and peer approval.
    Swarm {
        #[command(subcommand)]
        action: SwarmCommands,
    },
}

#[derive(Subcommand)]
pub enum SwarmCommands {
    /// List peers known to an usher (`request:swarm_nodes`).
    Nodes {
        #[arg(short, long)]
        address: String,
        #[arg(short, long)]
        enclave: Option<String>,
    },
    /// Approve a pending peer (`request:swarm_approve`).
    Approve {
        #[arg(short, long)]
        address: String,
        #[arg(long)]
        node: String,
        #[arg(short, long)]
        enclave: Option<String>,
    },
    /// Inspect records in a swarm scope.
    Inspect {
        #[arg(long, default_value = "swarm")]
        scope: String,
        #[arg(short, long)]
        address: String,
        #[arg(short, long)]
        enclave: Option<String>,
    },
    /// Publish an encrypted one-time invite `record:data` to a scope (with optional `@alias`).
    Invite {
        #[arg(long, default_value = "swarm")]
        scope: String,
        #[arg(short, long)]
        address: String,
        #[arg(long)]
        alias: Option<String>,
        #[arg(long, default_value_t = 600)]
        ttl: u64,
        #[arg(long, default_value = "usher")]
        role: String,
        #[arg(long)]
        linked: Option<String>,
        #[arg(short, long)]
        enclave: Option<String>,
    },
    /// Fetch & decrypt an invite R⬢ at `lattice://[<sigil>:]<scope>/<id>` and submit a signed join claim.
    Join {
        uri: String,
        #[arg(long)]
        usher: Option<String>,
        #[arg(long)]
        key: Option<String>,
        #[arg(long)]
        key_file: Option<String>,
        #[arg(short, long)]
        enclave: Option<String>,
        #[arg(long, default_value = "disk", value_parser = ["disk", "ram"])]
        medium: String,
        #[arg(long, default_value_t = 10.0)]
        percent: f32,
    },
}
