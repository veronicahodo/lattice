use std::path::Path;

use anyhow::Result;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use iroh::PublicKey;
use key::{Key, enclave::Enclave};

pub fn upgrade(target: &str, enclave_path: &str) -> Result<()> {
    let mut enclave = Enclave::new(Some(&enclave_path.to_string()));
    let _ = enclave.populate();

    let (old_path, mut key_obj) = if Path::new(target).is_file() {
        (target.to_string(), Key::disk_get(&target.to_string()))
    } else if let Some(sigil) = Key::parse_sigil_10(target) {
        let k = enclave.disk_get_sigil(&sigil)?;
        let sigil_p = Path::new(enclave_path).join(Enclave::sigil_filename(&sigil));
        let p = if sigil_p.is_file() {
            sigil_p.to_string_lossy().into_owned()
        } else if let Some(pk) = k.pk {
            format!("{}/{}.key", enclave_path, hex::encode(pk.as_bytes()))
        } else {
            sigil_p.to_string_lossy().into_owned()
        };
        (p, k)
    } else {
        let raw: [u8; 32] = URL_SAFE_NO_PAD
            .decode(target.trim())?
            .try_into()
            .map_err(|_| {
                anyhow::anyhow!(
                    "Expected a .key file path, SigilID, or 32-byte base64url EndpointId"
                )
            })?;
        let pk = PublicKey::from_bytes(&raw)?;
        let k = enclave.disk_get(&pk)?;
        let p = format!("{}/{}.key", enclave_path, hex::encode(pk.as_bytes()));
        (p, k)
    };

    let _upgraded = key_obj.ensure_falcon512();
    let new_path = format!(
        "{}/{}",
        enclave_path,
        Enclave::sigil_filename(&key_obj.sigil_bytes())
    );
    let data = key_obj.to_vec()?;
    std::fs::write(&new_path, data)?;
    if old_path != new_path && Path::new(&old_path).exists() {
        let _ = std::fs::remove_file(&old_path);
    }
    println!("{}", key_obj.pretty_format(false));
    Ok(())
}
