pub mod access;
pub mod access_pair;
pub mod context;
pub mod descriptor;
pub mod entry;
pub mod error;
pub mod file;
pub mod loaded;
pub mod mount;
pub mod output;
pub mod package;
pub mod registry;
pub mod result;

/// Re-exported `cbor2` so `export_transform!` works without plugins depending on `cbor2` directly.
pub use cbor2;

/// Exports a pure-Rust `fn(TransformInput) -> Result<TransformOutput, i32>` as a C-ABI
/// `RHEX_TRANSFORM` plugin entry point with zero manual FFI or memory boilerplate.
#[macro_export]
macro_rules! export_transform {
    ($handler:path) => {
        #[unsafe(no_mangle)]
        pub extern "C" fn transform_entry(ctx: *mut $crate::context::TransformContext) -> i32 {
            if ctx.is_null() {
                return -1;
            }
            let ctx = unsafe { &*ctx };
            let in_bytes = unsafe { ctx.input_slice() };
            let Ok(input) = $crate::context::TransformInput::from_slice(in_bytes) else {
                return -2;
            };
            match $handler(input) {
                Ok(out) => {
                    if let Ok(out_bytes) = $crate::cbor2::to_canonical_vec(&out) {
                        ctx.write_output(&out_bytes);
                        0
                    } else {
                        -3
                    }
                }
                Err(code) => if code == 0 { 1 } else { code },
            }
        }

        #[unsafe(no_mangle)]
        pub static RHEX_TRANSFORM: $crate::entry::TranformEntry = $crate::entry::TranformEntry {
            entry: transform_entry,
        };
    };
}
