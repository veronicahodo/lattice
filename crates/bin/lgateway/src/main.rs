//! LGateway binary entry point wrapping `lgateway::start_gateway`.

use anyhow::Result;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use iroh::PublicKey;
use key::{Key, enclave::Enclave};
use lgateway::{build_state_from_enclave, start_gateway};
use lattice::util::log;

#[tokio::main]
async fn main() -> Result<()> {
    log::set_source("lgateway");
    log::info("boot", "LGateway Web-Facing Console");

    let bind_addr = std::env::var("LGATEWAY_ADDR").unwrap_or_else(|_| "127.0.0.1:1978".to_string());
    let enclave_path =
        std::env::var("LGATEWAY_ENCLAVE").unwrap_or_else(|_| "./enclave".to_string());
    let verbose = std::env::var("LGATEWAY_VERBOSE")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false);

    let mut enclave = Enclave::new(Some(&enclave_path));
    enclave.populate()?;
    log::info(
        "enclave",
        format!(
            "loaded {} key(s) from {enclave_path}",
            enclave.sigil_ids.len()
        ),
    );

    // Default Usher EndpointId (accepts SigilID from Enclave OR 32-byte base64url EndpointId)
    let default_usher = match std::env::var("LGATEWAY_USHER") {
        Ok(val) if !val.trim().is_empty() => {
            let trimmed = val.trim();
            if let Some(sigil) = Key::parse_sigil_10(trimmed) {
                *enclave.sigils.get(&sigil).ok_or_else(|| {
                    anyhow::anyhow!(
                        "LGATEWAY_USHER SigilID 💠{} not found (or has no derived EndpointId) in Enclave",
                        Key::format_sigil_10(&sigil).to_lowercase()
                    )
                })?
            } else {
                let bytes: [u8; 32] = URL_SAFE_NO_PAD
                    .decode(trimmed)?
                    .try_into()
                    .map_err(|_| anyhow::anyhow!("LGATEWAY_USHER must be a SigilID or 32-byte base64url EndpointId"))?;
                PublicKey::from_bytes(&bytes)?
            }
        }
        _ => {
            let first_sigil = enclave.sigil_ids.first().copied().ok_or_else(|| {
                anyhow::anyhow!("Enclave has no keys and LGATEWAY_USHER is unset")
            })?;
            *enclave.sigils.get(&first_sigil).ok_or_else(|| {
                anyhow::anyhow!("First Enclave key has no derived Iroh EndpointId")
            })?
        }
    };
    log::debug(
        verbose,
        "usher",
        format!("default target {}", log::short_key(&default_usher)),
    );

    let observer_peers: Vec<PublicKey> = std::env::var("LGATEWAY_OBSERVERS")
        .ok()
        .map(|raw| {
            raw.split(',')
                .filter_map(|tok| {
                    let t = tok.trim();
                    if t.is_empty() {
                        return None;
                    }
                    if let Some(sigil) = Key::parse_sigil_10(t) {
                        return enclave.sigils.get(&sigil).copied();
                    }
                    let bytes: [u8; 32] = URL_SAFE_NO_PAD.decode(t).ok()?.try_into().ok()?;
                    PublicKey::from_bytes(&bytes).ok()
                })
                .collect()
        })
        .unwrap_or_default();

    let state = build_state_from_enclave(enclave, default_usher, observer_peers, verbose).await?;
    start_gateway(&bind_addr, state).await
}
