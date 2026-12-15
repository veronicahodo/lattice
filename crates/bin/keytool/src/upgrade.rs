use anyhow::Result;

/// Legacy Ed25519 -> Falcon-512 upgrade is stubbed out because the new lattice
/// instances exclusively with Falcon-512 keys.
pub fn upgrade(_target: &str, _enclave_path: &str) -> Result<()> {
    println!("All keys on this lattice are generated as Falcon-512; nothing to upgrade.");
    Ok(())
}
