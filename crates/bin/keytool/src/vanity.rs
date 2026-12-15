use std::io::{self, Write};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use anyhow::{Result, bail};

pub fn vanity(
    sigil_prefix: String,
    name: Option<String>,
    time: Option<u64>,
    expires: Option<u64>,
    enclave_dir: String,
    wrapping_key: Option<[u8; 32]>,
) -> Result<()> {
    let clean_prefix: String = sigil_prefix
        .trim()
        .trim_start_matches('💠')
        .replace('-', "")
        .to_ascii_uppercase();

    if clean_prefix.is_empty() {
        bail!("Vanity prefix cannot be empty");
    }
    if clean_prefix.len() > 16 {
        bail!("SigilID is only 16 Crockford base32 characters long");
    }
    // Pad to 16 chars so base32::decode validates every character against Crockford Base32.
    let padded_check = format!("{clean_prefix:0<16}");
    if base32::decode(base32::Alphabet::Crockford, &padded_check).is_none() {
        bail!(
            "Invalid Crockford base32 prefix '{}' (I, L, O, U are excluded; use 1 for I/L and 0 for O)",
            sigil_prefix
        );
    }

    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);

    println!(
        "Searching for Falcon-512 SigilID starting with '{}' across {} threads...",
        clean_prefix, threads
    );
    let _ = io::stdout().flush();

    let found = AtomicBool::new(false);
    let attempts = AtomicU64::new(0);
    let started = Instant::now();
    let (tx, rx) = mpsc::channel::<(Vec<u8>, Vec<u8>)>();

    let winner = std::thread::scope(|s| {
        for _ in 0..threads {
            let tx = tx.clone();
            let prefix = &clean_prefix;
            let found_ref = &found;
            let attempts_ref = &attempts;
            s.spawn(move || {
                let mut local_count: u64 = 0;
                while !found_ref.load(Ordering::Relaxed) {
                    let (pq_pk, pq_sk) = key::Key::generate_falcon_raw();
                    let raw_sigil = key::Key::crockford_sigil_10_raw(&pq_pk);
                    local_count += 1;
                    if local_count & 63 == 0 {
                        attempts_ref.fetch_add(64, Ordering::Relaxed);
                    }
                    if raw_sigil.starts_with(prefix.as_str()) {
                        if !found_ref.swap(true, Ordering::AcqRel) {
                            attempts_ref.fetch_add(local_count & 63, Ordering::Relaxed);
                            let _ = tx.send((pq_pk, pq_sk));
                        }
                        return;
                    }
                }
            });
        }
        drop(tx);

        loop {
            match rx.recv_timeout(Duration::from_secs(2)) {
                Ok(pair) => break Some(pair),
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    let total = attempts.load(Ordering::Relaxed);
                    let elapsed = started.elapsed().as_secs_f64();
                    let rate = if elapsed > 0.0 {
                        total as f64 / elapsed
                    } else {
                        0.0
                    };
                    println!(
                        "Progress: {} keys checked ({:.1}s, {:.0} keys/s)...",
                        total, elapsed, rate
                    );
                    let _ = io::stdout().flush();
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break None,
            }
        }
    });

    if let Some((pq_pk, pq_sk)) = winner {
        let total = attempts.load(Ordering::Relaxed);
        let elapsed = started.elapsed().as_secs_f64();
        let rate = if elapsed > 0.0 {
            total as f64 / elapsed
        } else {
            0.0
        };
        let key = key::Key::from_falcon_raw(pq_pk, pq_sk, name, time, expires);
        let sigil_id = key.to_sigid_id();
        println!(
            "Found Sigil ID: 💠{} after {} attempts in {:.1}s ({:.0} keys/s)",
            sigil_id, total, elapsed, rate
        );
        let enclave = crate::open_enclave(&enclave_dir, wrapping_key);
        enclave.disk_put_key(&key)?;
        println!(
            "Wrote key to {}/{}",
            enclave_dir,
            key::enclave::Enclave::sigil_filename(&key.sigil_bytes())
        );
    }

    Ok(())
}
