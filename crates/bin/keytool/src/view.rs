use std::fs;
use std::path::Path;

use anyhow::Result;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use iroh::PublicKey;
use key::{Key, enclave::Enclave};

fn rename_keys_in_dir(dir_path: &str) -> Result<()> {
    let dir = Path::new(dir_path);
    if !dir.is_dir() {
        anyhow::bail!("Not a directory: {dir_path}");
    }

    let mut renamed = 0usize;
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if !path.is_file() || path.extension().and_then(|e| e.to_str()) != Some("key") {
            continue;
        }
        let raw = fs::read(&path)?;
        let key_obj = Key::from_slice(&raw)?;
        let sigil = key_obj.sigil_bytes();
        let canonical_name = Enclave::sigil_filename(&sigil);
        let canonical_path = dir.join(&canonical_name);

        let cur_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        if cur_name == canonical_name {
            continue;
        }

        if canonical_path.exists() {
            println!(
                "Skipping {cur_name} -> {canonical_name} (target already exists)"
            );
            continue;
        }

        fs::rename(&path, &canonical_path)?;
        println!("Renamed {cur_name} -> {canonical_name}");
        renamed += 1;
    }

    println!("Renamed {renamed} key file(s) in {dir_path}");
    Ok(())
}

fn rename_single_key_file(file_path: &Path) -> Result<String> {
    let raw = fs::read(file_path)?;
    let key_obj = Key::from_slice(&raw)?;
    let canonical_name = Enclave::sigil_filename(&key_obj.sigil_bytes());
    let parent = file_path.parent().unwrap_or_else(|| Path::new("."));
    let canonical_path = parent.join(&canonical_name);
    let cur_name = file_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default();

    if cur_name != canonical_name {
        if canonical_path.exists() {
            println!("Skipping {cur_name} -> {canonical_name} (target already exists)");
            return Ok(file_path.to_string_lossy().into_owned());
        }
        fs::rename(file_path, &canonical_path)?;
        println!("Renamed {cur_name} -> {canonical_name}");
    }
    Ok(canonical_path.to_string_lossy().into_owned())
}

fn print_dir_summary(dir_path: &str) -> Result<()> {
    let mut enclave = Enclave::new(Some(&dir_path.to_string()));
    enclave.populate()?;

    if enclave.sigil_ids.is_empty() {
        println!("No .key files found in {dir_path}");
        return Ok(());
    }

    println!(
        "{:<4} {:<22} {:<16} {:<18} {:<16} {}",
        "#", "SigilID", "Type", "Name", "EndpointId", "Expires"
    );
    println!("{}", "-".repeat(92));

    for (idx, sigil) in enclave.sigil_ids.iter().enumerate() {
        let full = enclave.disk_get_sigil(sigil)?;
        let sigil_str = format!("💠{}", Key::format_sigil_10(sigil).to_lowercase());
        let kind = if full.pq_pk.is_some() {
            "Falcon-512"
        } else {
            "Legacy Ed25519"
        };
        let name = full.name.as_deref().unwrap_or("-");
        let endpoint = full
            .pk
            .map(|pk| {
                let b64 = URL_SAFE_NO_PAD.encode(pk.as_bytes());
                format!("{}..", &b64[..12.min(b64.len())])
            })
            .unwrap_or_else(|| "-".to_string());
        let expires = full
            .expires
            .map(|e| e.to_string())
            .unwrap_or_else(|| "never".to_string());
        println!(
            "{:<4} {:<22} {:<16} {:<18} {:<16} {}",
            idx, sigil_str, kind, name, endpoint, expires
        );
    }
    Ok(())
}

pub fn view(
    target: Option<&str>,
    enclave_path: &str,
    show_secret: bool,
    show_rust: bool,
    rename: bool,
) -> Result<()> {
    let Some(t) = target.map(str::trim).filter(|s| !s.is_empty()) else {
        if rename {
            rename_keys_in_dir(enclave_path)?;
        }
        return print_dir_summary(enclave_path);
    };

    let target_path = Path::new(t);
    if target_path.is_dir() {
        if rename {
            rename_keys_in_dir(t)?;
        }
        return print_dir_summary(t);
    }

    let key_obj = if target_path.is_file() {
        let path_to_read = if rename {
            rename_single_key_file(target_path)?
        } else {
            t.to_string()
        };
        Key::disk_get(&path_to_read)
    } else {
        if rename {
            rename_keys_in_dir(enclave_path)?;
        }
        let mut enclave = Enclave::new(Some(&enclave_path.to_string()));
        enclave.populate()?;
        if let Some(sigil) = Key::parse_sigil_10(t) {
            enclave.disk_get_sigil(&sigil)?
        } else {
            let raw: [u8; 32] = URL_SAFE_NO_PAD
                .decode(t)?
                .try_into()
                .map_err(|_| {
                    anyhow::anyhow!(
                        "Expected a directory, .key file path, SigilID, or 32-byte base64url EndpointId"
                    )
                })?;
            let pk = PublicKey::from_bytes(&raw)?;
            enclave.disk_get(&pk)?
        }
    };

    println!("{}", key_obj.pretty_format(show_secret));
    if show_rust {
        println!("SigilID Bytes: {:?}", key_obj.sigil_bytes());
        if let Some(pk) = key_obj.pk {
            println!("EndpointId Bytes: {:?}", pk.as_bytes());
        }
    }
    Ok(())
}
