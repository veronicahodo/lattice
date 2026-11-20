//! LGateway binary entry point wired to `key::enclave::Enclave` and `iroh::PublicKey`.

mod gateway;

use std::sync::Arc;

use anyhow::Result;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use iroh::PublicKey;
use key::enclave::Enclave;
use rhex::web::WebCodecRegistry;
use tokio::{net::TcpListener, sync::RwLock};

use gateway::{GatewayState, lgateway_router};

#[tokio::main]
async fn main() -> Result<()> {
    let bind_addr = std::env::var("LGATEWAY_ADDR").unwrap_or_else(|_| "127.0.0.1:1978".to_string());
    let enclave_path =
        std::env::var("LGATEWAY_ENCLAVE").unwrap_or_else(|_| "./enclave".to_string());

    let mut enclave = Enclave::new(Some(&enclave_path));
    enclave.populate()?;
    println!("Loaded {} key(s) from Enclave", enclave.keys.len());

    // Default Usher PublicKey (override via LGATEWAY_USHER or per-request `as_key`)
    let default_usher = match std::env::var("LGATEWAY_USHER") {
        Ok(b64) => {
            let bytes: [u8; 32] = URL_SAFE_NO_PAD
                .decode(b64.trim())?
                .try_into()
                .map_err(|_| anyhow::anyhow!("LGATEWAY_USHER must decode to 32 bytes"))?;
            PublicKey::from_bytes(&bytes)?
        }
        Err(_) => {
            let first_key = enclave.keys.first().copied().ok_or_else(|| {
                anyhow::anyhow!("Enclave has no keys and LGATEWAY_USHER is unset")
            })?;
            PublicKey::from_bytes(&first_key)?
        }
    };

    let state = GatewayState {
        enclave: Arc::new(RwLock::new(enclave)),
        default_usher,
        codecs: WebCodecRegistry::with_builtins(),
        protocol_version: 0,
    };

    let listener = TcpListener::bind(&bind_addr).await?;
    println!("LGateway listening on http://{bind_addr}");
    axum::serve(listener, lgateway_router(state)).await?;
    Ok(())
}
