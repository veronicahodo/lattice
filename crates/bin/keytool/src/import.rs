use anyhow::Result;
use base64::engine::{
    Engine as _,
    general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};

fn decode_b64_flexible(input: &str) -> Result<Vec<u8>> {
    let trimmed = input.trim();
    URL_SAFE_NO_PAD
        .decode(trimmed)
        .or_else(|_| STANDARD.decode(trimmed))
        .map_err(|e| anyhow::anyhow!("Invalid base64 key material: {e}"))
}

pub fn import(
    enclave_path: &str,
    name: &Option<String>,
    secret_input: &str,
    public_input: &str,
    time: &Option<u64>,
    expires: &Option<u64>,
    wrapping_key: Option<[u8; 32]>,
) -> Result<()> {
    let mut enclave = crate::open_enclave(enclave_path, wrapping_key);
    let _ = enclave.populate();

    let sk_bytes = decode_b64_flexible(secret_input)?;
    let pk_bytes = decode_b64_flexible(public_input)?;
    let key = enclave.import_falcon(pk_bytes, sk_bytes, name.clone(), *time, *expires)?;

    println!(
        "Imported key 💠{} -> {}",
        key.to_sigid_id().to_lowercase(),
        key::enclave::Enclave::sigil_filename(&key.sigil_bytes())
    );
    println!("{}", key.pretty_format(true));
    Ok(())
}
