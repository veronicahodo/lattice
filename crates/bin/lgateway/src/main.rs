//! LGateway binary entry point wrapping `lgateway::start_gateway`.

use anyhow::Result;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use iroh::PublicKey;
use key::{Key, enclave::Enclave};
use lattice::util::log;
use lgateway::{LGatewayConfig, build_state_from_enclave_with_limits, start_gateway};

fn print_help() {
    println!(
        "lgateway {} - Lattice Web-Facing Console\n\n         USAGE:\n    lgateway [OPTIONS] [CONFIG_PATH]\n\n         ARGS:\n    [CONFIG_PATH]    Path to JSON config file (default: ./lgateway.json)\n\n         OPTIONS:\n    -c, --config <PATH>    Path to JSON config file\n             -h, --help             Print help\n             -V, --version          Print version",
        env!("CARGO_PKG_VERSION")
    );
}

fn parse_config_path() -> Result<Option<String>> {
    let mut args = std::env::args().skip(1);
    let mut cfg_path: Option<String> = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                print_help();
                return Ok(None);
            }
            "-V" | "--version" => {
                println!("lgateway {}", env!("CARGO_PKG_VERSION"));
                return Ok(None);
            }
            "-c" | "--config" => {
                let val = args
                    .next()
                    .ok_or_else(|| anyhow::anyhow!("Missing value for {arg}"))?;
                cfg_path = Some(val);
            }
            s if s.starts_with('-') => {
                anyhow::bail!("Unknown option '{s}'. Run `lgateway --help` for usage.");
            }
            pos => {
                cfg_path = Some(pos.to_string());
            }
        }
    }
    Ok(Some(cfg_path.unwrap_or_else(|| "./lgateway.json".to_string())))
}

fn resolve_key(raw: &str, enclave: &Enclave) -> Result<PublicKey> {
    let trimmed = raw.trim();
    if let Some(sigil) = Key::parse_sigil_10(trimmed) {
        return enclave.sigils.get(&sigil).copied().ok_or_else(|| {
            anyhow::anyhow!(
                "SigilID 💠{} not found (or has no derived EndpointId) in Enclave",
                Key::format_sigil_10(&sigil).to_lowercase()
            )
        });
    }
    let bytes: [u8; 32] = URL_SAFE_NO_PAD
        .decode(trimmed)?
        .try_into()
        .map_err(|_| anyhow::anyhow!("Key must be a SigilID or 32-byte base64url EndpointId"))?;
    Ok(PublicKey::from_bytes(&bytes)?)
}

#[tokio::main]
async fn main() -> Result<()> {
    let Some(cfg_path) = parse_config_path()? else {
        return Ok(());
    };

    log::set_source("lgateway");
    log::info("boot", "LGateway Web-Facing Console");

    let cfg = LGatewayConfig::load_or_default(&cfg_path)?;

    let mut enclave = Enclave::new(Some(&cfg.enclave));
    enclave.populate()?;
    log::info(
        "enclave",
        format!(
            "loaded {} key(s) from {}",
            enclave.sigil_ids.len(),
            cfg.enclave
        ),
    );

    let default_usher = match cfg.usher.as_deref().filter(|s| !s.trim().is_empty()) {
        Some(raw) => resolve_key(raw, &enclave)?,
        None => {
            let first_sigil = enclave.sigil_ids.first().copied().ok_or_else(|| {
                anyhow::anyhow!("Enclave has no keys and config.usher is unset")
            })?;
            *enclave.sigils.get(&first_sigil).ok_or_else(|| {
                anyhow::anyhow!("First Enclave key has no derived Iroh EndpointId")
            })?
        }
    };
    log::debug(
        cfg.verbose,
        "usher",
        format!("default target {}", log::short_key(&default_usher)),
    );

    let observer_peers: Vec<PublicKey> = cfg
        .observers
        .iter()
        .filter(|s| !s.trim().is_empty())
        .filter_map(|s| resolve_key(s, &enclave).ok())
        .collect();

    let state = build_state_from_enclave_with_limits(
        enclave,
        default_usher,
        observer_peers,
        cfg.verbose,
        cfg.limits,
    )
    .await?;
    start_gateway(&cfg.bind_addr, state).await
}
