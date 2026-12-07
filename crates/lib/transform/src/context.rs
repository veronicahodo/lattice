use std::ffi::c_void;

use anyhow::Result;
use rhex::Rhex;
use serde::{Deserialize, Serialize};

/// Envelope passed as canonical CBOR bytes via `TransformContext::in_ptr/in_len`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransformInput {
    pub rhex: Rhex,
    pub scope_data: Vec<(String, Vec<Rhex>)>,
}

impl TransformInput {
    pub fn to_vec(&self) -> Result<Vec<u8>> {
        Ok(cbor2::to_canonical_vec(self)?)
    }

    pub fn from_slice(data: &[u8]) -> Result<Self> {
        Ok(cbor2::from_slice(data)?)
    }
}

/// Host-owned buffers populated via `set_output_fn` / `set_diag_fn` callbacks.
#[derive(Debug, Default)]
pub struct TransformHostBuffers {
    pub output: Option<Vec<u8>>,
    pub diag: Option<Vec<u8>>,
}

extern "C" fn host_set_output(host_ctx: *mut c_void, ptr: *const u8, len: usize) {
    if host_ctx.is_null() || ptr.is_null() || len == 0 {
        return;
    }
    let host = unsafe { &mut *(host_ctx as *mut TransformHostBuffers) };
    let slice = unsafe { std::slice::from_raw_parts(ptr, len) };
    host.output = Some(slice.to_vec());
}

extern "C" fn host_set_diag(host_ctx: *mut c_void, ptr: *const u8, len: usize) {
    if host_ctx.is_null() || ptr.is_null() || len == 0 {
        return;
    }
    let host = unsafe { &mut *(host_ctx as *mut TransformHostBuffers) };
    let slice = unsafe { std::slice::from_raw_parts(ptr, len) };
    host.diag = Some(slice.to_vec());
}

/// C-ABI safe context passed across the `RHEX_TRANSFORM` FFI boundary.
/// Output bytes are copied directly into host-owned `TransformHostBuffers`
/// via `set_output_fn` / `set_diag_fn`, so plugins need zero manual memory management.
#[repr(C)]
pub struct TransformContext {
    pub in_ptr: *const u8,
    pub in_len: usize,
    pub host_ctx: *mut c_void,
    pub set_output_fn: Option<extern "C" fn(*mut c_void, *const u8, usize)>,
    pub set_diag_fn: Option<extern "C" fn(*mut c_void, *const u8, usize)>,
}

impl TransformContext {
    pub fn with_host(input: &[u8], host: &mut TransformHostBuffers) -> Self {
        Self {
            in_ptr: input.as_ptr(),
            in_len: input.len(),
            host_ctx: (host as *mut TransformHostBuffers).cast::<c_void>(),
            set_output_fn: Some(host_set_output),
            set_diag_fn: Some(host_set_diag),
        }
    }

    /// Reads the input CBOR slice inside a plugin.
    ///
    /// # Safety
    /// Caller must only invoke while `in_ptr..in_ptr+in_len` is valid.
    pub unsafe fn input_slice(&self) -> &[u8] {
        if self.in_ptr.is_null() || self.in_len == 0 {
            &[]
        } else {
            unsafe { std::slice::from_raw_parts(self.in_ptr, self.in_len) }
        }
    }

    /// Copies `bytes` into the host's output buffer (no `mem::forget` or `free_fn` needed).
    pub fn write_output(&self, bytes: &[u8]) {
        if let Some(cb) = self.set_output_fn
            && !self.host_ctx.is_null()
            && !bytes.is_empty()
        {
            cb(self.host_ctx, bytes.as_ptr(), bytes.len());
        }
    }

    /// Copies `bytes` into the host's diagnostic buffer.
    pub fn write_diag(&self, bytes: &[u8]) {
        if let Some(cb) = self.set_diag_fn
            && !self.host_ctx.is_null()
            && !bytes.is_empty()
        {
            cb(self.host_ctx, bytes.as_ptr(), bytes.len());
        }
    }
}
