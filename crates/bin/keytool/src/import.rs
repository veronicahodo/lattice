use anyhow::{Result, bail};
use base64::engine::{
    Engine as _,
    general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use iroh::SecretKey;

fn decode_b64_flexible(input: &str) -> Result<Vec<u8>> {
    let trimmed = input.trim();
    URL_SAFE_NO_PAD
        .decode(trimmed)
        .or_else(|_| STANDARD.decode(trimmed))
        .map_err(|e| anyhow::anyhow!("Invalid base64 key material: {e}"))
}

pub fn import(
    enclave_path: &String,
    name: &Option<String>,
    secret_input: &String,
    public_input: Option<&str>,
    time: &Option<u64>,
    expires: &Option<u64>,
) -> Result<()> {
    let mut enclave = key::enclave::Enclave::new(Some(enclave_path));
    let _ = enclave.populate();

    let sk_bytes = decode_b64_flexible(secret_input)?;

    let key = if let Some(pk_str) = public_input {
        let pk_bytes = decode_b64_flexible(pk_str)?;
        enclave.import_falcon(pk_bytes, sk_bytes, name.clone(), *time, *expires)?
    } else if sk_bytes.len() == 32 {
        let secret_key: [u8; 32] = sk_bytes
            .try_into()
            .map_err(|_| anyhow::anyhow!("Expected 32-byte Ed25519 secret key"))?;
        enclave.import(&SecretKey::from_bytes(&secret_key), name, time, expires)?
    } else {
        bail!(
            "Got {}-byte secret key without --public-key; pass --public-key <base64url> to import a Falcon-512 keypair, or a 32-byte Ed25519 secret key",
            sk_bytes.len()
        );
    };

    println!(
        "Imported key 💠{} -> {}",
        key.to_sigid_id().to_lowercase(),
        key::enclave::Enclave::sigil_filename(&key.sigil_bytes())
    );
    println!("{}", key.pretty_format(true));
    Ok(())
}
