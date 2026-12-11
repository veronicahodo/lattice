use anyhow::{Result, bail};
use wasmtime::{Engine, Instance, Module, Store, StoreLimits, StoreLimitsBuilder};

use crate::{
    descriptor::TransformDescriptor,
    entry::{MAX_TRANSFORM_INPUT_BYTES, MAX_TRANSFORM_OUTPUT_BYTES, TransformExecConfig},
};

pub struct LoadedTransform {
    pub descriptor: TransformDescriptor,
    pub module: Module,
}

impl LoadedTransform {
    /// Executes the compiled Wasm transform inside a fresh `wasmtime::Store` with:
    /// - Zero host imports (no WASI, no filesystem, no network, no clock/env)
    /// - Deterministic instruction fuel cap (`exec_cfg.fuel_limit`)
    /// - Linear memory cap (`exec_cfg.max_memory_bytes`)
    ///
    /// Guest ABI:
    /// - `memory`: exported linear memory
    /// - `rhex_alloc(len: u32) -> u32`: allocates `len` bytes in guest memory
    /// - `rhex_transform(ptr: u32, len: u32) -> u64`: returns `(exit_code << 32) | out_ptr`,
    ///   where `out_ptr` (if non-zero) points to `[u32_le len][cbor bytes]`.
    pub fn execute(
        &self,
        engine: &Engine,
        input_cbor: &[u8],
        exec_cfg: &TransformExecConfig,
    ) -> Result<(i32, Option<Vec<u8>>)> {
        if input_cbor.len() > MAX_TRANSFORM_INPUT_BYTES {
            bail!(
                "Transform input ({} B) exceeds MAX_TRANSFORM_INPUT_BYTES ({} B)",
                input_cbor.len(),
                MAX_TRANSFORM_INPUT_BYTES
            );
        }

        let limits: StoreLimits = StoreLimitsBuilder::new()
            .memory_size(exec_cfg.max_memory_bytes)
            .instances(1)
            .tables(4)
            .memories(1)
            .build();
        let mut store = Store::new(engine, limits);
        store.limiter(|lim| lim);
        store
            .set_fuel(exec_cfg.fuel_limit)
            .map_err(|e| anyhow::anyhow!("Failed to set Wasmtime fuel limit: {e:#}"))?;

        let instance = Instance::new(&mut store, &self.module, &[]).map_err(|e| {
            anyhow::anyhow!("Failed to instantiate Wasm transform (must have zero host imports): {e:#}")
        })?;

        let memory = instance
            .get_memory(&mut store, "memory")
            .ok_or_else(|| anyhow::anyhow!("Wasm transform missing exported 'memory'"))?;

        let alloc = instance
            .get_typed_func::<u32, u32>(&mut store, "rhex_alloc")
            .map_err(|e| anyhow::anyhow!("Wasm transform missing exported 'rhex_alloc(u32) -> u32': {e:#}"))?;

        let entry = instance
            .get_typed_func::<(u32, u32), u64>(&mut store, "rhex_transform")
            .map_err(|e| {
                anyhow::anyhow!("Wasm transform missing exported 'rhex_transform(u32, u32) -> u64': {e:#}")
            })?;

        let in_len = input_cbor.len() as u32;
        let in_ptr = if in_len > 0 {
            let ptr = alloc
                .call(&mut store, in_len)
                .map_err(|e| anyhow::anyhow!("Wasm rhex_alloc trapped: {e:#}"))?;
            if ptr == 0 {
                bail!("Wasm rhex_alloc returned null pointer");
            }
            memory
                .write(&mut store, ptr as usize, input_cbor)
                .map_err(|e| anyhow::anyhow!("Failed to write input CBOR into Wasm linear memory: {e}"))?;
            ptr
        } else {
            0
        };

        let packed = entry
            .call(&mut store, (in_ptr, in_len))
            .map_err(|e| anyhow::anyhow!("Wasm rhex_transform trapped or exhausted fuel/memory: {e:#}"))?;

        let exit_code = ((packed >> 32) as u32) as i32;
        let out_ptr = (packed & 0xFFFF_FFFF) as u32;

        if out_ptr == 0 {
            return Ok((exit_code, None));
        }

        let mut len_buf = [0u8; 4];
        memory
            .read(&store, out_ptr as usize, &mut len_buf)
            .map_err(|e| anyhow::anyhow!("Failed to read Wasm output length prefix: {e}"))?;
        let out_len = u32::from_le_bytes(len_buf) as usize;
        if out_len > MAX_TRANSFORM_OUTPUT_BYTES {
            bail!(
                "Transform output ({} B) exceeds MAX_TRANSFORM_OUTPUT_BYTES ({} B)",
                out_len,
                MAX_TRANSFORM_OUTPUT_BYTES
            );
        }
        let mut out_bytes = vec![0u8; out_len];
        if out_len > 0 {
            memory
                .read(&store, (out_ptr as usize) + 4, &mut out_bytes)
                .map_err(|e| anyhow::anyhow!("Failed to read Wasm output CBOR payload: {e}"))?;
        }

        Ok((exit_code, Some(out_bytes)))
    }
}
