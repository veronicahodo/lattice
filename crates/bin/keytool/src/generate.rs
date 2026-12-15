use anyhow::Result;

pub fn generate(
    name: Option<String>,
    output: String,
    time: Option<u64>,
    expires: Option<u64>,
    wrapping_key: Option<[u8; 32]>,
) -> Result<()> {
    println!("Generating key...");
    let mut enclave = crate::open_enclave(&output, wrapping_key);
    let key = enclave.generate(name, time, expires)?;
    println!("{}", key.pretty_format(true));
    Ok(())
}
