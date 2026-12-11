/// Default Wasm instruction fuel cap per transform invocation.
pub const DEFAULT_TRANSFORM_FUEL: u64 = 10_000_000;

/// Default Wasm linear memory cap per transform invocation (16 MiB).
pub const DEFAULT_TRANSFORM_MAX_MEMORY_BYTES: usize = 16 * 1024 * 1024;

/// Maximum CBOR input size accepted by the Wasm transform host (4 MiB).
pub const MAX_TRANSFORM_INPUT_BYTES: usize = 4 * 1024 * 1024;

/// Maximum CBOR output size accepted from a Wasm transform guest (4 MiB).
pub const MAX_TRANSFORM_OUTPUT_BYTES: usize = 4 * 1024 * 1024;

/// Execution resource limits enforced on every sandboxed Wasm transform call.
#[derive(Debug, Clone, Copy)]
pub struct TransformExecConfig {
    pub fuel_limit: u64,
    pub max_memory_bytes: usize,
}

impl Default for TransformExecConfig {
    fn default() -> Self {
        Self {
            fuel_limit: DEFAULT_TRANSFORM_FUEL,
            max_memory_bytes: DEFAULT_TRANSFORM_MAX_MEMORY_BYTES,
        }
    }
}
