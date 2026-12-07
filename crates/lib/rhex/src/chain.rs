use std::fs;

use anyhow::{Result, bail};

use crate::Rhex;

impl Rhex {
    pub fn chain_from_disk(path: &String) -> Result<Vec<Rhex>> {
        let mut output = Vec::new();
        let mut next = format!("{}genesis.rhex", path);
        if !fs::exists(&next)? {
            bail!("No such scope on disk");
        }
        while fs::exists(&next)? {
            let file = fs::read(&next)?;
            let rhex: Rhex = cbor2::from_slice(&file)?;
            let hash = hex::encode(rhex.curr.unwrap());
            output.push(rhex.clone());
            next = format!("{}{}.rhex", path, hash);
        }

        Ok(output)
    }

    pub fn chain_to_disk(path: &String, rhex: &Vec<Rhex>) -> Result<()> {
        if !fs::exists(path)? {
            fs::create_dir_all(path)?
        }
        for r in rhex {
            let filename = match r.intent.prev {
                None => format!("{}genesis.rhex", path),
                Some(prev) => format!("{}{}.rhex", path, hex::encode(prev)),
            };
            r.single_disk_put(&filename)?;
        }
        Ok(())
    }
}

impl Rhex {
    /// Deterministic fork tie-breaker comparing the first diverging records
    /// `(a_first, b_first)` by `(context.at, curr)`. Returns `true` if `a_first` wins.
    pub fn branch_wins(a_first: &Rhex, b_first: &Rhex) -> bool {
        let a_at = a_first.context.as_ref().map(|c| c.at).unwrap_or(u64::MAX);
        let b_at = b_first.context.as_ref().map(|c| c.at).unwrap_or(u64::MAX);
        if a_at != b_at {
            return a_at < b_at;
        }
        a_first.curr.unwrap_or([0xff; 32]) < b_first.curr.unwrap_or([0xff; 32])
    }

    /// Canonically packs a losing branch slice into deterministic CBOR bytes
    /// and returns `(bytes, blake3_hash)` so every node produces the exact same `BlobRef`.
    pub fn canonical_branch_bytes(branch: &[Rhex]) -> Result<(Vec<u8>, [u8; 32])> {
        let mut normalized: Vec<Rhex> = branch.to_vec();
        for r in &mut normalized {
            r.sort_sigs();
        }
        let bytes = cbor2::to_canonical_vec(&normalized)?;
        let hash: [u8; 32] = blake3::hash(&bytes).into();
        Ok((bytes, hash))
    }
}
