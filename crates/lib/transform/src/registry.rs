use std::{collections::HashMap, fs, path::PathBuf};

use anyhow::Result;
use wasmtime::{Config as WasmConfig, Engine, Module};

use crate::{
    descriptor::{DescriptorAction, TransformDescriptor},
    entry::TransformExecConfig,
    loaded::LoadedTransform,
    package::TransformPackage,
};

pub type Registry = HashMap<[u8; 32], LoadedTransform>;
pub type MountingPoint = HashMap<String, Vec<[u8; 32]>>;
pub type Mountings = HashMap<String, MountingPoint>;
pub type Triggers = HashMap<DescriptorAction, Mountings>;

pub struct TransformRegistry {
    pub engine: Engine,
    pub exec_config: TransformExecConfig,
    pub cache_dir: PathBuf,
    pub registry: Registry,
    pub triggers: Triggers,
}

impl TransformRegistry {
    pub fn new() -> Self {
        Self::with_cache_dir("./trans_cache")
    }

    pub fn with_cache_dir(cache_dir: impl Into<PathBuf>) -> Self {
        let mut wasm_cfg = WasmConfig::new();
        wasm_cfg.consume_fuel(true);
        let engine = Engine::new(&wasm_cfg).expect("valid wasmtime Engine config");
        Self {
            engine,
            exec_config: TransformExecConfig::default(),
            cache_dir: cache_dir.into(),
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

    /// Verifies `blake3(binary) == expected_hash`, caches the `.wasm` module under
    /// `./trans_cache/<hex>.wasm`, compiles it with `wasmtime::Module::from_binary`,
    /// and mounts `descriptor` at `mount`.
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

        let cache_path = self.cache_dir.join(format!("{}.wasm", hex::encode(hash_bytes)));
        if !cache_path.exists() {
            fs::create_dir_all(&self.cache_dir)?;
            fs::write(&cache_path, binary)?;
        }

        let module = Module::from_binary(&self.engine, binary)
            .map_err(|e| anyhow::anyhow!("Failed to compile Wasm transform module: {e:#}"))?;

        self.registry.insert(
            hash_bytes,
            LoadedTransform {
                descriptor: descriptor.clone(),
                module,
            },
        );
        self.mount(&mount.to_string(), descriptor)?;
        Ok(hash_bytes)
    }

    /// Verifies `pkg.descriptor.hash == blake3(pkg.binary)`, caches & compiles the Wasm
    /// module, and mounts it at `mount`.
    pub fn add_transform_from_package(
        &mut self,
        pkg: TransformPackage,
        mount: &str,
    ) -> Result<[u8; 32]> {
        if pkg.binary.is_empty() {
            anyhow::bail!("TransformPackage has no inline binary; resolve target URI first");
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

    /// Executes a single transform with `input` already CBOR-encoded, returning
    /// `(exit_code, optional_output_cbor)`.
    pub fn execute(&self, hash: &[u8; 32], input: &[u8]) -> Result<(i32, Option<Vec<u8>>)> {
        let transform = self
            .registry
            .get(hash)
            .ok_or_else(|| anyhow::anyhow!("Transform not found"))?;
        transform.execute(&self.engine, input, &self.exec_config)
    }

    /// Executes a single transform with `input` already CBOR-encoded, requiring non-empty output.
    pub fn run(&self, hash: &[u8; 32], input: &[u8]) -> Result<Vec<u8>> {
        let (code, output) = self.execute(hash, input)?;
        if code != 0 {
            anyhow::bail!("Transform exited with non-zero code {code}");
        }
        output.ok_or_else(|| anyhow::anyhow!("Transform returned no output"))
    }
}
