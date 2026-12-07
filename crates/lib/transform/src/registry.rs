use std::{collections::HashMap, fs, path::PathBuf};

use anyhow::Result;
use libloading::{Library, Symbol};

use crate::{
    context::{TransformContext, TransformHostBuffers}, descriptor::{DescriptorAction, TransformDescriptor},
    entry::TranformEntry, loaded::LoadedTransform, package::TransformPackage,
};

pub type Registry = HashMap<[u8; 32], LoadedTransform>;
pub type MountingPoint = HashMap<String, Vec<[u8; 32]>>;
pub type Mountings = HashMap<String, MountingPoint>;
pub type Triggers = HashMap<DescriptorAction, Mountings>;

pub struct TransformRegistry {
    pub registry: Registry,
    pub triggers: Triggers,
}

impl TransformRegistry {
    pub fn new() -> Self {
        Self {
            registry: HashMap::new(),
            triggers: HashMap::new(),
        }
    }

    pub fn add_transform(&mut self, name: &String, mount: &String, path: &String) -> Result<()> {
        let full_path = format!("{}{}.trans", path, name);
        let pkg = TransformPackage::disk_get(full_path)?;
        self.add_transform_from_package(pkg, mount)?;
        Ok(())
    }

    /// Verifies `blake3(binary) == expected_hash`, caches the platform native library
    /// (`DLL_EXTENSION`), loads `RHEX_TRANSFORM`, and mounts `descriptor` at `mount`.
    pub fn add_transform_with_binary(
        &mut self,
        descriptor: TransformDescriptor,
        binary: &[u8],
        expected_hash: [u8; 32],
        mount: &str,
    ) -> Result<[u8; 32]> {
        let hash = blake3::hash(binary);
        if hash.as_bytes() != &expected_hash {
            anyhow::bail!("Failed hash verification loading transform!");
        }
        let hash_bytes = *hash.as_bytes();
        if self.registry.contains_key(&hash_bytes) {
            self.mount(&mount.to_string(), descriptor)?;
            return Ok(hash_bytes);
        }

        let ext = std::env::consts::DLL_EXTENSION;
        let cache_path =
            PathBuf::from(format!("./trans_cache/{}.{ext}", hex::encode(hash_bytes)).as_str());
        if !cache_path.exists() {
            fs::create_dir_all("./trans_cache/")?;
            fs::write(&cache_path, binary)?;
        }

        let lib = unsafe { Library::new(&cache_path) }?;
        let symbol: Symbol<*const TranformEntry> = unsafe { lib.get(b"RHEX_TRANSFORM")? };
        let entry_ref: &'static TranformEntry = unsafe { &**symbol };

        self.registry.insert(
            hash_bytes,
            LoadedTransform {
                descriptor: descriptor.clone(),
                entry: entry_ref,
                library: lib,
            },
        );
        self.mount(&mount.to_string(), descriptor)?;
        Ok(hash_bytes)
    }

    /// Verifies `pkg.descriptor.hash == blake3(pkg.binary)`, caches the native library,
    /// loads `RHEX_TRANSFORM`, and mounts it at `mount`.
    pub fn add_transform_from_package(
        &mut self,
        pkg: TransformPackage,
        mount: &str,
    ) -> Result<[u8; 32]> {
        if pkg.binary.is_empty() {
            anyhow::bail!("TransformPackage has no inline binary; resolve platform target URI first");
        }
        let expected = pkg.descriptor.hash;
        self.add_transform_with_binary(pkg.descriptor, &pkg.binary, expected, mount)
    }

    /// Unloads a transform and prunes all of its trigger hooks.
    pub fn remove_transform(&mut self, hash: [u8; 32]) -> bool {
        let removed = self.registry.remove(&hash).is_some();
        for mountings in self.triggers.values_mut() {
            for rt_map in mountings.values_mut() {
                for hashes in rt_map.values_mut() {
                    hashes.retain(|&h| h != hash);
                }
            }
        }
        removed
    }

    pub fn list_descriptors(&self) -> Vec<TransformDescriptor> {
        self.registry
            .values()
            .map(|t| t.descriptor.clone())
            .collect()
    }

    /// Executes a single transform with `input` already CBOR-encoded.
    pub fn run(&self, hash: &[u8; 32], input: &[u8]) -> Result<Vec<u8>> {
        let transform = self
            .registry
            .get(hash)
            .ok_or_else(|| anyhow::anyhow!("Transform not found"))?;
        let entry = transform.entry;
        let mut host = TransformHostBuffers::default();
        let mut ctx = TransformContext::with_host(input, &mut host);
        let _result = (entry.entry)(&mut ctx);
        host.output
            .ok_or_else(|| anyhow::anyhow!("Transform returned no output"))
    }
}
