use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

use iroh::PublicKey;
use key::{Key, enclave::Enclave};

static ENDPOINT_SIGILS: OnceLock<RwLock<HashMap<[u8; 32], [u8; 10]>>> = OnceLock::new();

fn endpoint_sigils() -> &'static RwLock<HashMap<[u8; 32], [u8; 10]>> {
    ENDPOINT_SIGILS.get_or_init(|| RwLock::new(HashMap::new()))
}

pub fn register_endpoint_sigil(pk: &PublicKey, sigil: [u8; 10]) {
    if let Ok(mut map) = endpoint_sigils().write() {
        map.insert(*pk.as_bytes(), sigil);
    }
}

pub fn register_enclave_sigils(enclave: &Enclave) {
    if let Ok(mut map) = endpoint_sigils().write() {
        for (sigil, pk) in &enclave.sigils {
            map.insert(*pk.as_bytes(), *sigil);
        }
    }
}

static LOG_SOURCE: OnceLock<String> = OnceLock::new();

/// Sets the process-wide component label (e.g. `"usher-iroh"` or `"lgateway"`)
/// for unified console output across binaries.
pub fn set_source(source: impl Into<String>) {
    let _ = LOG_SOURCE.set(source.into());
}

fn source_prefix() -> String {
    match LOG_SOURCE.get() {
        Some(src) if !src.is_empty() => format!("[{:<10}] ", src),
        _ => String::new(),
    }
}

pub fn short_hash(hash: &[u8; 32]) -> String {
    hex::encode(&hash[..4])
}

pub fn short_opt_hash(hash: Option<[u8; 32]>) -> String {
    match hash {
        Some(h) => short_hash(&h),
        None => "none".to_string(),
    }
}

pub fn short_key(pk: &PublicKey) -> String {
    if let Ok(map) = endpoint_sigils().read()
        && let Some(sigil) = map.get(pk.as_bytes())
    {
        return format!("💠{}", Key::format_sigil_10(sigil).to_lowercase());
    }
    format!("ep:{}", Key::sigil_id(pk.as_bytes()))
}

pub fn scope_label(scope: &str) -> &str {
    if scope.is_empty() { "-root-" } else { scope }
}

pub fn info(tag: &str, msg: impl AsRef<str>) {
    println!("[INFO ] {}{:<7} | {}", source_prefix(), tag, msg.as_ref());
}

pub fn ok(tag: &str, msg: impl AsRef<str>) {
    println!("[OK   ] {}{:<7} | {}", source_prefix(), tag, msg.as_ref());
}

pub fn warn(tag: &str, msg: impl AsRef<str>) {
    eprintln!("[WARN ] {}{:<7} | {}", source_prefix(), tag, msg.as_ref());
}

pub fn err(tag: &str, msg: impl AsRef<str>) {
    eprintln!("[ERR  ] {}{:<7} | {}", source_prefix(), tag, msg.as_ref());
}

pub fn debug(verbose: bool, tag: &str, msg: impl AsRef<str>) {
    if verbose {
        println!("[DEBUG] {}{:<7} | {}", source_prefix(), tag, msg.as_ref());
    }
}
