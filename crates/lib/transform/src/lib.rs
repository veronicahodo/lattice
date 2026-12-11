pub mod access;
pub mod access_pair;
pub mod context;
pub mod descriptor;
pub mod entry;
pub mod error;
#[cfg(feature = "host")]
pub mod file;
#[cfg(feature = "host")]
pub mod loaded;
pub mod mount;
pub mod output;
#[cfg(feature = "host")]
pub mod package;
#[cfg(feature = "host")]
pub mod registry;
pub mod result;

/// Re-exported `cbor2` so `export_transform!` works without plugins depending on `cbor2` directly.
pub use cbor2;

/// Exports a pure-Rust `fn(TransformInput) -> Result<TransformOutput, i32>` as a
/// sandboxed Wasm (`wasm32-unknown-unknown`) transform entry point (`rhex_alloc` + `rhex_transform`).
#[macro_export]
macro_rules! export_transform {
    ($handler:path) => {
        #[unsafe(no_mangle)]
        pub extern "C" fn rhex_alloc(len: u32) -> u32 {
            let mut buf = ::std::vec::Vec::<u8>::with_capacity(len as usize);
            let ptr = buf.as_mut_ptr();
            ::std::mem::forget(buf);
            ptr as usize as u32
        }

        #[unsafe(no_mangle)]
        pub extern "C" fn rhex_transform(ptr: u32, len: u32) -> u64 {
            #[inline(always)]
            fn pack(code: i32, out_ptr: u32) -> u64 {
                (((code as u32) as u64) << 32) | (out_ptr as u64)
            }

            #[inline(always)]
            fn write_frame(bytes: &[u8]) -> u32 {
                let total = 4usize.saturating_add(bytes.len());
                let mut buf = ::std::vec::Vec::<u8>::with_capacity(total);
                buf.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
                buf.extend_from_slice(bytes);
                let out_ptr = buf.as_mut_ptr();
                ::std::mem::forget(buf);
                out_ptr as usize as u32
            }

            let in_bytes: &[u8] = if ptr == 0 || len == 0 {
                &[]
            } else {
                unsafe { ::std::slice::from_raw_parts(ptr as usize as *const u8, len as usize) }
            };

            let Ok(input) = $crate::context::TransformInput::from_slice(in_bytes) else {
                return pack(-2, 0);
            };

            match $handler(input) {
                Ok(out) => {
                    if let Ok(out_bytes) = $crate::cbor2::to_canonical_vec(&out) {
                        let out_ptr = write_frame(&out_bytes);
                        pack(0, out_ptr)
                    } else {
                        pack(-3, 0)
                    }
                }
                Err(code) => {
                    let norm = if code == 0 { 1 } else { code };
                    pack(norm, 0)
                }
            }
        }
    };
}
